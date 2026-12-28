import process from "node:process";
import { Worker } from "node:worker_threads";

import type { NativeAbi, NativeBinding, NativeDispatch, NativeFunction } from "./native.js";
import { nativeFile } from "./platform.js";
import { safeInteger } from "./wire.js";

/** The generated C file, with what `node:ffi` has to know to call it. */
export interface FfiAbi extends NativeAbi {
  /** The signature of every function in the library, by name. */
  readonly functions: Readonly<Record<string, string>>;
}

/** The part of `node:ffi` this module uses. */
export interface Ffi {
  readonly suffix: string;
  readonly DynamicLibrary: new (path: string) => FfiLibrary;
  getRawPointer(source: ArrayBuffer): bigint;
  toArrayBuffer(pointer: bigint, length: number, copy: boolean): ArrayBuffer;
  exportArrayBufferView(source: ArrayBufferView, pointer: bigint, length: number): void;
}

interface FfiSignature {
  readonly arguments: readonly string[];
  readonly return: string;
}

interface FfiLibrary {
  getFunction(name: string, signature: FfiSignature): NativeFunction;
  registerCallback(signature: FfiSignature, callback: NativeFunction): bigint;
}

interface Carrier {
  /** The name `node:ffi` knows the C type by. */
  readonly type: string;
  /** Turns a JavaScript value into one that `node:ffi` accepts for the type. Values wrap around as they do on the way into wasm. */
  readonly lower?: (value: never) => number | bigint;
  /** Turns what `node:ffi` returns for the type into the value the runtime expects. */
  readonly lift?: (value: never) => number | bigint;
}

const toNumber = (value: bigint): number => Number(value);
/** An address, a handle or a pointer-wide integer, which JavaScript has as a number. Node.js 26.1 takes only a `bigint` for one. */
const toBigInt = (value: number | bigint): bigint => BigInt.asUintN(64, BigInt(value));

/** The C types of a generated signature, by letter. */
const CARRIERS: Readonly<Record<string, Carrier>> = {
  v: { type: "void" },
  b: { type: "uint8", lower: (value: unknown) => (value ? 1 : 0) },
  c: { type: "int8", lower: (value: number) => (value << 24) >> 24 },
  C: { type: "uint8", lower: (value: number) => value & 0xff },
  s: { type: "int16", lower: (value: number) => (value << 16) >> 16 },
  S: { type: "uint16", lower: (value: number) => value & 0xffff },
  i: { type: "int32", lower: (value: number) => value | 0 },
  I: { type: "uint32", lower: (value: number) => value >>> 0 },
  l: { type: "int64", lower: (value: bigint) => BigInt.asIntN(64, value) },
  L: { type: "uint64", lower: toBigInt },
  z: { type: "int64", lower: (value: number) => BigInt(value), lift: safeInteger },
  Z: { type: "uint64", lower: toBigInt, lift: safeInteger },
  p: { type: "uint64", lower: toBigInt, lift: toNumber },
  f: { type: "float32" },
  d: { type: "float64" },
  e: { type: "uint32" },
};

/** The callback Rust reaches JavaScript through. */
const DISPATCH: FfiSignature = {
  arguments: ["uint32", "uint64", "uint32", "uint64", "uint32"],
  return: "int32",
};

/**
 * The type of one more argument that every call passes and C ignores.
 *
 * Without it, V8 may call a function through its Fast API, and V8 forbids a
 * function called that way to run JavaScript. Any function of the library may
 * run a callback. `node:ffi` keeps functions with an argument of this type off
 * the Fast API, and every calling convention that Node.js supports lets a
 * caller pass more than the callee reads.
 */
const MAY_CALL_BACK = "function";

/** Keeps every library open. A closed one would take its callback along. */
const libraries: FfiLibrary[] = [];

/** The module `node:ffi`, or nothing where this process has none: before Node.js 26.1, in a build without it, or when it is switched off, which is the default before Node.js 26.9. */
export function builtin(): Ffi | undefined {
  return process.getBuiltinModule?.("node:ffi") as Ffi | undefined;
}

/** Loads the library `name` of the package whose root module is at `base`. */
export function load(base: string, name: string, abi: FfiAbi): NativeBinding {
  const ffi = builtin();
  if (ffi === undefined) {
    throw new Error(
      `This package needs node:ffi, which this process of Node.js ${process.version} does not offer. Node.js has it from 26.9 on, and from 26.1 on with --experimental-ffi.`
    );
  }
  return bind(ffi, nativeFile(base, `${name}.${ffi.suffix}`), abi);
}

/** Binds the library at `path` through `ffi`. */
export function bind(ffi: Ffi, path: string, abi: FfiAbi): NativeBinding {
  const library = new ffi.DynamicLibrary(path);
  libraries.push(library);
  let environment = 0;
  let dispatch: NativeDispatch | undefined;
  let pump: Worker | undefined;
  /** What a callback threw below a native call. The call throws it once Rust has returned. */
  let thrown: { readonly error: unknown } | undefined;

  const rethrow = (): void => {
    if (thrown !== undefined) {
      const { error } = thrown;
      thrown = undefined;
      throw error;
    }
  };

  const wrap = (symbol: string, signature: string): NativeFunction => {
    const call = library.getFunction(`boltffi_node_${symbol}`, {
      arguments: [...Array.from(signature.slice(2, -1), typeOf), MAY_CALL_BACK],
      return: typeOf(signature[0]!),
    });
    const lift = CARRIERS[signature[0]!]!.lift as ((value: unknown) => unknown) | undefined;
    const lowers = Array.from(signature.slice(2, -1), (letter) =>
      letter === "e" ? "environment" : (CARRIERS[letter]!.lower as ((value: unknown) => unknown) | undefined)
    );
    return (...values: unknown[]) => {
      let next = 0;
      const lowered = lowers.map((lower) => {
        if (lower === "environment") return environment;
        const value = values[next++];
        return lower === undefined ? value : lower(value);
      });
      const result: unknown = call(...lowered, 0n);
      rethrow();
      return lift === undefined ? result : lift(result);
    };
  };

  const open = wrap("ffi_open", "I(p)");
  const close = wrap("ffi_close", "v(e)");
  const drain = wrap("ffi_drain", "v(e)");
  const takeCallback = wrap("ffi_take_callback", "p(p)");

  // Everything that this process may refuse to `node:ffi` happens here, before a package has settled on it.
  const callback = library.registerCallback(
    DISPATCH,
    (slot: number, args: bigint, count: number, returned: bigint, size: number) => {
      try {
        dispatch!(slot, Number(args), count, Number(returned), size);
        return 1;
      } catch (error) {
        thrown ??= { error };
        return 0;
      }
    }
  );

  /** Starts the worker that waits for calls from other threads. It does not keep the process alive by itself. */
  const listen = (): Worker => {
    if (pump === undefined) {
      pump = new Worker(new URL("./node-ffi-pump.js", import.meta.url), {
        workerData: { path, environment },
        // Leaves out what the process preloads. The thread that starts this worker has already warned that `node:ffi` is experimental.
        execArgv: ["--experimental-ffi", "--disable-warning=ExperimentalWarning"],
      });
      pump.on("message", () => drain());
      pump.unref();
    }
    return pump;
  };

  return {
    kind: "node-ffi",
    exports: Object.fromEntries(
      Object.entries(abi.functions).map(([symbol, signature]) => [symbol, wrap(symbol, signature)])
    ),
    open: (run: NativeDispatch) => {
      dispatch = run;
      environment = open(callback) as number;
      process.on("exit", () => close());
      return environment;
    },
    addressOf: (buffer) => Number(ffi.getRawPointer(buffer)),
    copyOut: (address, length) =>
      length === 0 ? new ArrayBuffer(0) : ffi.toArrayBuffer(BigInt(address), length, true),
    copyIn: (address, source) => ffi.exportArrayBufferView(source, BigInt(address), source.byteLength),
    takeCallback: (address) => takeCallback(address) as number,
    // A call on this thread needs no worker, and most callbacks are gone by the time the event loop turns.
    listen: () => setImmediate(listen).unref(),
    setActive: (active) => {
      if (active) {
        listen().ref();
      } else {
        pump?.unref();
      }
    },
  };
}

function typeOf(letter: string): string {
  return CARRIERS[letter]!.type;
}

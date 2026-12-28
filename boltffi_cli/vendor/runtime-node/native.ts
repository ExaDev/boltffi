import {
  AsyncFutureManager,
  BoltFFICancelledError,
  BoltFFIPanicError,
  WasmPollStatus,
} from "./module.js";
import { StreamPollManager } from "./stream.js";
import type { StreamPoll, StreamPollResult } from "./stream.js";
import { WireReader, WireWriter, safeInteger, readUtf8, utf8ByteCount } from "./wire.js";

/** An address in the process, or a handle that Rust gave out. Both fit in a `number`. */
type Address = number;

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type NativeFunction = (...args: any[]) => any;
export type NativeExports = Readonly<Record<string, NativeFunction>>;
export type NativeImports = Record<string, NativeFunction>;

/** A function Rust calls: the name its implementation is installed under, and its C signature. */
export type NativeSlot = readonly [name: string, signature: string];

/** What the generated C file looks like from JavaScript. */
export interface NativeAbi {
  /** The functions Rust calls, in the order of their numbers. */
  readonly slots: readonly NativeSlot[];
}

/** Runs the JavaScript behind `slot`. `args` holds `count` 64-bit words, and `returned` has room for `size` bytes. */
export type NativeDispatch = (
  slot: number,
  args: Address,
  count: number,
  returned: Address,
  size: number
) => void;

/** What a loader provides over the library it has loaded. */
export interface NativeBinding {
  /** How the library was loaded. */
  readonly kind: "node-api" | "node-ffi";
  /** The library's functions. None of them takes or returns a struct: an address stands in for one. */
  readonly exports: NativeExports;
  /** Registers this JavaScript environment and answers its number. */
  open(dispatch: NativeDispatch): number;
  /** The address of the first byte of `buffer`. */
  addressOf(buffer: ArrayBuffer): Address;
  /** Copies `length` bytes of the process into a new buffer. */
  copyOut(address: Address, length: number): ArrayBuffer;
  /** Copies `source` to `address`. */
  copyIn(address: Address, source: Uint8Array): void;
  /** Moves the callback handle at `address` to memory that lasts until the callback is freed. Zero stands for an absent one. */
  takeCallback(address: Address): Address;
  /** Prepares for calls that come from other threads. */
  listen(): void;
  /** Says whether the process has to stay alive for a call from another thread. */
  setActive(active: boolean): void;
}

/** Memory of our own that Rust reads or fills during a call. */
export interface NativeAllocation {
  readonly ptr: Address;
  /** The number of elements. */
  readonly len: number;
  readonly byteLength: number;
  readonly chunk: Chunk;
}

export type NativePrimitive =
  | "bool"
  | "i8"
  | "u8"
  | "i16"
  | "u16"
  | "i32"
  | "u32"
  | "i64"
  | "u64"
  | "isize"
  | "usize"
  | "f32"
  | "f64";

/** The JavaScript value of a primitive. */
type NativeValue<Type extends NativePrimitive> = Type extends "bool"
  ? boolean
  : Type extends "i64" | "u64"
    ? bigint
    : number;

interface Chunk {
  readonly buffer: ArrayBuffer;
  readonly address: Address;
}

interface Buffer {
  readonly bytes: ArrayBuffer;
  readonly length: number;
}

interface Slot {
  readonly name: string;
  readonly returns: string;
  readonly carriers: string;
}

type TypedArray =
  | Uint8Array
  | Int8Array
  | Int16Array
  | Uint16Array
  | Int32Array
  | Uint32Array
  | BigInt64Array
  | BigUint64Array
  | Float32Array
  | Float64Array;

/** An `FfiBuf`: pointer, length, capacity and alignment, eight bytes each. */
const BUFFER_SIZE = 32;
/** An `FfiSpan`: pointer and element count. */
const SPAN_SIZE = 16;
/** An `FfiWriteback`: the span Rust reads, then the buffer it writes back. */
const WRITEBACK_SIZE = SPAN_SIZE + BUFFER_SIZE;
const STATUS_SIZE = 8;
const FRAME_ALIGNMENT = 8;
/** Room for the structs that all calls in progress return. */
const RETURN_AREA_SIZE = 64 * 1024;
/** Room for the structs that all calls in progress lend. */
const LENT_AREA_SIZE = 256 * 1024;
const MIN_CHUNK_SIZE = 64;
/** A larger chunk goes back to the garbage collector at once. */
const MAX_POOLED_CHUNK_SIZE = 64 * 1024;
const MAX_CHUNKS_PER_SIZE = 32;
/** The upper half of a callback handle names the environment. */
const ENVIRONMENT_UNIT = 2 ** 32;

const FUTURE_SLOT = 0;
const STREAM_SLOT = 1;
const FIRST_IMPORT_SLOT = 2;

const STATUS_INVALID_ARGUMENT = 3;
const STATUS_CANCELLED = 4;
const STATUS_INTERNAL_ERROR = 100;

const enum Outcome {
  Succeeded = 0,
  Failed = 1,
  Rejected = 2,
}

const PRIMITIVE_SIZE: Readonly<Record<NativePrimitive, number>> = {
  bool: 1,
  i8: 1,
  u8: 1,
  i16: 2,
  u16: 2,
  i32: 4,
  u32: 4,
  f32: 4,
  i64: 8,
  u64: 8,
  isize: 8,
  usize: 8,
  f64: 8,
};

/** The carriers of a generated signature, apart from `m`, which stands for a struct in memory. */
const CARRIERS: Readonly<Record<string, NativePrimitive>> = {
  // Generated code compares it with zero, as it does over wasm.
  b: "u8",
  c: "i8",
  C: "u8",
  s: "i16",
  S: "u16",
  i: "i32",
  I: "u32",
  l: "i64",
  L: "u64",
  z: "isize",
  Z: "usize",
  p: "usize",
  m: "usize",
  f: "f32",
  d: "f64",
};

function readPrimitive(view: DataView, offset: number, type: NativePrimitive): number | bigint | boolean {
  switch (type) {
    case "bool":
      return view.getUint8(offset) !== 0;
    case "i8":
      return view.getInt8(offset);
    case "u8":
      return view.getUint8(offset);
    case "i16":
      return view.getInt16(offset, true);
    case "u16":
      return view.getUint16(offset, true);
    case "i32":
      return view.getInt32(offset, true);
    case "u32":
      return view.getUint32(offset, true);
    case "i64":
      return view.getBigInt64(offset, true);
    case "u64":
      return view.getBigUint64(offset, true);
    case "isize":
      return safeInteger(view.getBigInt64(offset, true));
    case "usize":
      return safeInteger(view.getBigUint64(offset, true));
    case "f32":
      return view.getFloat32(offset, true);
    case "f64":
      return view.getFloat64(offset, true);
  }
}

function writePrimitive(
  view: DataView,
  offset: number,
  value: number | bigint | boolean,
  type: NativePrimitive
): void {
  switch (type) {
    case "bool":
      view.setUint8(offset, value ? 1 : 0);
      return;
    case "i8":
      view.setInt8(offset, Number(value));
      return;
    case "u8":
      view.setUint8(offset, Number(value));
      return;
    case "i16":
      view.setInt16(offset, Number(value), true);
      return;
    case "u16":
      view.setUint16(offset, Number(value), true);
      return;
    case "i32":
      view.setInt32(offset, Number(value), true);
      return;
    case "u32":
      view.setUint32(offset, Number(value), true);
      return;
    case "i64":
    case "isize":
      view.setBigInt64(offset, BigInt(value), true);
      return;
    case "u64":
    case "usize":
      view.setBigUint64(offset, BigInt(value), true);
      return;
    case "f32":
      view.setFloat32(offset, Number(value), true);
      return;
    case "f64":
      view.setFloat64(offset, Number(value), true);
      return;
  }
}

/**
 * Reads one argument from its 64-bit word. C widened every integer to 64 bits
 * and every float to a `double`, so only the low bytes of an integer matter.
 */
function readWord(view: DataView, offset: number, carrier: string): number | bigint | boolean {
  return carrier === "f"
    ? view.getFloat64(offset, true)
    : readPrimitive(view, offset, CARRIERS[carrier]!);
}

/** A writer over memory of our own, whose address Rust can take. */
export class NativeWireWriter extends WireWriter {
  private located: ArrayBuffer | null = null;
  private address: Address = 0;

  constructor(
    capacity: number,
    private readonly addressOf: (buffer: ArrayBuffer) => Address
  ) {
    super(capacity);
  }

  override get ptr(): Address {
    const buffer = this.currentView().buffer;
    if (buffer !== this.located) {
      this.address = this.addressOf(buffer);
      this.located = buffer;
    }
    return this.address;
  }

  /** The memory itself, as long as nothing more is written. */
  get buffer(): ArrayBuffer {
    return this.currentView().buffer;
  }
}

/** Counts what the process has to stay alive for. */
class Activity {
  private count = 0;

  constructor(private readonly setActive: (active: boolean) => void) {}

  begin(): void {
    this.count += 1;
    if (this.count === 1) this.setActive(true);
  }

  end(): void {
    this.count -= 1;
    if (this.count === 0) this.setActive(false);
  }
}

/**
 * Drives futures of a library in the process.
 *
 * It differs from the wasm one in two ways. A wake can come from any thread, so
 * a pending future keeps the process alive. And one failed poll leaves the
 * library usable, so it settles one future instead of all of them.
 */
class NativeFutureManager extends AsyncFutureManager {
  constructor(private readonly activity: Activity) {
    super();
  }

  override pollAsync(
    handle: number,
    pollSync: (handle: number) => number,
    panicMessage: (returned: number, handle: number) => void,
    free: (handle: number) => void,
    cancel: (handle: number) => void,
    signal?: AbortSignal,
    cancelId?: number
  ): Promise<number> {
    let pending = false;
    let cancelled = false;
    let thrown: { readonly error: unknown } | undefined;
    // A cancelled future reports that it is ready, so its state is kept here.
    const poll = (future: number): number => {
      if (cancelled) return WasmPollStatus.Cancelled;
      try {
        const status = pollSync(future);
        if (status === WasmPollStatus.Pending && !pending) {
          pending = true;
          this.activity.begin();
        }
        return status;
      } catch (error) {
        thrown = { error };
        return WasmPollStatus.Cancelled;
      }
    };
    const abort = (future: number): void => {
      cancelled = true;
      cancel(future);
    };
    const settled = super.pollAsync(handle, poll, panicMessage, free, abort, signal, cancelId);
    if (!pending && thrown === undefined) return settled;
    return settled.then(
      (future) => {
        if (pending) this.activity.end();
        return future;
      },
      (error: unknown) => {
        if (pending) this.activity.end();
        throw thrown === undefined ? error : thrown.error;
      }
    );
  }
}

/** Waits for streams of a library in the process. A stream that somebody waits for keeps the process alive. */
class NativeStreamManager extends StreamPollManager {
  constructor(private readonly activity: Activity) {
    super();
  }

  override async poll(handle: number, pollHandle: StreamPoll): Promise<StreamPollResult> {
    this.activity.begin();
    try {
      return await super.poll(handle, pollHandle);
    } finally {
      this.activity.end();
    }
  }
}

/**
 * The runtime of a library that runs in the same process.
 *
 * It offers generated code the methods that `BoltFFIModule` offers it over wasm
 * memory. Arguments live in buffers that JavaScript owns, and whatever Rust
 * returns is copied into one, so no view over Rust's memory ever leaves a call.
 */
export class NativeModule {
  readonly exports: NativeExports;
  readonly asyncManager: AsyncFutureManager;
  readonly streamManager: StreamPollManager;
  /** How the library was loaded. */
  readonly kind: NativeBinding["kind"];

  private readonly binding: NativeBinding;
  private readonly environment: number;
  private readonly slots: readonly Slot[];
  private readonly imports: NativeImports;
  private readonly frame: ArrayBuffer;
  private readonly frameBytes: Uint8Array;
  private readonly frameView: DataView;
  private readonly frameAddress: Address;
  private returnTop = 0;
  private lentTop = RETURN_AREA_SIZE;
  private readonly chunks = new Map<number, Chunk[]>();
  private readonly writers = new Map<number, NativeWireWriter[]>();
  private readonly locate: (buffer: ArrayBuffer) => Address;
  private listening = false;
  /** Holds the memory of the last finished call, which keeps it reachable while the call runs. */
  protected lastReleased: unknown;

  constructor(binding: NativeBinding, slots: readonly NativeSlot[], imports: NativeImports) {
    this.binding = binding;
    this.kind = binding.kind;
    this.exports = binding.exports;
    this.imports = imports;
    this.slots = slots.map(([name, signature]) => ({
      name,
      returns: signature[0]!,
      carriers: signature.slice(2, -1),
    }));
    this.locate = (buffer) => binding.addressOf(buffer);
    this.frame = new ArrayBuffer(RETURN_AREA_SIZE + LENT_AREA_SIZE);
    this.frameBytes = new Uint8Array(this.frame);
    this.frameView = new DataView(this.frame);
    this.frameAddress = this.locate(this.frame);
    const activity = new Activity((active) => binding.setActive(active));
    this.asyncManager = new NativeFutureManager(activity);
    this.streamManager = new NativeStreamManager(activity);
    this.environment = binding.open((slot, args, count, returned, size) =>
      this.dispatch(slot, args, count, returned, size)
    );
  }

  private dispatch(
    slot: number,
    args: Address,
    count: number,
    returned: Address,
    size: number
  ): void {
    const words = new DataView(this.binding.copyOut(args, count * 8));
    if (slot === FUTURE_SLOT) {
      this.asyncManager.wake(readWord(words, 0, "p") as number);
      return;
    }
    if (slot === STREAM_SLOT) {
      this.streamManager.wake(readWord(words, 0, "p") as number, readWord(words, 8, "i") as number);
      return;
    }
    const { name, returns, carriers } = this.slots[slot - FIRST_IMPORT_SLOT]!;
    const implementation = this.imports[name];
    if (implementation === undefined) {
      throw new Error(`Native callback ${name} has no installed TypeScript adapter`);
    }
    const values = Array.from(carriers, (carrier, index) => readWord(words, index * 8, carrier));
    if (size === 0) {
      implementation(...values);
      return;
    }
    const area = this.reserveReturn(size);
    try {
      if (returns === "m") {
        implementation(area, ...values);
      } else {
        const result = implementation(...values) as number | bigint | boolean;
        writePrimitive(this.frameView, this.offsetOf(area), result, CARRIERS[returns]!);
      }
      const start = this.offsetOf(area);
      this.binding.copyIn(returned, this.frameBytes.subarray(start, start + size));
    } finally {
      this.releaseReturn(area);
    }
  }

  private offsetOf(address: Address): number {
    return address - this.frameAddress;
  }

  /** Reserves cleared memory for a struct a call returns. `releaseReturn` gives it back. */
  reserveReturn(size: number): Address {
    const start = this.returnTop;
    const end = start + ((size + FRAME_ALIGNMENT - 1) & ~(FRAME_ALIGNMENT - 1));
    if (end > RETURN_AREA_SIZE) {
      throw new Error("BoltFFI return area exhausted");
    }
    this.frameBytes.fill(0, start, end);
    this.returnTop = end;
    return this.frameAddress + start;
  }

  /** Gives back the memory reserved at `pointer` and every reservation made after it. */
  releaseReturn(pointer: Address): void {
    this.returnTop = this.offsetOf(pointer);
  }

  private reserveLent(size: number): Address {
    const start = this.lentTop;
    if (start + size > this.frame.byteLength) {
      throw new Error("Too many buffers lent to Rust at once");
    }
    this.lentTop = start + size;
    return this.frameAddress + start;
  }

  /**
   * Releases the struct lent at `at` and everything lent after it.
   *
   * Releasing only ever lowers the top, so a call may release its lent structs
   * in any order. Rust has read them all by the time the call returns, also
   * when the call only starts a future.
   */
  releaseLent(at: Address): void {
    const offset = this.offsetOf(at);
    if (offset >= RETURN_AREA_SIZE && offset < this.lentTop) {
      this.lentTop = offset;
    }
  }

  private writeAddress(offset: number, value: number): void {
    this.frameView.setUint32(offset, value >>> 0, true);
    this.frameView.setUint32(offset + 4, Math.floor(value / ENVIRONMENT_UNIT), true);
  }

  private readAddress(view: DataView, offset: number): number {
    return view.getUint32(offset, true) + view.getUint32(offset + 4, true) * ENVIRONMENT_UNIT;
  }

  /** Lends Rust `len` elements at `ptr` as one `FfiSpan` and answers the span's address. */
  lendSpan(ptr: Address, len: number): Address {
    const at = this.reserveLent(SPAN_SIZE);
    const offset = this.offsetOf(at);
    this.writeAddress(offset, ptr);
    this.writeAddress(offset + 8, len);
    return at;
  }

  /** Lends Rust the encoded value at `ptr` as one `FfiWriteback`, whose buffer Rust fills. */
  lendWriteback(ptr: Address, len: number): Address {
    const at = this.reserveLent(WRITEBACK_SIZE);
    const offset = this.offsetOf(at);
    this.writeAddress(offset, ptr);
    this.writeAddress(offset + 8, len);
    this.frameBytes.fill(0, offset + SPAN_SIZE, offset + WRITEBACK_SIZE);
    return at;
  }

  /** Reads the value Rust wrote back into the writeback at `at`. */
  readWrittenBack(at: Address): WireReader {
    const { bytes, length } = this.returnedBuffer(at + SPAN_SIZE);
    return new WireReader(bytes, 0, false, length);
  }

  /** Frees the bytes Rust wrote back into the writeback at `at`. */
  freeWrittenBack(at: Address): void {
    this.freeReturned(at + SPAN_SIZE);
  }

  /** Lends Rust `value` as one `FfiOption`: the presence flag, then the value. */
  lendOption(value: number | bigint | boolean | null, type: NativePrimitive): Address {
    const at = this.reserveLent(SPAN_SIZE);
    this.writeOption(at, value, type);
    return at;
  }

  /** Reads the `FfiOption` at `at`, which is a returned one or one that Rust lends to a callback. */
  readOption<Type extends NativePrimitive>(at: Address, type: Type): NativeValue<Type> | null {
    const size = PRIMITIVE_SIZE[type];
    const offset = this.offsetOf(at);
    const [view, start] =
      offset >= 0 && offset < this.frame.byteLength
        ? [this.frameView, offset]
        : [new DataView(this.binding.copyOut(at, size * 2)), 0];
    return view.getUint8(start) === 0
      ? null
      : (readPrimitive(view, start + size, type) as NativeValue<Type>);
  }

  /** Stores `value` as the `FfiOption` at `at`, in memory of our own. */
  writeOption(
    at: Address,
    value: number | bigint | boolean | null,
    type: NativePrimitive
  ): void {
    const offset = this.offsetOf(at);
    this.frameView.setUint8(offset, value === null ? 0 : 1);
    if (value !== null) {
      writePrimitive(this.frameView, offset + PRIMITIVE_SIZE[type], value, type);
    }
  }

  /** Reads the class handle returned at `at`. */
  readHandle(at: Address): Address {
    return this.readAddress(this.frameView, this.offsetOf(at));
  }

  /** Takes the callback handle returned at `at`. Zero stands for an absent one. */
  takeCallbackHandle(at: Address): Address {
    return this.binding.takeCallback(at);
  }

  /** The handle under which Rust calls the object that a registry of this environment knows as `id`. */
  callbackHandle(id: number): number {
    if (!this.listening) {
      this.listening = true;
      this.binding.listen();
    }
    return this.environment * ENVIRONMENT_UNIT + id;
  }

  /**
   * Whether the fallible result at `at` holds an error rather than a success.
   *
   * Throws when the call rejected one of its arguments before it ran.
   */
  failed(at: Address): boolean {
    const outcome = this.frameBytes[this.offsetOf(at)];
    if (outcome === Outcome.Succeeded) return false;
    if (outcome === Outcome.Failed) return true;
    if (outcome === Outcome.Rejected) throw new Error("invalid argument");
    throw new Error(`Unknown fallible outcome ${outcome}`);
  }

  /** Marks the fallible result a callback hands back at `at` as a success, with an empty error buffer. */
  returnSuccess(at: Address, error: Address): void {
    this.frameBytes[this.offsetOf(at)] = Outcome.Succeeded;
    const offset = this.offsetOf(error);
    this.frameBytes.fill(0, offset, offset + BUFFER_SIZE);
    this.writeAddress(offset + 24, 1);
  }

  /** Marks the fallible result a callback hands back at `at` as a failure. */
  returnFailure(at: Address): void {
    this.frameBytes[this.offsetOf(at)] = Outcome.Failed;
  }

  /** Hands Rust a copy of the bytes `writer` holds as the buffer a callback returns through `at`. */
  returnBuffer(at: Address, writer: WireWriter): void {
    this.exports.boltffi_buf_from_bytes!(at, writer.ptr, writer.len);
    this.freeWriter(writer);
  }

  /** As `returnBuffer`. */
  returnOwnedBuffer(at: Address, writer: WireWriter): void {
    this.returnBuffer(at, writer);
  }

  /** As `returnBuffer`, for elements from one of the `alloc*Array` methods. */
  returnPrimitiveBuffer(at: Address, allocation: NativeAllocation): void {
    this.exports.boltffi_buf_from_bytes!(at, allocation.ptr, allocation.byteLength);
    this.freePrimitiveBuffer(allocation);
  }

  /** Lets `write` store the result of an asynchronous callback, and hands it to Rust. */
  completeCallback(
    size: number,
    write: (returned: Address) => void,
    complete: (status: number, returned: Address) => void
  ): void {
    const returned = this.reserveReturn(size);
    try {
      write(returned);
      complete(0, returned);
    } finally {
      this.releaseReturn(returned);
    }
  }

  /** Tells Rust that an asynchronous callback without an error type threw `_error`. */
  failCallback(
    size: number,
    _error: unknown,
    complete: (status: number, returned: Address) => void
  ): void {
    const returned = this.reserveReturn(size);
    try {
      complete(STATUS_INTERNAL_ERROR, returned);
    } finally {
      this.releaseReturn(returned);
    }
  }

  /** Runs `complete`, which takes the address of a status, and throws unless the future succeeded. */
  completeAsync<T>(complete: (status: Address) => T, panicMessage: (returned: Address) => void): T {
    const status = this.reserveReturn(STATUS_SIZE);
    try {
      const result = complete(status);
      const code = this.frameView.getInt32(this.offsetOf(status), true);
      if (code === STATUS_INTERNAL_ERROR) {
        const returned = this.reserveReturn(BUFFER_SIZE);
        panicMessage(returned);
        const { bytes, length } = this.takeReturned(returned);
        throw new BoltFFIPanicError(
          length === 0 ? "the call failed in Rust" : new WireReader(bytes, 0, false, length).readString()
        );
      }
      this.checkStatus(code);
      return result;
    } finally {
      this.releaseReturn(status);
    }
  }

  checkStatus(status: number): void {
    if (status === 0) return;
    if (status === STATUS_INVALID_ARGUMENT) throw new Error("invalid argument");
    if (status === STATUS_CANCELLED) throw new BoltFFICancelledError();
    throw new Error(`the call failed in Rust with code ${status}`);
  }

  /** Reads what a call wrote at `pointer`, in memory of our own. */
  readerAt(pointer: Address): WireReader {
    return new WireReader(this.frame, this.offsetOf(pointer), true);
  }

  /** Writes to memory of our own at `pointer`, which a callback returns through. */
  writerFromMemory(pointer: Address, size: number): WireWriter {
    return WireWriter.withWasmRegion(this.offsetOf(pointer), size, () => this.frame);
  }

  readerFromMemory(pointer: Address, length: number): WireReader {
    return new WireReader(this.binding.copyOut(pointer, length), 0);
  }

  private spanAt(span: Address): DataView {
    return new DataView(this.binding.copyOut(span, SPAN_SIZE));
  }

  spanPointer(span: Address): Address {
    return this.readAddress(this.spanAt(span), 0);
  }

  spanLength(span: Address): number {
    return this.readAddress(this.spanAt(span), 8);
  }

  readerFromSpan(span: Address): WireReader {
    const view = this.spanAt(span);
    return this.readerFromMemory(this.readAddress(view, 0), this.readAddress(view, 8));
  }

  private takeChunk(size: number): Chunk {
    const capacity = Math.max(MIN_CHUNK_SIZE, 2 ** Math.ceil(Math.log2(Math.max(size, 1))));
    const pooled = this.chunks.get(capacity)?.pop();
    if (pooled !== undefined) return pooled;
    const buffer = new ArrayBuffer(capacity);
    return { buffer, address: this.locate(buffer) };
  }

  private releaseChunk(chunk: Chunk): void {
    this.lastReleased = chunk;
    const capacity = chunk.buffer.byteLength;
    if (capacity > MAX_POOLED_CHUNK_SIZE) return;
    const pool = this.chunks.get(capacity);
    if (pool === undefined) {
      this.chunks.set(capacity, [chunk]);
    } else if (pool.length < MAX_CHUNKS_PER_SIZE) {
      pool.push(chunk);
    }
  }

  allocWriter(size: number): NativeWireWriter {
    const capacity = Math.max(MIN_CHUNK_SIZE, 2 ** Math.ceil(Math.log2(Math.max(size, 1))));
    const pooled = this.writers.get(capacity)?.pop();
    if (pooled !== undefined) {
      pooled.reset();
      return pooled;
    }
    return new NativeWireWriter(capacity, this.locate);
  }

  allocOwnedWriter(size: number): NativeWireWriter {
    return this.allocWriter(size);
  }

  freeWriter(writer: WireWriter): void {
    this.lastReleased = writer;
    const capacity = writer.capacity;
    if (!(writer instanceof NativeWireWriter) || capacity > MAX_POOLED_CHUNK_SIZE) return;
    const pool = this.writers.get(capacity);
    if (pool === undefined) {
      this.writers.set(capacity, [writer]);
    } else if (pool.length < MAX_CHUNKS_PER_SIZE) {
      pool.push(writer);
    }
  }

  readerFromWriter(writer: NativeWireWriter): WireReader {
    return new WireReader(writer.buffer, 0, true);
  }

  allocWireString(value: string): NativeWireWriter {
    const writer = this.allocWriter(4 + utf8ByteCount(value));
    writer.writeString(value);
    return writer;
  }

  allocWireBytes(value: Uint8Array): NativeWireWriter {
    const writer = this.allocWriter(4 + value.length);
    writer.writeBytes(value);
    return writer;
  }

  freeAlloc(allocation: NativeWireWriter | NativeAllocation): void {
    if (allocation instanceof NativeWireWriter) {
      this.freeWriter(allocation);
    } else {
      this.releaseChunk(allocation.chunk);
    }
  }

  allocStreamBuffer(itemCapacity: number, itemSize: number): NativeAllocation {
    return this.allocated(this.takeChunk(itemCapacity * itemSize), itemCapacity, itemSize);
  }

  allocCompositeBuffer<T>(
    value: readonly T[],
    elementSize: number,
    writeElement: (writer: NativeWireWriter, value: T) => void
  ): NativeWireWriter {
    const writer = this.allocWriter(value.length * elementSize);
    value.forEach((entry) => writeElement(writer, entry));
    return writer;
  }

  private allocElements<T>(
    elements: new (buffer: ArrayBuffer, offset: number, length: number) => { set(value: ArrayLike<T>): void },
    size: number,
    value: ArrayLike<T>
  ): NativeAllocation {
    const chunk = this.takeChunk(value.length * size);
    new elements(chunk.buffer, 0, value.length).set(value);
    return this.allocated(chunk, value.length, size);
  }

  private allocated(chunk: Chunk, length: number, size: number): NativeAllocation {
    return { ptr: chunk.address, len: length, byteLength: length * size, chunk };
  }

  private allocPrimitives(
    value: ArrayLike<number | bigint | boolean>,
    type: NativePrimitive
  ): NativeAllocation {
    const size = PRIMITIVE_SIZE[type];
    const chunk = this.takeChunk(value.length * size);
    const view = new DataView(chunk.buffer);
    for (let index = 0; index < value.length; index++) {
      writePrimitive(view, index * size, value[index]!, type);
    }
    return this.allocated(chunk, value.length, size);
  }

  allocBoolArray(value: readonly boolean[]): NativeAllocation {
    return this.allocPrimitives(value, "bool");
  }

  allocU8Array(value: Uint8Array | readonly number[]): NativeAllocation {
    return this.allocElements(Uint8Array, 1, value);
  }

  allocI8Array(value: Int8Array | readonly number[]): NativeAllocation {
    return this.allocElements(Int8Array, 1, value);
  }

  allocI16Array(value: Int16Array | readonly number[]): NativeAllocation {
    return this.allocElements(Int16Array, 2, value);
  }

  allocU16Array(value: Uint16Array | readonly number[]): NativeAllocation {
    return this.allocElements(Uint16Array, 2, value);
  }

  allocI32Array(value: Int32Array | readonly number[]): NativeAllocation {
    return this.allocElements(Int32Array, 4, value);
  }

  allocU32Array(value: Uint32Array | readonly number[]): NativeAllocation {
    return this.allocElements(Uint32Array, 4, value);
  }

  allocI64Array(value: BigInt64Array | readonly bigint[]): NativeAllocation {
    return this.allocElements(BigInt64Array, 8, value);
  }

  allocU64Array(value: BigUint64Array | readonly bigint[]): NativeAllocation {
    return this.allocElements(BigUint64Array, 8, value);
  }

  allocISizeArray(value: readonly number[]): NativeAllocation {
    return this.allocPrimitives(value, "isize");
  }

  allocUSizeArray(value: readonly number[]): NativeAllocation {
    return this.allocPrimitives(value, "usize");
  }

  allocF32Array(value: Float32Array | readonly number[]): NativeAllocation {
    return this.allocElements(Float32Array, 4, value);
  }

  allocF64Array(value: Float64Array | readonly number[]): NativeAllocation {
    return this.allocElements(Float64Array, 8, value);
  }

  freePrimitiveBuffer(allocation: NativeAllocation): void {
    this.releaseChunk(allocation.chunk);
  }

  /** Copies the elements Rust left in `allocation` back into the caller's array. */
  copyPrimitiveBufferInto(
    allocation: NativeAllocation,
    target: TypedArray | number[],
    type: Exclude<NativePrimitive, "bool">
  ): void {
    const size = PRIMITIVE_SIZE[type];
    if (Array.isArray(target)) {
      const view = new DataView(allocation.chunk.buffer);
      for (let index = 0; index < target.length; index++) {
        target[index] = readPrimitive(view, index * size, type) as number;
      }
      return;
    }
    new Uint8Array(target.buffer, target.byteOffset, target.byteLength).set(
      new Uint8Array(allocation.chunk.buffer, 0, target.byteLength)
    );
  }

  borrowBoolArray(ptr: Address, len: number): boolean[] {
    return Array.from(this.borrowU8Array(ptr, len), (value) => value !== 0);
  }

  borrowU8Array(ptr: Address, len: number): Uint8Array {
    return new Uint8Array(this.binding.copyOut(ptr, len));
  }

  borrowI8Array(ptr: Address, len: number): Int8Array {
    return new Int8Array(this.binding.copyOut(ptr, len));
  }

  borrowI16Array(ptr: Address, len: number): Int16Array {
    return new Int16Array(this.binding.copyOut(ptr, len * 2));
  }

  borrowU16Array(ptr: Address, len: number): Uint16Array {
    return new Uint16Array(this.binding.copyOut(ptr, len * 2));
  }

  borrowI32Array(ptr: Address, len: number): Int32Array {
    return new Int32Array(this.binding.copyOut(ptr, len * 4));
  }

  borrowU32Array(ptr: Address, len: number): Uint32Array {
    return new Uint32Array(this.binding.copyOut(ptr, len * 4));
  }

  borrowI64Array(ptr: Address, len: number): BigInt64Array {
    return new BigInt64Array(this.binding.copyOut(ptr, len * 8));
  }

  borrowU64Array(ptr: Address, len: number): BigUint64Array {
    return new BigUint64Array(this.binding.copyOut(ptr, len * 8));
  }

  borrowISizeArray(ptr: Address, len: number): number[] {
    return Array.from(this.borrowI64Array(ptr, len), safeInteger);
  }

  borrowUSizeArray(ptr: Address, len: number): number[] {
    return Array.from(this.borrowU64Array(ptr, len), safeInteger);
  }

  borrowF32Array(ptr: Address, len: number): Float32Array {
    return new Float32Array(this.binding.copyOut(ptr, len * 4));
  }

  borrowF64Array(ptr: Address, len: number): Float64Array {
    return new Float64Array(this.binding.copyOut(ptr, len * 8));
  }

  borrowRecordArray<T>(
    ptr: Address,
    byteLength: number,
    stride: number,
    decode: (reader: WireReader) => T
  ): T[] {
    return this.records(this.binding.copyOut(ptr, byteLength), stride, decode);
  }

  private records<T>(bytes: ArrayBuffer, stride: number, decode: (reader: WireReader) => T): T[] {
    if (bytes.byteLength % stride !== 0) {
      throw new Error(`Invalid record array byte length ${bytes.byteLength} for stride ${stride}`);
    }
    const reader = new WireReader(bytes, 0);
    return Array.from({ length: bytes.byteLength / stride }, () => decode(reader));
  }

  /** Copies the content of the `FfiBuf` at `at`, which stays Rust's. */
  private returnedBuffer(at: Address): Buffer {
    const offset = this.offsetOf(at);
    const pointer = this.readAddress(this.frameView, offset);
    const length = pointer === 0 ? 0 : this.readAddress(this.frameView, offset + 8);
    return { bytes: this.binding.copyOut(pointer, length), length };
  }

  private freeReturned(at: Address): void {
    const offset = this.offsetOf(at);
    if (this.readAddress(this.frameView, offset) !== 0) {
      this.exports.boltffi_free_buf!(at);
    }
  }

  /** Copies the content of the `FfiBuf` at `at` and frees it. */
  private takeReturned(at: Address): Buffer {
    try {
      return this.returnedBuffer(at);
    } finally {
      this.freeReturned(at);
    }
  }

  takeUtf8String(at: Address): string {
    return readUtf8(new Uint8Array(this.takeReturned(at).bytes));
  }

  takeBytes(at: Address): Uint8Array {
    return new Uint8Array(this.takeReturned(at).bytes);
  }

  /** The payload of a returned buffer that starts with its own length. */
  private takeFramed(at: Address, what: string): Uint8Array {
    const { bytes, length } = this.takeReturned(at);
    if (length < 4 || new DataView(bytes).getUint32(0, true) !== length - 4) {
      throw new Error(`Invalid returned ${what}`);
    }
    return new Uint8Array(bytes, 4);
  }

  takeWireString(at: Address): string {
    return readUtf8(this.takeFramed(at, "wire string"));
  }

  takeWireBytes(at: Address): Uint8Array {
    return this.takeFramed(at, "wire bytes");
  }

  takeBuffer(at: Address): WireReader {
    const { bytes, length } = this.takeReturned(at);
    return new WireReader(bytes, 0, false, length);
  }

  readBuffer<T>(at: Address, read: (reader: WireReader) => T): T {
    return read(this.takeBuffer(at));
  }

  /** Reads the batch of stream items returned at `at`; an empty buffer is an empty batch. */
  takeBatch<T>(at: Address, read: (reader: WireReader) => T[]): T[] {
    const { bytes, length } = this.takeReturned(at);
    return length === 0 ? [] : read(new WireReader(bytes, 0, false, length));
  }

  private takeOptional<T>(at: Address, type: NativePrimitive): T | null {
    const { bytes, length } = this.takeReturned(at);
    if (length === 0) return null;
    const view = new DataView(bytes);
    return view.getUint8(0) === 0 ? null : (readPrimitive(view, 1, type) as T);
  }

  takeOptionalBool(at: Address): boolean | null {
    return this.takeOptional(at, "bool");
  }

  takeOptionalI8(at: Address): number | null {
    return this.takeOptional(at, "i8");
  }

  takeOptionalU8(at: Address): number | null {
    return this.takeOptional(at, "u8");
  }

  takeOptionalI16(at: Address): number | null {
    return this.takeOptional(at, "i16");
  }

  takeOptionalU16(at: Address): number | null {
    return this.takeOptional(at, "u16");
  }

  takeOptionalI32(at: Address): number | null {
    return this.takeOptional(at, "i32");
  }

  takeOptionalU32(at: Address): number | null {
    return this.takeOptional(at, "u32");
  }

  takeOptionalI64(at: Address): bigint | null {
    return this.takeOptional(at, "i64");
  }

  takeOptionalU64(at: Address): bigint | null {
    return this.takeOptional(at, "u64");
  }

  takeOptionalISize(at: Address): number | null {
    return this.takeOptional(at, "isize");
  }

  takeOptionalUSize(at: Address): number | null {
    return this.takeOptional(at, "usize");
  }

  takeOptionalF32(at: Address): number | null {
    return this.takeOptional(at, "f32");
  }

  takeOptionalF64(at: Address): number | null {
    return this.takeOptional(at, "f64");
  }

  takeBoolArray(at: Address): boolean[] {
    return Array.from(this.takeU8Array(at), (value) => value !== 0);
  }

  takeU8Array(at: Address): Uint8Array {
    return new Uint8Array(this.takeReturned(at).bytes);
  }

  takeI8Array(at: Address): Int8Array {
    return new Int8Array(this.takeReturned(at).bytes);
  }

  takeI16Array(at: Address): Int16Array {
    return new Int16Array(this.takeReturned(at).bytes);
  }

  takeU16Array(at: Address): Uint16Array {
    return new Uint16Array(this.takeReturned(at).bytes);
  }

  takeI32Array(at: Address): Int32Array {
    return new Int32Array(this.takeReturned(at).bytes);
  }

  takeU32Array(at: Address): Uint32Array {
    return new Uint32Array(this.takeReturned(at).bytes);
  }

  takeI64Array(at: Address): BigInt64Array {
    return new BigInt64Array(this.takeReturned(at).bytes);
  }

  takeU64Array(at: Address): BigUint64Array {
    return new BigUint64Array(this.takeReturned(at).bytes);
  }

  takeISizeArray(at: Address): number[] {
    return Array.from(this.takeI64Array(at), safeInteger);
  }

  takeUSizeArray(at: Address): number[] {
    return Array.from(this.takeU64Array(at), safeInteger);
  }

  takeF32Array(at: Address): Float32Array {
    return new Float32Array(this.takeReturned(at).bytes);
  }

  takeF64Array(at: Address): Float64Array {
    return new Float64Array(this.takeReturned(at).bytes);
  }

  takeRecordArray<T>(at: Address, stride: number, decode: (reader: WireReader) => T): T[] {
    return this.records(this.takeReturned(at).bytes, stride, decode);
  }
}

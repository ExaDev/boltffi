import process from "node:process";

import type { NativeAbi, NativeBinding, NativeDispatch, NativeExports } from "./native.js";
import { nativeFile } from "./platform.js";

/** What the generated addon exports. */
interface Addon extends Omit<NativeBinding, "kind" | "listen"> {
  readonly exports: NativeExports;
}

/** Loads the addon `name` of the package whose root module is at `base`. */
export function load(base: string, name: string, _abi: NativeAbi): NativeBinding {
  return addon(nativeFile(base, `${name}.node`));
}

/** Loads the addon at `path`. */
export function addon(path: string): NativeBinding {
  const module: { exports: Addon } = { exports: {} as Addon };
  process.dlopen(module, path);
  const { exports, open, addressOf, copyOut, copyIn, takeCallback, setActive } = module.exports;
  return {
    kind: "node-api",
    exports,
    open: (dispatch: NativeDispatch) => open(dispatch),
    addressOf,
    copyOut,
    copyIn,
    takeCallback,
    // Opening the environment created the thread-safe function that calls from other threads arrive through.
    listen: () => {},
    setActive,
  };
}

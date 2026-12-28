import process from "node:process";

import { addon } from "./node-api.js";
import { bind, builtin } from "./node-ffi.js";
import type { FfiAbi } from "./node-ffi.js";
import type { NativeBinding } from "./native.js";
import { nativeFile } from "./platform.js";

/**
 * Loads the library `name` of the package whose root module is at `base`.
 *
 * The file is a Node-API addon and offers what `node:ffi` needs as well. This
 * process loads it through `node:ffi` where it may, and as an addon otherwise.
 */
export function load(base: string, name: string, abi: FfiAbi): NativeBinding {
  const path = nativeFile(base, `${name}.node`);
  const ffi = mayStartWorkers() ? builtin() : undefined;
  if (ffi !== undefined) {
    try {
      return bind(ffi, path, abi);
    } catch {
      // `node:ffi` exists here, but the process may not use it. The addon says what is wrong if the file itself is.
    }
  }
  return addon(path);
}

/** Calls from other threads reach JavaScript through a worker when `node:ffi` loads the library, and the permission model can forbid workers. */
function mayStartWorkers(): boolean {
  return process.permission?.has("worker") !== false;
}

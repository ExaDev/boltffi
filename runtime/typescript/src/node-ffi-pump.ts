// Waits for calls from threads of the library and tells the thread that owns the environment about them.
// `node:ffi` aborts the process when C calls a JavaScript function from any thread but the one that registered it.
import process from "node:process";
import { parentPort, workerData } from "node:worker_threads";

import type { Ffi } from "./node-ffi.js";

/** How long a worker that is being terminated can go on waiting. */
const PATIENCE_MILLISECONDS = 250;

const { path, environment } = workerData as { path: string; environment: number };

const { DynamicLibrary } = process.getBuiltinModule!("node:ffi") as Ffi;
const wait = new DynamicLibrary(path).getFunction("boltffi_node_ffi_wait", {
  arguments: ["uint32", "uint32"],
  return: "int32",
});

for (;;) {
  const answer = wait(environment, PATIENCE_MILLISECONDS) as number;
  if (answer < 0) break;
  if (answer > 0) parentPort!.postMessage(null);
}

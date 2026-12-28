

const _module: NativeModule = new NativeModule(load(import.meta.url, {{ library }}, _abi), _abi.slots, _callbackImports);
const _exports: NativeExports = _module.exports;
{{ constant_initializers }}

/** How this process loaded the library. */
export const __boltffiLoader = _module.kind;
export const initialized = Promise.resolve();
export default function init(): Promise<void> { return initialized; }

// Lower-level counterpart to `options.signal` / `options.cancelId`.
// `callId` must be unique among in-flight calls; see AsyncFutureManager.cancelById.
export function __boltffiCancelById(callId: number): void {
  _module.asyncManager.cancelById(callId);
}

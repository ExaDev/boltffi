// What a native library can do and the wasm one cannot.
import assert from "node:assert/strict";
import * as demo from "#demo";

export async function run() {
  assert.equal(demo.__boltffiLoader, process.env.BOLTFFI_LOADER);

  globalThis.demoCase("case:async_fns.native_wake.resumed_thread.should_not_be_the_waking_thread");
  assert.notEqual(await demo.asyncResumedThreadName(), "boltffi-demo-waker");

  const blocking = demo.asyncBlockingValue(5n);
  assert.equal(await blocking, 5n);
  assert.equal(demo.asyncBlockingValueStarted(), false);

  globalThis.demoCase("case:builtins.system_time.should_roundtrip_pre_epoch_value");
  const beforeEpoch = new Date(-500);
  assert.equal(demo.echoSystemTime(beforeEpoch).getTime(), beforeEpoch.getTime());
}

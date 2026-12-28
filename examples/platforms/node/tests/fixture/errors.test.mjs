// A callback without an error type that throws, and a future that is cancelled.
import assert from "node:assert/strict";
import * as fixture from "#fixture";

export async function run() {
  const failure = new Error("the callback failed");
  const job = {
    run: () => {
      throw failure;
    },
    describe: () => "",
    attempt: () => 0,
  };
  assert.throws(() => fixture.runHere(job, 1), failure);
  // The failure belongs to one call. The library stays usable.
  assert.equal(fixture.runHere({ ...job, run: (value) => value }, 3), 3);
  assert.equal(await fixture.delayed("still here", 1), "still here");

  const controller = new AbortController();
  const pending = fixture.never({ signal: controller.signal });
  setTimeout(() => controller.abort(), 5);
  await assert.rejects(pending, { name: "BoltFFICancelledError" });
  await assert.rejects(fixture.never({ signal: AbortSignal.abort() }), { name: "BoltFFICancelledError" });
  // The signal aborts while Rust polls the future for the first time.
  const early = new AbortController();
  const abort = {
    ...job,
    run: () => {
      early.abort();
      return 0;
    },
  };
  await assert.rejects(fixture.runAndNeverAnswer(abort, 1, { signal: early.signal }), { name: "BoltFFICancelledError" });
}

// Calls and wakes that come from threads of the library.
import assert from "node:assert/strict";
import * as fixture from "#fixture";

const settled = async (condition) => {
  while (!condition()) await new Promise((resolve) => setTimeout(resolve, 1));
};

export async function run() {
  const seen = [];
  const job = {
    run: (value) => {
      seen.push(value);
      return value * 2;
    },
    describe: (subject) => `${subject} \u{1f980}`,
    attempt: (value) => {
      if (value === 0) throw new Error("no work");
      return value < 0 ? new Error("refused") : value + 1;
    },
  };

  assert.equal(await fixture.delayed("later", 5), "later");
  assert.equal(await fixture.runOnThread(job, 21), 42);
  assert.deepEqual(seen, [21]);
  assert.equal(await fixture.describeOnThread(job, "crab"), "crab \u{1f980}");
  assert.equal(await fixture.attemptOnThread(job, 1), 2);
  await assert.rejects(fixture.attemptOnThread(job, 0), (error) => {
    assert.ok(error instanceof fixture.JobErrorException);
    assert.match(error.value.reason, /no work/);
    return true;
  });
  assert.equal(fixture.runHere(job, 4), 8);

  // Each thread calls the closure, and the last one to finish drops it.
  const indices = new Set();
  await new Promise((resolve) => {
    fixture.callOnThreads((index) => {
      indices.add(index);
      if (indices.size === 32) resolve();
      return index;
    }, 32);
    // The library knows of no call to wait for, so this keeps the process alive.
    const alive = setInterval(() => indices.size === 32 && clearInterval(alive), 1);
  });

  const many = await Promise.all(Array.from({ length: 200 }, (_, index) => fixture.runOnThread(job, index)));
  assert.deepEqual(many, Array.from({ length: 200 }, (_, index) => index * 2));
  await settled(() => fixture.liveJobs() === 0);

  const ticker = fixture.Ticker.new();
  const ticks = [];
  const stream = ticker.ticks();
  ticker.start(50);
  for await (const tick of stream) {
    ticks.push(tick);
    if (ticks.length === 50) break;
  }
  assert.deepEqual(ticks, Array.from({ length: 50 }, (_, index) => index));
  ticker.dispose();
}

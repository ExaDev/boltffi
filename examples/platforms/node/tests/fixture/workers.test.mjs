// The same library in several JavaScript environments at once.
import assert from "node:assert/strict";
import { once } from "node:events";
import { Worker } from "node:worker_threads";
import * as fixture from "#fixture";

const job = (offset) => ({
  run: (value) => value + offset,
  describe: (subject) => `${offset} ${subject}`,
  attempt: (value) => value,
});

const program = `
  import { parentPort, workerData } from "node:worker_threads";
  import * as fixture from "#fixture";
  const { offset, stay } = workerData;
  const job = { run: (value) => value + offset, describe: (subject) => offset + " " + subject, attempt: (value) => value };
  const sums = await Promise.all(Array.from({ length: 50 }, (_, index) => fixture.runOnThread(job, index)));
  parentPort.postMessage({ sums, here: fixture.runHere(job, 1) });
  if (stay) await fixture.never();
`;

const start = (workerData) =>
  new Worker(new URL(`data:text/javascript,${encodeURIComponent(program)}`), { workerData });

export async function run() {
  const expected = (offset) => Array.from({ length: 50 }, (_, index) => index + offset);
  const workers = [1000, 2000, 3000].map((offset) => [offset, start({ offset, stay: false })]);
  const own = Promise.all(expected(0).map((value) => fixture.runOnThread(job(10), value)));
  await Promise.all(
    workers.map(async ([offset, worker]) => {
      // Node.js can report the last message and the exit in one go.
      const exit = once(worker, "exit");
      const [{ sums, here }] = await once(worker, "message");
      assert.deepEqual(sums, expected(offset));
      assert.equal(here, 1 + offset);
      assert.deepEqual(await exit, [0]);
    }),
  );
  assert.deepEqual(await own, expected(10));

  // A worker that is stopped during a call leaves the other environments alone.
  const waiting = start({ offset: 1, stay: true });
  await once(waiting, "message");
  await waiting.terminate();
  assert.equal(await fixture.runOnThread(job(1), 1), 2);
}

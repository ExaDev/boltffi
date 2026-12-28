// When the process ends: not before a call has settled, and not later because the library is loaded.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const hooks = new URL("../../hooks.mjs", import.meta.url).href;

function evaluate(source) {
  const { BOLTFFI_SUITE: _, ...env } = process.env;
  return spawnSync(
    process.execPath,
    ["--no-warnings", "--import", hooks, "--input-type=module", "--eval", `import * as fixture from "#fixture"; ${source}`],
    { cwd: fileURLToPath(new URL(".", import.meta.url)), encoding: "utf8", env, timeout: 20_000, killSignal: "SIGKILL" },
  );
}

function assertEnds(source, stdout, code = 0) {
  const result = evaluate(source);
  assert.deepEqual(
    { status: result.status, signal: result.signal, stdout: result.stdout, stderr: result.stderr },
    { status: code, signal: null, stdout, stderr: "" },
    source,
  );
}

const JOB = "({ run: (value) => value + 1, describe: () => '', attempt: (value) => value })";

export async function run() {
  assertEnds("", "");
  // Nothing but the pending call keeps the process alive.
  assertEnds("fixture.delayed('done', 200).then((value) => process.stdout.write(value));", "done");
  assertEnds(`process.stdout.write(String(await fixture.runOnThread(${JOB}, 1)));`, "2");
  // An idle library, stream and callback do not.
  assertEnds(
    `const ticker = fixture.Ticker.new(); ticker.ticks(); fixture.runHere(${JOB}, 1); await fixture.delayed('', 1); process.stdout.write('idle');`,
    "idle",
  );
  // A callback that is never called again does not either, once the event loop has turned.
  assertEnds(`fixture.runHere(${JOB}, 1); setTimeout(() => process.stdout.write('idle'), 50);`, "idle");
  assertEnds("fixture.never(); process.exit(3);", "", 3);
}

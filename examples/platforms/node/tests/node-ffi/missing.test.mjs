// What a process without `node:ffi` is told.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import process from "node:process";
import { pathToFileURL } from "node:url";

const fixture = pathToFileURL(`${process.env.BOLTFFI_FIXTURE_PACKAGE}/fixture.js`).href;

export async function run() {
  const { BOLTFFI_SUITE: _, ...env } = process.env;
  const { status, stderr } = spawnSync(
    process.execPath,
    ["--no-experimental-ffi", "--input-type=module", "--eval", `await import(${JSON.stringify(fixture)});`],
    { encoding: "utf8", env, timeout: 20_000, killSignal: "SIGKILL" },
  );
  assert.equal(status, 1);
  assert.match(stderr, /This package needs node:ffi/);
}

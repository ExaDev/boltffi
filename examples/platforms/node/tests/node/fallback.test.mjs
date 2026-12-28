// Which way the package loads its library, for each reason why a process cannot use `node:ffi`.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import process from "node:process";
import { pathToFileURL } from "node:url";

const fixture = pathToFileURL(`${process.env.BOLTFFI_FIXTURE_PACKAGE}/fixture.js`).href;

/** The loader that a process with `flags` chooses, after a call has gone through it in both directions. */
function loader(...flags) {
  const { BOLTFFI_SUITE: _, ...env } = process.env;
  const source = `
    import * as fixture from ${JSON.stringify(fixture)};
    const job = { run: (value) => value + 1, describe: () => "", attempt: (value) => value };
    if (fixture.runHere(job, 1) !== 2) throw new Error("the call went wrong");
    process.stdout.write(fixture.__boltffiLoader);
  `;
  const { status, stdout, stderr } = spawnSync(
    process.execPath,
    ["--no-warnings", ...flags, "--input-type=module", "--eval", source],
    { encoding: "utf8", env, timeout: 20_000, killSignal: "SIGKILL" },
  );
  assert.equal(status, 0, stderr);
  return stdout;
}

export async function run() {
  assert.equal(loader(), process.env.BOLTFFI_LOADER);
  // Everything below switches something off that this process has.
  if (process.env.BOLTFFI_LOADER !== "node-ffi") return;

  assert.equal(loader("--no-experimental-ffi"), "node-api");
  const restricted = ["--permission", "--allow-fs-read=*", "--allow-addons"];
  assert.equal(loader(...restricted), "node-api");
  assert.equal(loader(...restricted, "--allow-ffi"), "node-api");
  assert.equal(loader(...restricted, "--allow-worker"), "node-api");
  assert.equal(loader(...restricted, "--allow-ffi", "--allow-worker"), "node-ffi");
}

// Runs every suite in a process of its own: `node test.mjs <package directory> [node-api|node-ffi] [suite]`.
// The directory holds the packages `demo` and `fixture`. The second argument is the way they have to load their library.
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import { suiteModules } from "../wasm/suites.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const suite = process.env.BOLTFFI_SUITE;

if (suite !== undefined) {
  // Installs `demoCase`, which every suite calls.
  await import("../wasm/tests/support/index.mjs");
  const { run } = await import(suite);
  try {
    await run();
  } catch (error) {
    error.message = `${globalThis.__boltffiDemoCase ?? "no case"}: ${error.message}`;
    throw error;
  }
} else {
  const [packages, loader, only] = process.argv.slice(2);
  const root = resolve(packages);
  // Suites of one target only are in the directory with its name.
  const own = ["demo", "fixture", basename(root)]
    .filter((group) => existsSync(join(here, "tests", group)))
    .flatMap((group) =>
      readdirSync(join(here, "tests", group))
        .filter((name) => name.endsWith(".test.mjs"))
        .map((name) => join(here, "tests", group, name)),
    );
  const shared = suiteModules
    .filter((name) => !name.endsWith("/wasm_interop.test.mjs"))
    .map((name) => join(here, "../wasm", name));
  const chosen = [...own, ...shared].filter((path) => only === undefined || path.includes(only));
  if (chosen.length === 0) throw new Error(`No suite matches ${only}`);
  const failed = chosen.filter((path) => {
    console.log(`Running ${path.slice(dirname(here).length + 1)}`);
    const { status, signal } = spawnSync(
      process.execPath,
      ["--import", pathToFileURL(join(here, "hooks.mjs")).href, fileURLToPath(import.meta.url)],
      {
        stdio: "inherit",
        timeout: 60_000,
        killSignal: "SIGKILL",
        env: {
          ...process.env,
          BOLTFFI_SUITE: pathToFileURL(path).href,
          BOLTFFI_LOADER: loader,
          BOLTFFI_DEMO_PACKAGE: join(root, "demo"),
          BOLTFFI_FIXTURE_PACKAGE: join(root, "fixture"),
          BOLTFFI_DEMO_DECLARATIONS: join(root, "demo/demo.d.ts"),
        },
      },
    );
    if (status !== 0) console.error(`Failed: ${path} (${signal ?? status})`);
    return status !== 0;
  });
  console.log(failed.length === 0 ? "\nAll suites passed" : `\n${failed.length} suites failed`);
  process.exitCode = failed.length === 0 ? 0 : 1;
}

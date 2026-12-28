import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

import { suiteModules } from "./suites.mjs";

const entrypointPath = fileURLToPath(import.meta.url);
const requestedSuiteModule = process.argv[2];

if (requestedSuiteModule) {
  const requestedSuite = await import(requestedSuiteModule);
  try {
    await requestedSuite.run();
  } catch (error) {
    const caseId = globalThis.__boltffiDemoCase;
    if (caseId && error instanceof Error && !error.message.includes("case:")) {
      error.message = `${caseId}: ${error.message}`;
    }
    throw error;
  }
} else {
  const allPassed = suiteModules.every((suiteModule) => {
    console.log(`Running ${suiteModule}`);
    const suiteStatus = spawnSync(process.execPath, [entrypointPath, suiteModule], {
      cwd: process.cwd(),
      stdio: "inherit",
      timeout: 60_000,
      killSignal: "SIGKILL",
    });

    if (suiteStatus.status === 0) return true;

    console.error(`Failed ${suiteModule}`, suiteStatus.error ?? suiteStatus.signal ?? suiteStatus.status);
    process.exitCode = suiteStatus.status ?? 1;
    return false;
  });

  if (allPassed) {
    console.log("\nAll wasm tests passed!");
  }
}

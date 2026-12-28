// Points the suites of the wasm demo at a package that a Node.js target wrote.
import { registerHooks } from "node:module";
import { pathToFileURL } from "node:url";

const { BOLTFFI_DEMO_PACKAGE: demo, BOLTFFI_FIXTURE_PACKAGE: fixture } = process.env;
const targets = new Map([
  ["../../dist/node.js", `${demo}/demo.js`],
  ["@boltffi/runtime", `${demo}/runtime/node.js`],
  ["#demo", `${demo}/demo.js`],
  ["#fixture", `${fixture}/fixture.js`],
]);

registerHooks({
  resolve(specifier, context, next) {
    const target = targets.get(specifier);
    return target === undefined
      ? next(specifier, context)
      : { url: pathToFileURL(target).href, shortCircuit: true };
  },
});

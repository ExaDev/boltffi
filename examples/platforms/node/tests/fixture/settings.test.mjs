// Ordered maps of enums and optional values, as a configuration file has them.
import assert from "node:assert/strict";
import * as fixture from "#fixture";

export async function run() {
  const settings = {
    rules: new Map([
      ["types", { tag: "Named", name: "feat", aliases: ["feature", "add"] }],
      ["depth", { tag: "Level", value0: 3 }],
      ["body", { tag: "Off" }],
    ]),
    notes: new Map([
      ["b", null],
      ["a", "first"],
    ]),
  };
  const echoed = fixture.echoSettings(settings);
  assert.deepEqual(echoed, settings);
  // Rust sorts the keys.
  assert.deepEqual([...echoed.rules.keys()], ["body", "depth", "types"]);
}

// Names in Rust that mean something else in the generated module.
import assert from "node:assert/strict";
import * as fixture from "#fixture";

export async function run() {
  const fixed = { tag: "Fixed", _tag: "v{version}", members: ["one", "two"] };
  assert.deepEqual(fixture.echoGroup(fixed), fixed);
  assert.deepEqual(fixture.echoGroup({ ...fixed, _tag: null }), { ...fixed, _tag: null });
  const free = { tag: "Free", value0: "any" };
  assert.deepEqual(fixture.echoGroup(free), free);

  const command = { tag: "build", _arguments: ["--release"] };
  assert.deepEqual(fixture.echoCommand(command, true), command);
  assert.equal(fixture.echoCommand(command, false), null);
}

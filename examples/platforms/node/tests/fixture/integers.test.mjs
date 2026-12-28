// Integers as wide as a pointer, and the limits of the two JavaScript number types.
import assert from "node:assert/strict";
import * as fixture from "#fixture";

export async function run() {
  const beyond32Bits = 2 ** 40 + 3;
  assert.equal(fixture.echoSize(beyond32Bits), beyond32Bits);
  assert.throws(() => fixture.largestSize(), RangeError);

  const extent = {
    label: "disk",
    size: beyond32Bits,
    offset: -beyond32Bits,
    sizes: [0, 1, beyond32Bits],
    limit: Number.MAX_SAFE_INTEGER,
  };
  assert.deepEqual(fixture.echoExtent(extent), extent);
  assert.equal(fixture.echoExtent({ ...extent, limit: null }).limit, null);
  assert.equal(fixture.findSize([5, beyond32Bits, 9], beyond32Bits), 1);
  assert.equal(fixture.findSize([], 1), null);

  const sizes = [1, beyond32Bits];
  fixture.doubleSizes(sizes);
  assert.deepEqual(sizes, [2, beyond32Bits * 2]);

  const widest = 2n ** 64n - 1n;
  assert.equal(fixture.echoWide(widest), widest);
  assert.equal(fixture.echoOptionalWide(-(2n ** 63n)), -(2n ** 63n));
  assert.equal(fixture.echoOptionalWide(null), null);

  const text = "\u0000 h\u00e9llo \u{1f680} ".repeat(200_000);
  assert.equal(fixture.echoText(text), text);
  assert.equal(fixture.echoText(""), "");
  const bytes = Uint8Array.from({ length: 300_001 }, (_, index) => index % 251);
  assert.deepEqual(fixture.echoBytes(bytes), bytes);
  assert.deepEqual(fixture.echoBytes(new Uint8Array(0)), new Uint8Array(0));
}

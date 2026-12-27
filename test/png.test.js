const test = require('node:test');
const assert = require('node:assert/strict');
const zlib = require('node:zlib');
const { encodePng } = require('../scripts/png');

/** Every chunk as { type, data, crcOk }. */
function chunks(png) {
  const out = [];
  for (let at = 8; at < png.length;) {
    const length = png.readUInt32BE(at);
    const type = png.toString('latin1', at + 4, at + 8);
    const data = png.subarray(at + 8, at + 8 + length);
    const crc = png.readUInt32BE(at + 8 + length);
    out.push({ type, data, crcOk: crc === zlib.crc32(png.subarray(at + 4, at + 8 + length)) });
    at += 12 + length;
  }
  return out;
}

test('writes a PNG signature, then IHDR, IDAT and IEND with valid checksums', () => {
  const png = encodePng({ width: 2, height: 1, buffer: Buffer.alloc(8) });
  assert.deepEqual([...png.subarray(0, 8)], [137, 80, 78, 71, 13, 10, 26, 10]);
  const list = chunks(png);
  assert.deepEqual(
    list.map((c) => c.type),
    ['IHDR', 'IDAT', 'IEND']
  );
  assert.ok(list.every((c) => c.crcOk));
  const ihdr = list[0].data;
  assert.equal(ihdr.readUInt32BE(0), 2);
  assert.equal(ihdr.readUInt32BE(4), 1);
  assert.deepEqual([...ihdr.subarray(8)], [8, 6, 0, 0, 0]); // 8-bit RGBA, no interlace
});

test('stores premultiplied BGRA pixels as straight RGBA rows', () => {
  // Half-transparent red, then fully transparent.
  const buffer = Buffer.from([0, 0, 128, 128, 0, 0, 0, 0]);
  const idat = chunks(encodePng({ width: 2, height: 1, buffer })).find((c) => c.type === 'IDAT');
  assert.deepEqual([...zlib.inflateSync(idat.data)], [0, 255, 0, 0, 128, 0, 0, 0, 0]);
});

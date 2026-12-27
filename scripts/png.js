// Packs an image from src/main/icon.js into a PNG file. Pure: no I/O.
// Used for the Tauri tray images, which the shell embeds at compile time.
const zlib = require('node:zlib');
const { unpremultiply } = require('./ico');

function chunk(type, data) {
  const out = Buffer.alloc(12 + data.length);
  out.writeUInt32BE(data.length, 0);
  out.write(type, 4, 'latin1');
  data.copy(out, 8);
  out.writeUInt32BE(zlib.crc32(out.subarray(4, 8 + data.length)), 8 + data.length);
  return out;
}

/**
 * @param {{ width: number, height: number, buffer: Buffer }} image
 *   premultiplied BGRA, rows top down (what iconPixels returns)
 * @returns {Buffer} the .png file: 8-bit RGBA, straight alpha
 */
function encodePng({ width, height, buffer }) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr.set([8, 6, 0, 0, 0], 8); // bit depth, colour type RGBA, compression, filter, interlace
  const rows = Buffer.alloc(height * (1 + width * 4));
  for (let y = 0; y < height; y++) {
    const to = y * (1 + width * 4); // each row starts with filter type 0 (none)
    for (let x = 0; x < width; x++) {
      const from = (y * width + x) * 4;
      const a = buffer[from + 3];
      rows.set(
        [unpremultiply(buffer[from + 2], a), unpremultiply(buffer[from + 1], a), unpremultiply(buffer[from], a), a],
        to + 1 + x * 4
      );
    }
  }
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk('IHDR', ihdr),
    chunk('IDAT', zlib.deflateSync(rows)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

module.exports = { encodePng };

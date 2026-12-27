// Writes build/icon.ico from the code-drawn mark, for the installer and the
// .exe. Run by `npm run dist`; the file is generated, not tracked.
// scripts/tauri-icons.js uses writeIco for the Tauri build.
const fs = require('node:fs');
const path = require('node:path');
const { iconPixels } = require('../src/main/icon');
const { encodeIco } = require('./ico');

const SIZES = [16, 24, 32, 48, 64, 128, 256];

function writeIco(out) {
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(out, encodeIco(SIZES.map((size) => iconPixels(size, 'tile'))));
  console.log(`Wrote ${path.relative(process.cwd(), out)} (${SIZES.join(', ')} px)`);
}

if (require.main === module) writeIco(path.join(__dirname, '..', 'build', 'icon.ico'));

module.exports = { writeIco };

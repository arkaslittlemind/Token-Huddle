// Draws the app's icons from the code-drawn mark into
// src-tauri/app/icons/ (git-ignored): icon.ico for the .exe and installer,
// the tray images, which follow the taskbar's light or dark theme, and the
// image in the alert toasts.
// `npm run icons`; Cargo builds of the shell need the files.
const fs = require('node:fs');
const path = require('node:path');
const { encodeIco } = require('./ico');
const { iconPixels } = require('./icon');
const { encodePng } = require('./png');

const dir = path.join(__dirname, '..', 'src-tauri', 'app', 'icons');
const ICO_SIZES = [16, 24, 32, 48, 64, 128, 256];
// The tray icon is 16 px at 100% scaling.
const TRAY = 16;

function write(name, data) {
  const file = path.join(dir, name);
  fs.writeFileSync(file, data);
  console.log(`Wrote ${path.relative(process.cwd(), file)}`);
}
const writePng = (name, size, colourway) => write(name, encodePng(iconPixels(size, colourway)));

fs.mkdirSync(dir, { recursive: true });
write('icon.ico', encodeIco(ICO_SIZES.map((size) => iconPixels(size, 'tile'))));

for (const colourway of ['dark', 'light']) {
  for (const scale of [1, 2]) writePng(`tray-${colourway}${scale === 2 ? '@2x' : ''}.png`, TRAY * scale, colourway);
}
// Twice the 32 px that an alert shows, for scaled screens.
writePng('alert.png', 64, 'tile');

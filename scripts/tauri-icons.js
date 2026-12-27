// Draws the Tauri build's icons from the code-drawn mark into
// src-tauri/app/icons/ (git-ignored): icon.ico for the .exe and installer,
// the tray images, which follow the taskbar's light or dark theme, and the
// image in the alert toasts.
// `npm run tauri:icons`; Cargo builds of the shell need the files.
const fs = require('node:fs');
const path = require('node:path');
const { iconPixels } = require('../src/main/icon');
const { encodePng } = require('./png');
const { writeIco } = require('./make-icon');

const dir = path.join(__dirname, '..', 'src-tauri', 'app', 'icons');
// The tray icon is 16 px at 100% scaling, as in Electron (main.js trayIcon()).
const TRAY = 16;

writeIco(path.join(dir, 'icon.ico'));
function writePng(name, size, colourway) {
  const file = path.join(dir, name);
  fs.writeFileSync(file, encodePng(iconPixels(size, colourway)));
  console.log(`Wrote ${path.relative(process.cwd(), file)}`);
}

for (const colourway of ['dark', 'light']) {
  for (const scale of [1, 2]) writePng(`tray-${colourway}${scale === 2 ? '@2x' : ''}.png`, TRAY * scale, colourway);
}
// Twice the 32 px of Electron's notification image, for scaled screens.
writePng('alert.png', 64, 'tile');

// Draws the Tauri build's icons from the code-drawn mark into
// src-tauri/app/icons/ (git-ignored): icon.ico for the .exe and installer,
// and the tray images, which follow the taskbar's light or dark theme.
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
for (const colourway of ['dark', 'light']) {
  for (const scale of [1, 2]) {
    const name = `tray-${colourway}${scale === 2 ? '@2x' : ''}.png`;
    fs.writeFileSync(path.join(dir, name), encodePng(iconPixels(TRAY * scale, colourway)));
    console.log(`Wrote ${path.relative(process.cwd(), path.join(dir, name))}`);
  }
}

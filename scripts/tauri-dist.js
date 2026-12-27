// Builds the Tauri packages into dist/tauri/: the NSIS installer and the
// portable .exe, under the names of the 0.1.x release files. Fails when the
// installer is over the size limit. `npm run tauri:dist`; never publishes.
// Not dist/ itself: `npm run dist` writes the Electron files of the same names there.
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');
const { version } = require('../package.json');

const root = path.join(__dirname, '..');
const release = path.join(root, 'src-tauri', 'target', 'release');
const out = path.join(root, 'dist', 'tauri');
// The 0.2.0 release gate (GitHub issue 15).
const MAX_INSTALLER_BYTES = 15_000_000;

const outputNames = (v) => ({
  installer: `Token-Huddle-Setup-${v}.exe`,
  portable: `Token-Huddle-${v}-portable.exe`,
});

const megabytes = (bytes) => `${(bytes / 1e6).toFixed(1)} MB`;

function checkInstallerSize(bytes) {
  if (bytes <= MAX_INSTALLER_BYTES) return;
  throw new Error(
    `The installer is ${megabytes(bytes)} (${bytes} bytes), over the ${megabytes(MAX_INSTALLER_BYTES)} limit.`
  );
}

// A text of src-tauri/app/src/screenshot.rs, which only debug builds may contain.
const SCREENSHOT_MARK = 'so that it never uses your settings';

function checkNoScreenshotMode(exe) {
  if (exe.includes(SCREENSHOT_MARK)) throw new Error('The release build contains the debug-only screenshot mode.');
}

function tauriBuild(...args) {
  const cli = require.resolve('@tauri-apps/cli/tauri.js');
  execFileSync(process.execPath, [cli, 'build', ...args], { cwd: root, stdio: 'inherit' });
}

function collect(from, name) {
  const to = path.join(out, name);
  fs.copyFileSync(from, to);
  const { size } = fs.statSync(to);
  console.log(`Wrote ${path.relative(root, to)} (${megabytes(size)})`);
  return size;
}

function main() {
  const names = outputNames(version);
  fs.rmSync(out, { recursive: true, force: true });
  fs.mkdirSync(out, { recursive: true });

  // Both builds write the same token-huddle.exe, so each is copied before the next.
  const exe = path.join(release, 'token-huddle.exe');
  tauriBuild('--no-bundle', '--features', 'portable');
  checkNoScreenshotMode(fs.readFileSync(exe));
  collect(exe, names.portable);
  tauriBuild('--bundles', 'nsis');
  checkNoScreenshotMode(fs.readFileSync(exe));
  const setup = path.join(release, 'bundle', 'nsis', `Token Huddle_${version}_x64-setup.exe`);
  checkInstallerSize(collect(setup, names.installer));
}

if (require.main === module) main();

module.exports = { outputNames, checkInstallerSize, checkNoScreenshotMode, MAX_INSTALLER_BYTES, SCREENSHOT_MARK };

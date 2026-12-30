// Guards for values that the app, package.json and the NSIS scripts must share,
// and for the names of 0.1.x (Electron) that the move from it depends on.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const { publicKey } = require('../scripts/latest-json');
const { outputNames, checkInstallerSize } = require('../scripts/tauri-dist');

const root = path.join(__dirname, '..');
const read = (file) => fs.readFileSync(path.join(root, file), 'utf8');
const pkg = JSON.parse(read('package.json'));
const tauri = JSON.parse(read('src-tauri/app/tauri.conf.json'));
const { bundle } = tauri;
const { nsis } = bundle.windows;
// Without comments, so a word in one cannot satisfy or break a check.
const hooks = read(path.join('src-tauri/app', nsis.installerHooks)).replace(/^\s*;.*$/gm, '');

// What the published 0.1.x has. 0.1.4 stays installed until its user updates,
// so these never change, whatever this build is called later.
const OLD = {
  appId: 'com.arkaslittlemind.tokenhuddle',
  // electron-builder makes it from the app id.
  guid: '03d69dd4-444d-501f-93fc-56f85b5301e8',
  exe: 'Token Huddle.exe',
  uninstaller: 'Uninstall Token Huddle.exe',
  updaterCache: 'token-huddle-updater',
};

test('Token Huddle keeps its data folder on uninstall', () => {
  // A linked user's own status line calls the script in that folder.
  assert.doesNotMatch(hooks, /\b(Delete|RMDir)\b/i);
});

test('the app keeps the app id and name of 0.1.x, and has the version of package.json', () => {
  // The Start menu shortcut carries the identifier, which Windows toasts need.
  assert.equal(tauri.identifier, OLD.appId);
  // "Start with Windows" has to find the entry that 0.1.x wrote.
  assert.ok(read('src-tauri/app/src/login_item.rs').includes(`const NAME: PCWSTR = w!("${OLD.appId}");`));
  assert.equal(tauri.productName, 'Token Huddle');
  assert.equal(pkg.productName, tauri.productName);
  assert.equal(path.resolve(root, 'src-tauri/app', tauri.version), path.join(root, 'package.json'));
  assert.equal(bundle.publisher, pkg.author);
  assert.equal(bundle.copyright, `Copyright © 2026 ${pkg.author}`);
});

test('the installer is per user and carries the WebView2 bootstrapper', () => {
  assert.equal(bundle.active, true);
  assert.deepEqual(bundle.targets, ['nsis']);
  assert.equal(nsis.installMode, 'currentUser');
  assert.equal(bundle.windows.webviewInstallMode.type, 'embedBootstrapper');
});

test('the app takes updates only from the releases of this project, signed for their version', () => {
  assert.deepEqual(Object.keys(tauri.plugins), ['updater']);
  const { pubkey, ...updater } = tauri.plugins.updater;
  // The release key. Installed copies trust only this one, so another key here
  // would leave them without updates.
  assert.equal(publicKey(pubkey).id, 'cca3e24ce819ffff');
  // The whole of it, so that no other server and no "dangerous" option gets in.
  assert.deepEqual(updater, {
    endpoints: ['https://github.com/arkaslittlemind/token-huddle/releases/latest/download/latest.json'],
    requireSignedVersion: true,
    windows: { installMode: 'passive' },
  });
});

test('no build signs by itself, so none needs the private key', () => {
  assert.equal(bundle.createUpdaterArtifacts, undefined);
  const workflow = (name) => read(`.github/workflows/${name}.yml`);
  assert.doesNotMatch(workflow('verify'), /secrets\.|TAURI_SIGNING/);
  // Only the step that signs gets it.
  const steps = workflow('release').split(/^ {6}- /m);
  assert.deepEqual(
    steps.filter((step) => /TAURI_SIGNING/.test(step)).map((step) => step.split('\n')[0]),
    ['name: Sign the installer']
  );
});

test('the packages have the names of the 0.1.x release files', () => {
  assert.deepEqual(outputNames('0.2.0'), {
    installer: 'Token-Huddle-Setup-0.2.0.exe',
    portable: 'Token-Huddle-0.2.0-portable.exe',
  });
});

test('an installer over 15 MB fails the build', () => {
  assert.doesNotThrow(() => checkInstallerSize(15_000_000));
  assert.throws(() => checkInstallerSize(15_000_001), /15\.0 MB.*limit/s);
});

test('the uninstaller runs the cleanup after the app is closed, and never during an upgrade', () => {
  assert.match(
    hooks,
    new RegExp(
      [
        String.raw`!macro NSIS_HOOK_PREUNINSTALL`,
        String.raw`!insertmacro WaitForOtherPrograms`,
        String.raw`\$\{If\} \$UpdateMode <> 1`,
        // The setup's own "uninstall before installing" page runs the old uninstaller in place, without /UPDATE.
        String.raw`\$\{AndIf\} \$EXEDIR != \$INSTDIR`,
        String.raw`!insertmacro CheckIfAppIsRunning "\$INSTDIR\\\$\{MAINBINARYNAME\}\.exe" "\$\{PRODUCTNAME\}"`,
        String.raw`ExecWait '"\$INSTDIR\\\$\{MAINBINARYNAME\}\.exe" --uninstall-cleanup'`,
      ].join(String.raw`\s+`)
    )
  );
  assert.ok(read('src-tauri/app/src/main.rs').includes('"--uninstall-cleanup"'), 'main.rs has no cleanup flag');
});

test('a setup that stops starts the app again under its own name', () => {
  // Tauri names the file after the Cargo package.
  const name = read('src-tauri/app/Cargo.toml').match(/^name = "(.+)"$/m)[1];
  assert.equal(tauri.mainBinaryName, undefined);
  assert.equal(hooks.match(/^!define APP_EXE "(.+)"$/m)?.[1], `${name}.exe`);
});

test('the installer and the app look for 0.1.x under the names that it has', () => {
  const define = (name) => hooks.match(new RegExp(`^!define ${name} "(.+)"$`, 'm'))?.[1];
  assert.equal(define('ELECTRON_GUID'), OLD.guid);
  assert.equal(define('ELECTRON_EXE'), OLD.exe);
  assert.equal(define('ELECTRON_UNINSTALLER'), OLD.uninstaller);
  // The app looks for the same install before it removes the cache of the old updater.
  assert.ok(read('src-tauri/app/src/updater_cache.rs').includes(`const ELECTRON: &str = "${OLD.guid}";`));
  assert.ok(read('src-tauri/core/src/updater_cache.rs').includes(`const FOLDER: &str = "${OLD.updaterCache}";`));
});

test('the handover leaves it to the old uninstaller to close 0.1.x', () => {
  // The Restart Manager closes every program that has the file open, also one that only reads it.
  // CheckIfAppIsRunning uses it too; the uninstall hook may, for the app's own file.
  // The uninstaller of 0.1.x closes only the programs that run from its folder.
  const handover = hooks.slice(hooks.indexOf('!macro NSIS_HOOK_PREINSTALL'));
  assert.doesNotMatch(handover, /RestartManager|CheckIfAppIsRunning/);
});

test('every release moves 0.1.x, and a pre-release does not', () => {
  const steps = read('.github/workflows/release.yml').split(/^ {6}- /m);
  const step = (name) => steps.findIndex((text) => text.startsWith(`name: ${name}\n`));
  // After the signing, so that the checksum is of the published file.
  assert.ok(step('Sign the installer') < step('Updater file for 0.1.x'));
  assert.match(steps[step('Updater file for 0.1.x')], /^name: .+\n\s+run: node scripts\/latest-yml\.js\n/);
  assert.match(
    steps[step('Draft release')],
    /if \[\[ "\$TAG" != \*-\* \]\]; then updater\+=\("\$DIST\/latest\.yml"\); fi/
  );
});

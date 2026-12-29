// Guards for values that the app, package.json and the NSIS scripts must share,
// for both builds: Electron (0.1.x) and Tauri (0.2.0, src-tauri/).
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const { AppInfo } = require('app-builder-lib');
const { UUID } = require('builder-util-runtime');
const { publicKey } = require('../scripts/latest-json');
const { outputNames, checkInstallerSize } = require('../scripts/tauri-dist');

const root = path.join(__dirname, '..');
const read = (file) => fs.readFileSync(path.join(root, file), 'utf8');
const main = read('src/main/main.js');
const pkg = JSON.parse(read('package.json'));
const nsh = read('build/installer.nsh');
const tauri = JSON.parse(read('src-tauri/app/tauri.conf.json'));
const { bundle } = tauri;
const { nsis } = bundle.windows;
// Without comments, so a word in one cannot satisfy or break a check.
const hooks = read(path.join('src-tauri/app', nsis.installerHooks)).replace(/^\s*;.*$/gm, '');

test('main.js uses the same app id as electron-builder', () => {
  const appId = main.match(/^const APP_ID = '([^']+)';$/m)?.[1];
  assert.equal(appId, 'com.arkaslittlemind.tokenhuddle');
  assert.equal(pkg.build.appId, appId);
});

test('the uninstaller passes the flag main.js listens for, and never during an upgrade', () => {
  assert.ok(main.includes("process.argv.includes('--uninstall-cleanup')"), 'main.js has no cleanup flag');
  assert.match(
    nsh,
    /!macro customUnInstall\s+\$\{ifNot\} \$\{isUpdated\}\s+ExecWait '"\$INSTDIR\\\$\{APP_EXECUTABLE_FILENAME\}" --uninstall-cleanup'/
  );
  assert.equal(pkg.build.nsis.include, 'build/installer.nsh');
});

test('Token Huddle keeps its data folder on uninstall', () => {
  // A linked user's own status line calls the script in that folder.
  assert.notEqual(pkg.build.nsis.deleteAppDataOnUninstall, true);
  assert.doesNotMatch(hooks, /\b(Delete|RMDir)\b/i);
});

test('the Tauri build keeps the 0.1.x app id, name and version source', () => {
  // The Start menu shortcut carries the identifier, which Windows toasts need.
  assert.equal(tauri.identifier, pkg.build.appId);
  // "Start with Windows" has to find the entry that 0.1.x wrote.
  assert.ok(read('src-tauri/app/src/login_item.rs').includes(`const NAME: PCWSTR = w!("${pkg.build.appId}");`));
  assert.equal(tauri.productName, pkg.productName);
  assert.equal(path.resolve(root, 'src-tauri/app', tauri.version), path.join(root, 'package.json'));
  assert.equal(bundle.publisher, pkg.author);
  assert.equal(bundle.copyright, pkg.build.copyright);
});

test('the Tauri installer is per user and carries the WebView2 bootstrapper', () => {
  assert.equal(bundle.active, true);
  assert.deepEqual(bundle.targets, ['nsis']);
  assert.equal(nsis.installMode, 'currentUser');
  assert.equal(bundle.windows.webviewInstallMode.type, 'embedBootstrapper');
});

test('the Tauri build takes updates only from the releases of this project, signed for their version', () => {
  const { owner, repo } = pkg.build.publish;
  assert.deepEqual(Object.keys(tauri.plugins), ['updater']);
  const { pubkey, ...updater } = tauri.plugins.updater;
  // The release key. Installed copies trust only this one, so another key here
  // would leave them without updates.
  assert.equal(publicKey(pubkey).id, 'cca3e24ce819ffff');
  // The whole of it, so that no other server and no "dangerous" option gets in.
  assert.deepEqual(updater, {
    endpoints: [`https://github.com/${owner}/${repo}/releases/latest/download/latest.json`],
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
    ['name: Sign the Tauri installer']
  );
});

test('the Tauri packages have the names of the 0.1.x release files', () => {
  const names = outputNames('0.2.0');
  assert.deepEqual(names, {
    installer: 'Token-Huddle-Setup-0.2.0.exe',
    portable: 'Token-Huddle-0.2.0-portable.exe',
  });
  const electronName = (pattern) => pattern.replace('${version}', '0.2.0').replace('${ext}', 'exe');
  assert.equal(names.installer, electronName(pkg.build.nsis.artifactName));
  assert.equal(names.portable, electronName(pkg.build.portable.artifactName));
});

test('an installer over 15 MB fails the build', () => {
  assert.doesNotThrow(() => checkInstallerSize(15_000_000));
  assert.throws(() => checkInstallerSize(15_000_001), /15\.0 MB.*limit/s);
});

test('the Tauri uninstaller runs the cleanup after the app is closed, and never during an upgrade', () => {
  assert.match(
    hooks,
    new RegExp(
      [
        String.raw`!macro NSIS_HOOK_PREUNINSTALL`,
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

test('the Tauri installer looks for the Electron install under the names that electron-builder gave it', () => {
  const define = (name) => hooks.match(new RegExp(`^!define ${name} "(.+)"$`, 'm'))?.[1];
  // Its namespace for the id of an app without a guid of its own (NsisTarget.js).
  const namespace = UUID.parse('50e065bc-3134-11e6-9bab-38c9862bdaf3');
  assert.equal(pkg.build.nsis.guid, undefined);
  assert.equal(define('ELECTRON_GUID'), UUID.v5(pkg.build.appId, namespace));
  assert.equal(define('ELECTRON_EXE'), `${pkg.build.productName}.exe`);
  assert.equal(define('ELECTRON_UNINSTALLER'), `Uninstall ${pkg.build.productName}.exe`);
  // The app looks for the same install before it removes the cache of the old updater.
  assert.ok(
    read('src-tauri/app/src/updater_cache.rs').includes(`const ELECTRON: &str = "${define('ELECTRON_GUID')}";`)
  );
});

test('the handover leaves it to the old uninstaller to close 0.1.x', () => {
  // The Restart Manager closes every program that has the file open, also one that only reads it.
  // CheckIfAppIsRunning uses it too; the uninstall hook may, for the app's own file.
  const handover = hooks.slice(hooks.indexOf('!macro NSIS_HOOK_PREINSTALL'));
  assert.doesNotMatch(handover, /RestartManager|CheckIfAppIsRunning/);
  // What electron-builder's uninstaller does instead: only programs that run from its folder.
  const template = path.dirname(require.resolve('app-builder-lib/package.json'));
  const closing = fs.readFileSync(
    path.join(template, 'templates/nsis/include/allowOnlyOneInstallerInstance.nsh'),
    'utf8'
  );
  assert.match(
    closing,
    /\$\$_\.Path\.StartsWith\('\$INSTDIR', 'CurrentCultureIgnoreCase'\)\} \| % \{ Stop-Process -Id/
  );
});

test('the Tauri build removes the folder that electron-builder gave the old updater', () => {
  const { updaterCacheDirName } = new AppInfo({ metadata: pkg, config: pkg.build, projectDir: root }, null);
  assert.equal(updaterCacheDirName, 'token-huddle-updater');
  assert.ok(read('src-tauri/core/src/updater_cache.rs').includes(`const FOLDER: &str = "${updaterCacheDirName}";`));
});

test('a release of the Tauri build moves 0.1.x, and a pre-release does not', () => {
  const steps = read('.github/workflows/release.yml').split(/^ {6}- /m);
  const step = (name) => steps.findIndex((text) => text.startsWith(`name: ${name}\n`));
  // After the signing, so that the checksum is of the published file.
  assert.ok(step('Sign the Tauri installer') < step('Updater file for 0.1.x'));
  assert.match(
    steps[step('Updater file for 0.1.x')],
    /if: env\.DIST == 'dist\/tauri'\s+run: node scripts\/latest-yml\.js/
  );
  assert.match(
    steps[step('Draft release')],
    /if \[\[ "\$TAG" != \*-\* \]\]; then updater\+=\("\$DIST\/latest\.yml"\); fi/
  );
});

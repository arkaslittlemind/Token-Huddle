const test = require('node:test');
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const { GitHubProvider } = require('electron-updater/out/providers/GitHubProvider');
const { findFile } = require('electron-updater/out/providers/Provider');
const { NsisUpdater } = require('electron-updater/out/NsisUpdater');
const { latestYml } = require('../scripts/latest-yml');
const { build } = require('../package.json');

const RELEASES = 'https://github.com/arkaslittlemind/token-huddle/releases';

/** What electron-updater of 0.1.x finds, with GitHub answering from `pages`. */
async function check(pages) {
  const asked = [];
  const request = async ({ protocol, hostname, path }) => {
    const url = `${protocol}//${hostname}${path}`;
    asked.push(url);
    if (!(url in pages)) throw new Error(`404 ${url}`);
    return pages[url];
  };
  const updater = { allowPrerelease: false, channel: null, currentVersion: '0.1.4', fullChangelog: false };
  const provider = new GitHubProvider(build.publish, updater, { executor: { request }, platform: 'win32' });
  const info = await provider.getLatestVersion();
  return { asked, info, file: findFile(provider.resolveFiles(info), 'exe') };
}

const entry = (tag) =>
  `<entry><title>${tag}</title><link href="${RELEASES}/tag/${tag}"/><content>Notes</content></entry>`;

test('0.1.x finds the Tauri installer of the latest release in latest.yml, with its checksum', async () => {
  const installer = Buffer.from('the installer');
  const { info, file } = await check({
    [`${RELEASES}.atom`]: `<feed>${entry('v0.2.0')}</feed>`,
    [`${RELEASES}/latest`]: '{"tag_name":"v0.2.0"}',
    [`${RELEASES}/download/v0.2.0/latest.yml`]: latestYml({
      version: '0.2.0',
      installer,
      date: new Date('2027-01-02T03:04:05.678Z'),
    }),
  });
  assert.equal(info.version, '0.2.0');
  assert.equal(info.releaseDate, '2027-01-02T03:04:05.678Z');
  assert.equal(file.url.href, `${RELEASES}/download/v0.2.0/Token-Huddle-Setup-0.2.0.exe`);
  assert.equal(file.info.size, 13);
  assert.equal(file.info.sha512, crypto.createHash('sha512').update(installer).digest('base64'));
});

test('0.1.x does not see a pre-release, even as the newest one', async () => {
  const { asked, info } = await check({
    [`${RELEASES}.atom`]: `<feed>${entry('v0.2.0-rc.1')}${entry('v0.1.4')}</feed>`,
    [`${RELEASES}/latest`]: '{"tag_name":"v0.1.4"}',
    [`${RELEASES}/download/v0.1.4/latest.yml`]: 'version: 0.1.4\npath: Token-Huddle-Setup-0.1.4.exe\nsha512: abc\n',
  });
  assert.equal(info.version, '0.1.4');
  assert.ok(!asked.some((url) => url.includes('rc.1')));
});

test('0.1.x starts the installer with the arguments that the handover check uses', () => {
  const starts = [];
  const updater = { installerPath: 'setup.exe', spawnLog: async (file, args) => starts.push([file, args]) };
  // main.js: quitAndInstall(true, true)
  NsisUpdater.prototype.doInstall.call(updater, { isSilent: true, isForceRunAfter: true });
  assert.deepEqual(starts, [['setup.exe', ['--updated', '/S', '--force-run']]]);
});

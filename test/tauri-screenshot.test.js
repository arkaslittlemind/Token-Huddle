const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { plan, writeSettings } = require('../scripts/tauri-screenshot');
const { SCREENSHOT_MARK, checkNoScreenshotMode } = require('../scripts/tauri-dist');

const cwd = path.resolve('somewhere');
const planned = (...argv) => plan(argv, { cwd, temp: path.resolve('temp'), env: { PATH: 'kept' } });

test('without flags it captures the demo widget as screenshot.png, dark, solid, 100 and full', () => {
  const { args, env, settings, profile } = planned();
  assert.deepEqual(args, [`--screenshot=${path.join(cwd, 'screenshot.png')}`, `--screenshot-profile=${profile}`]);
  assert.equal(env.TOKEN_HUDDLE_DEMO, '1');
  assert.equal(env.PATH, 'kept');
  assert.deepEqual(settings, { theme: 'dark', style: 'solid', size: 100, compact: false, onboarded: true });
});

test('the profile and the WebView2 folder are its own, not those of the app', () => {
  const { env, profile } = planned();
  assert.equal(path.dirname(profile), path.resolve('temp'));
  assert.equal(path.dirname(env.WEBVIEW2_USER_DATA_FOLDER), profile);
});

test('the flags of the Electron command do the same here', () => {
  const { env, settings, args } = planned(
    'shots/a.png',
    '--real',
    '--settings',
    '--theme=light',
    '--style=translucent',
    '--size=130',
    '--view=compact'
  );
  assert.equal(env.TOKEN_HUDDLE_DEMO, undefined);
  assert.deepEqual(settings, { theme: 'light', style: 'translucent', size: 130, compact: true, onboarded: true });
  assert.equal(args[0], `--screenshot=${path.join(cwd, 'shots', 'a.png')}`);
  assert.equal(args[2], `--screenshot-settings=${path.join(cwd, 'shots', 'a-settings.png')}`);
});

test('the first-run welcome is captured in the settings image', () => {
  const { settings, args } = planned('b.PNG', '--onboarding');
  assert.equal(settings.onboarded, false);
  assert.equal(args[2], `--screenshot-settings=${path.join(cwd, 'b-settings.png')}`);
});

test('one run never leaks its look into the next, and other saved fields stay', (t) => {
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'huddle-screenshot-test-'));
  t.after(() => fs.rmSync(profile, { recursive: true, force: true }));
  const file = path.join(profile, 'settings.json');
  const read = () => JSON.parse(fs.readFileSync(file, 'utf8'));
  fs.writeFileSync(file, JSON.stringify({ x: 5, theme: 'light', size: 130, compact: true, onboarded: false }));

  writeSettings(profile, planned().settings);

  assert.deepEqual(read(), {
    x: 5,
    theme: 'dark',
    size: 100,
    compact: false,
    onboarded: true,
    style: 'solid',
  });
  fs.writeFileSync(file, 'not json');
  writeSettings(profile, planned().settings);
  assert.equal(read().theme, 'dark');
});

test('a release build with the screenshot mode in it is refused', () => {
  const source = fs.readFileSync(path.join(__dirname, '../src-tauri/app/src/screenshot.rs'), 'utf8');
  assert(source.includes(SCREENSHOT_MARK), 'The mark must be a text of the mode');
  const exe = (text) => Buffer.concat([Buffer.from([0, 255, 7]), Buffer.from(text), Buffer.from([0])]);
  assert.doesNotThrow(() => checkNoScreenshotMode(exe('something else')));
  assert.throws(() => checkNoScreenshotMode(exe(`x${SCREENSHOT_MARK}y`)), /screenshot mode/);
});

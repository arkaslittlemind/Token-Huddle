// Runs the Electron app's Connect, Disconnect and link for Claude Code
// (src/main/providers/claude.js) on the settings files in
// test/fixtures/connect-parity/cases.json. The Rust port runs them on the same
// files and must leave the same text (src-tauri/core/tests/connect_parity.rs).
//
//   node scripts/connect-parity.js    writes expected.json again

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { connection, SCRIPT } = require('../src/main/providers/claude');

const FOLDER = path.join(__dirname, '..', 'test', 'fixtures', 'connect-parity');
const EXPECTED = path.join(FOLDER, 'expected.json');

/** One case, in throwaway folders: what each step answers and leaves on disk. */
async function run({ settings, key = 'claude' }) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'huddle-parity-'));
  try {
    const home = path.join(root, 'home');
    const dataDir = path.join(root, 'bridge');
    fs.mkdirSync(home);
    // A command has only forward slashes, so the folder needs no JSON escapes in the files.
    const data = dataDir.replace(/\\/g, '/');
    const mask = (text) => text.replaceAll(data, '{data}').replaceAll(root, '{root}').replaceAll('\\', '/');
    const read = (name) => {
      const file = path.join(home, name);
      return fs.existsSync(file) ? fs.readFileSync(file, 'utf8').replaceAll(data, '{data}') : null;
    };
    if (settings !== null) fs.writeFileSync(path.join(home, 'settings.json'), settings.replaceAll('{data}', data));

    const context = { options: { home }, key, dataDir, platform: 'win32' };
    const status = async () => (await connection.status(context)).state;
    const attempt = (step) =>
      step(context).then(
        () => null,
        (error) => mask(error.message)
      );
    const { file, adds, backup } = connection.plan(context);
    const result = { plan: { file: mask(file), adds: mask(JSON.stringify(adds, null, 2)), backup: mask(backup) } };
    result.before = await status();
    result.connect = await attempt(connection.connect);
    result.connected = [await status(), read('settings.json'), read('settings.json.token-huddle-backup')];
    // What a settings file that cannot be parsed says here is V8's own text.
    if (result.before !== 'error') result.disconnect = await attempt(connection.disconnect);
    result.disconnected = [await status(), read('settings.json')];
    const linked = await connection.link(context);
    result.link = { prefix: mask(linked.prefix), file: mask(linked.file) };
    return result;
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
}

async function runAll() {
  const cases = JSON.parse(fs.readFileSync(path.join(FOLDER, 'cases.json'), 'utf8'));
  const results = {};
  for (const item of cases) results[item.name] = await run(item);
  return { script: SCRIPT, results };
}

module.exports = { runAll, EXPECTED };

if (require.main === module) {
  runAll().then((results) => fs.writeFileSync(EXPECTED, `${JSON.stringify(results, null, 2)}\n`));
}

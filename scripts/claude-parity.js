// Runs the Electron Claude provider on the folders described in
// test/fixtures/claude-parity/cases.json. The Rust port reads the same folders
// and must give the same cards (src-tauri/core/tests/parity.rs).
//
//   node scripts/claude-parity.js    writes expected.json again

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { collect, sanitize } = require('../src/main/instances');

const FOLDER = path.join(__dirname, '..', 'test', 'fixtures', 'claude-parity');
const EXPECTED = path.join(FOLDER, 'expected.json');
const NOW = Date.parse('2026-11-17T12:00:00Z');

const json = (value) => (typeof value === 'string' ? value : JSON.stringify(value));
const text = (content) => (Array.isArray(content) ? content.map(json).join('\n') : json(content));

/** The cards for one case, read from a throwaway folder. */
async function run({ instances, files }) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'huddle-parity-'));
  try {
    const dataDir = path.join(root, 'data');
    fs.mkdirSync(dataDir);
    // JSON strings escape a backslash; the bridge command only has forward slashes.
    const data = dataDir.replace(/\\/g, '/');
    for (const [name, content] of Object.entries(files)) {
      const file = path.join(root, name);
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, text(content).replaceAll('{data}', data));
    }
    const list = instances.map(({ home, ...card }) => ({
      provider: 'claude',
      ...card,
      options: { home: path.join(root, home) },
    }));
    return await collect({ instances: sanitize(list), dataDir, now: NOW });
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
}

async function runAll() {
  const cases = JSON.parse(fs.readFileSync(path.join(FOLDER, 'cases.json'), 'utf8'));
  const results = {};
  for (const item of cases) results[item.name] = await run(item);
  return results;
}

module.exports = { runAll, EXPECTED };

if (require.main === module) {
  runAll().then((results) => fs.writeFileSync(EXPECTED, `${JSON.stringify(results, null, 2)}\n`));
}

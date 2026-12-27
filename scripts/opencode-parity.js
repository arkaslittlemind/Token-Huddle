// Runs the Electron OpenCode provider on the databases described in
// test/fixtures/opencode-parity/cases.json. The Rust port builds the same
// databases and must give the same cards (src-tauri/core/tests/opencode_parity.rs).
//
//   node scripts/opencode-parity.js    writes expected.json again

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { DatabaseSync } = require('node:sqlite');
const { collect, sanitize } = require('../src/main/instances');

const FOLDER = path.join(__dirname, '..', 'test', 'fixtures', 'opencode-parity');
const EXPECTED = path.join(FOLDER, 'expected.json');
const NOW = Date.parse('2026-11-17T12:00:00Z');

/** The card for one database, built in a throwaway folder. */
async function run(statements) {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), 'huddle-parity-'));
  try {
    const db = new DatabaseSync(path.join(home, 'opencode.db'));
    for (const sql of statements) db.exec(sql.replaceAll('{now}', NOW));
    db.close();
    const instances = sanitize([{ provider: 'opencode', options: { home } }]);
    return (await collect({ instances, dataDir: home, now: NOW }))[0];
  } finally {
    fs.rmSync(home, { recursive: true, force: true });
  }
}

async function runAll() {
  const { schema, cases } = JSON.parse(fs.readFileSync(path.join(FOLDER, 'cases.json'), 'utf8'));
  const results = {};
  for (const { name, sql } of cases) results[name] = await run([...schema, ...sql]);
  return results;
}

module.exports = { runAll, EXPECTED };

if (require.main === module) {
  runAll().then((results) => fs.writeFileSync(EXPECTED, `${JSON.stringify(results, null, 2)}\n`));
}

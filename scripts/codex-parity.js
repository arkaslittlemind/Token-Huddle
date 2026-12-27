// Runs the Electron Codex provider on the folders and app-server answers
// described in test/fixtures/codex-parity/cases.json. The Rust port gets the
// same ones and must give the same cards (src-tauri/core/tests/codex_parity.rs).
//
//   node scripts/codex-parity.js    writes expected.json again

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { collect, sanitize } = require('../src/main/instances');

const FIXTURES = path.join(__dirname, '..', 'test', 'fixtures');
const FOLDER = path.join(FIXTURES, 'codex-parity');
const EXPECTED = path.join(FOLDER, 'expected.json');
const NOW = Date.parse('2026-11-17T12:00:00Z');

function text(line) {
  if (typeof line === 'string') return line;
  return line.pad ? 'x'.repeat(line.pad) : JSON.stringify(line);
}

/** The card after each step of one case, read from a throwaway folder. */
async function run({ files, answer, steps }, index) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'huddle-parity-'));
  try {
    fs.mkdirSync(path.join(root, 'home'));
    for (const { path: name, age, lines } of files) {
      const file = path.join(root, 'home', 'sessions', name);
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, lines.map(text).join('\n'));
      const time = new Date(NOW - age * 1000);
      fs.utimesSync(file, time, time);
    }
    const answerFile = path.join(root, 'answer.json');
    if (answer) fs.writeFileSync(answerFile, JSON.stringify(answer));

    const cards = [];
    for (const { after, codex = 'fail', home = 'home', localOnly = false, force = false } of steps) {
      const mode = codex === 'answer' ? answerFile : codex;
      const command = `node "${path.join(FIXTURES, 'fake-codex.js')}" "${mode}"`;
      // A key of its own: `collect` keeps the last answer of each card.
      const card = { key: `codex-${index}`, provider: 'codex', options: { home: path.join(root, home), command } };
      cards.push(...(await collect({ instances: sanitize([card]), localOnly, force, now: NOW + after * 1000 })));
    }
    return cards;
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
}

async function runAll() {
  const cases = JSON.parse(fs.readFileSync(path.join(FOLDER, 'cases.json'), 'utf8'));
  const cards = await Promise.all(cases.map(run));
  return Object.fromEntries(cases.map((item, index) => [item.name, cards[index]]));
}

module.exports = { runAll, EXPECTED };

if (require.main === module) {
  runAll().then((results) => fs.writeFileSync(EXPECTED, `${JSON.stringify(results, null, 2)}\n`));
}

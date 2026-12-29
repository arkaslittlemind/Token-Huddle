const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { DatabaseSync } = require('node:sqlite');
const { fixtures, summarize, NOW } = require('../scripts/performance-data');

test('measurement summaries preserve variability and reject missing or invalid samples', () => {
  assert.deepEqual(summarize([9, 1, 5, 3]), { count: 4, median: 4, min: 1, max: 9 });
  for (const values of [[], [NaN], [-1], [Infinity]]) assert.throws(() => summarize(values));
});

/** The tokens of one account's records, each message once, and the times they carry. */
function claudeRecords(home) {
  const folder = path.join(home, 'projects');
  const lines = fs.readdirSync(folder).flatMap((file) => {
    const text = fs.readFileSync(path.join(folder, file), 'utf8');
    return text.trim().split('\n').map(JSON.parse);
  });
  return lines.map(({ timestamp, message }) => ({
    id: message.id,
    time: Date.parse(timestamp),
    tokens: message.usage.input_tokens + message.usage.output_tokens,
  }));
}

function opencodeRecords(home, table) {
  const db = new DatabaseSync(path.join(home, 'opencode.db'), { readOnly: true });
  try {
    const rows = db.prepare(`select id, time_created as time, data from ${table}`).all();
    return rows.map(({ id, time, data }) => {
      const { input, output } = JSON.parse(data).tokens;
      return { id, time, tokens: input + output };
    });
  } finally {
    db.close();
  }
}

test('generated accounts have the totals of the manifest, at the given time', (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'huddle-fixture-test-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  assert.throws(() => fixtures(root, 'invalid'));
  for (const now of [NOW, new Date(2027, 4, 2, 10).getTime()]) {
    const dataset = fixtures(path.join(root, String(now)), 'small', now);
    assert.equal(dataset.now, now);
    assert.equal(dataset.manifest.length, 6);
    for (const { key, expectedTokens } of dataset.manifest) {
      const [provider, account] = key.split('-');
      if (provider === 'codex') continue;
      const { home } = dataset.instances.find((item) => item.key === key).options;
      const records = provider === 'claude' ? claudeRecords(home) : opencodeRecords(home, 'message');
      assert.equal(new Set(records.map(({ id }) => id)).size, 100);
      assert.ok(records.every(({ time }) => time === now));
      const total = records.reduce((sum, { tokens }) => sum + tokens, 0);
      assert.equal(total, expectedTokens);
      assert.equal(total, account === '0' ? 1500 : 1600);
      // OpenCode's second table holds the same messages, which must count once.
      if (provider === 'opencode') assert.deepEqual(opencodeRecords(home, 'session_message'), records);
    }
  }
});

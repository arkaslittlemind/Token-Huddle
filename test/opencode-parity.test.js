const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const { runAll, EXPECTED } = require('../scripts/opencode-parity');

test('the OpenCode readings the Rust port is compared with are what this app shows', async () => {
  assert.deepEqual(await runAll(), JSON.parse(fs.readFileSync(EXPECTED, 'utf8')));
});

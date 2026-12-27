const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const { runAll, EXPECTED } = require('../scripts/claude-parity');

test(
  'the readings the Rust port is compared with are what this app shows',
  { skip: process.platform !== 'win32' && 'the status line works on Windows only' },
  async () => {
    assert.deepEqual(await runAll(), JSON.parse(fs.readFileSync(EXPECTED, 'utf8')));
  }
);

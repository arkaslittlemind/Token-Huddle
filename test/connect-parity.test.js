const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const { runAll, EXPECTED } = require('../scripts/connect-parity');

test(
  'the files the Rust port of Connect is compared with are what this app writes',
  { skip: process.platform !== 'win32' && 'connecting works on Windows only' },
  async () => {
    assert.deepEqual(await runAll(), JSON.parse(fs.readFileSync(EXPECTED, 'utf8')));
  }
);

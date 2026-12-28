const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const { walk, EXPECTED } = require('../scripts/updates-parity');

test('the update states the Tauri port is compared with are what this app gives', () => {
  assert.deepEqual(walk(), JSON.parse(fs.readFileSync(EXPECTED, 'utf8')));
});

const test = require('node:test');
const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');

test('the settings results the Tauri port is compared with are what this app gives', () => {
  const script = path.join(__dirname, '..', 'scripts', 'settings-parity.js');
  const now = execFileSync(process.execPath, [script, '--print'], { encoding: 'utf8' });
  const expected = fs.readFileSync(path.join(__dirname, 'fixtures', 'settings-parity', 'expected.json'), 'utf8');
  assert.deepEqual(JSON.parse(now), JSON.parse(expected));
});

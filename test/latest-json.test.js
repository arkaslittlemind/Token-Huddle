const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { publicKey, checkSignature, latestJson } = require('../scripts/latest-json');

const read = (name) => fs.readFileSync(path.join(__dirname, 'fixtures', 'updater', name));
const pubkey = read('public-key.txt').toString();
const signed = (name) => ({
  installer: read('setup.bin'),
  signature: read(name).toString(),
  pubkey,
  version: '99.0.0',
});

test('the public key must be set before a release is built', () => {
  assert.doesNotThrow(() => publicKey(pubkey));
  for (const text of ['', 'PLACEHOLDER: the public key', read('setup-99.0.0.sig').toString()]) {
    assert.throws(() => publicKey(text), /not a public key yet/);
  }
});

test('only an installer that installed copies accept gets a latest.json', () => {
  assert.doesNotThrow(() => checkSignature(signed('setup-99.0.0.sig')));
  assert.throws(() => checkSignature(signed('setup-other-key.sig')), /another key/);
  assert.throws(() => checkSignature(signed('setup-98.0.0.sig')), /not signed for version 99\.0\.0/);
  assert.throws(() => checkSignature(signed('setup-no-version.sig')), /not signed for version 99\.0\.0/);
  assert.throws(() => checkSignature({ ...signed('setup-99.0.0.sig'), signature: '' }), /not valid/);
  const changed = { ...signed('setup-99.0.0.sig'), installer: Buffer.from('another file') };
  assert.throws(() => checkSignature(changed), /does not match/);
});

test('a version that was written into the signature afterwards does not count', () => {
  const text = Buffer.from(read('setup-98.0.0.sig').toString(), 'base64').toString();
  const forged = Buffer.from(text.replace('version:98.0.0', 'version:99.0.0')).toString('base64');
  assert.throws(() => checkSignature({ ...signed('setup-98.0.0.sig'), signature: forged }), /does not match/);
});

test('latest.json names the installer in the release of its version', () => {
  assert.deepEqual(latestJson({ version: '0.2.0-rc.1', signature: 'abc' }), {
    version: '0.2.0-rc.1',
    platforms: {
      'windows-x86_64': {
        signature: 'abc',
        url: 'https://github.com/arkaslittlemind/token-huddle/releases/download/v0.2.0-rc.1/Token-Huddle-Setup-0.2.0-rc.1.exe',
      },
    },
  });
});

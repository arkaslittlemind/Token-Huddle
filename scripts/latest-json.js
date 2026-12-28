// Writes dist/tauri/latest.json, which the Tauri build reads to find a new
// version, for the signed installer beside it. The release workflow runs it.
// It stops when installed copies would refuse the installer: they accept only
// one signed for its version, with the key pair of tauri.conf.json.
//
//   node scripts/latest-json.js --check-key    only checks that the public key is set
//   node scripts/latest-json.js
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const { version } = require('../package.json');
const { outputNames } = require('./tauri-dist');

const root = path.join(__dirname, '..');
const CONFIG = path.join(root, 'src-tauri', 'app', 'tauri.conf.json');
const DOWNLOADS = 'https://github.com/arkaslittlemind/token-huddle/releases/download';
// What comes before the 32 bytes of an Ed25519 key in its standard (SPKI) form.
const SPKI_PREFIX = Buffer.from('302a300506032b6570032100', 'hex');

/** The lines of a minisign file, which Tauri keeps as base64. */
const lines = (text) => Buffer.from(text, 'base64').toString('utf8').split(/\r?\n/);

/** A minisign key: 2 bytes algorithm, 8 bytes key id, 32 bytes key. */
function publicKey(text) {
  const key = Buffer.from(lines(text)[1] ?? '', 'base64');
  if (key.length !== 42 || key.toString('latin1', 0, 2) !== 'Ed') {
    throw new Error('plugins.updater.pubkey in tauri.conf.json is not a public key yet (see README, Releasing)');
  }
  return {
    id: key.toString('hex', 2, 10),
    key: crypto.createPublicKey({
      key: Buffer.concat([SPKI_PREFIX, key.subarray(10)]),
      format: 'der',
      type: 'spki',
    }),
  };
}

/** Throws unless installed copies with this public key accept the installer as `version`. */
function checkSignature({ installer, signature, pubkey, version }) {
  const { id, key } = publicKey(pubkey);
  const [, signed = '', comment = '', whole = ''] = lines(signature);
  const bytes = Buffer.from(signed, 'base64');
  // ED: the signature is of the file's BLAKE2b hash.
  if (bytes.length !== 74 || bytes.toString('latin1', 0, 2) !== 'ED') throw new Error('The signature is not valid');
  if (bytes.toString('hex', 2, 10) !== id) {
    throw new Error('The installer is signed with another key than the public key in tauri.conf.json');
  }
  const own = bytes.subarray(10);
  const trusted = comment.replace(/^trusted comment: /, '');
  const hash = crypto.createHash('blake2b512').update(installer).digest();
  if (
    !crypto.verify(null, hash, key, own) ||
    !crypto.verify(null, Buffer.concat([own, Buffer.from(trusted)]), key, Buffer.from(whole, 'base64'))
  ) {
    throw new Error('The signature does not match the installer');
  }
  if (!trusted.split('\t').includes(`version:${version}`)) {
    throw new Error(`The installer is not signed for version ${version}`);
  }
}

function latestJson({ version, signature }) {
  const url = `${DOWNLOADS}/v${version}/${outputNames(version).installer}`;
  // The portable build reads the same entry, only for the version.
  return { version, platforms: { 'windows-x86_64': { signature, url } } };
}

function main(argv) {
  const { pubkey } = JSON.parse(fs.readFileSync(CONFIG, 'utf8')).plugins.updater;
  publicKey(pubkey);
  if (argv.includes('--check-key')) return;
  const folder = path.join(root, 'dist', 'tauri');
  const setup = path.join(folder, outputNames(version).installer);
  const signature = fs.readFileSync(`${setup}.sig`, 'utf8').trim();
  checkSignature({ installer: fs.readFileSync(setup), signature, pubkey, version });
  fs.writeFileSync(
    path.join(folder, 'latest.json'),
    `${JSON.stringify(latestJson({ version, signature }), null, 2)}\n`
  );
}

if (require.main === module) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    process.stderr.write(`${error.message}\n`);
    process.exitCode = 1;
  }
}

module.exports = { publicKey, checkSignature, latestJson };

// Writes dist/tauri/latest.yml, which 0.1.x (electron-updater) reads to find a
// new version, for the Tauri installer beside it. The release workflow runs it.
//
//   node scripts/latest-yml.js
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const { version } = require('../package.json');
const { outputNames } = require('./tauri-dist');

/** The same fields that electron-builder writes. */
function latestYml({ version, installer, date }) {
  const name = outputNames(version).installer;
  const sha512 = crypto.createHash('sha512').update(installer).digest('base64');
  return [
    `version: ${version}`,
    'files:',
    `  - url: ${name}`,
    `    sha512: ${sha512}`,
    `    size: ${installer.length}`,
    `path: ${name}`,
    `sha512: ${sha512}`,
    `releaseDate: '${date.toISOString()}'`,
    '',
  ].join('\n');
}

if (require.main === module) {
  const folder = path.join(__dirname, '..', 'dist', 'tauri');
  const installer = fs.readFileSync(path.join(folder, outputNames(version).installer));
  fs.writeFileSync(path.join(folder, 'latest.yml'), latestYml({ version, installer, date: new Date() }));
}

module.exports = { latestYml };

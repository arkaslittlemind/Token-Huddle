const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { latestYml } = require('../scripts/latest-yml');

// The file that the updater of 0.1.x (electron-updater) reads. 0.1.4 stays installed until its user
// updates, so the format must stay the one of the file that was published with it.
test('latest.yml has the format of the one published with 0.1.4', () => {
  const published = fs.readFileSync(path.join(__dirname, 'fixtures', 'latest-0.1.4.yml'), 'utf8');
  const installer = Buffer.from('the installer');
  const sha512 = 'WfxhuRAuQi2fMsvL4NXfvOXQ5f2phj/EJEiUJIJ6B/27W2r/gpCttIR9UC0AxHdo4mCMzfMw4RfURj+cDxAQKA==';
  // Of "the installer", from another program: printf 'the installer' | openssl dgst -sha512 -binary | base64 -w0
  const ours = 'TfqFrGJBqEZ400N7Uyv5cxql7JcmugHMgTuy+gaql+Qu0xEfgWrocEusJJKB9o3yUCl/KGL/sE/RB98SGzySeA==';
  const expected = published
    .replaceAll('0.1.4', '0.2.0')
    .replaceAll(sha512, ours)
    .replace('size: 121968185', 'size: 13');
  assert.equal(latestYml({ version: '0.2.0', installer, date: new Date('2026-11-19T07:39:27.922Z') }), expected);
});

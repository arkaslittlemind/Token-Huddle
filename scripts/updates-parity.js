// Walks every state that src/main/updates.js can reach with the events below,
// and writes down where each event leads and what each state shows. The Rust
// port takes the same walk (src-tauri/core/tests/updates_parity.rs).
//
//   node scripts/updates-parity.js    writes expected.json again

const fs = require('node:fs');
const path = require('node:path');
const { INITIAL, isBusy, present, reduce } = require('../src/main/updates');

const EXPECTED = path.join(__dirname, '..', 'test', 'fixtures', 'updates-parity', 'expected.json');

const EVENTS = [
  { type: 'checking' },
  { type: 'checking', manual: true },
  { type: 'not-available' },
  ...['0.2.0', '0.3.0-rc.1', 'v0.2.0', '0.2.0/../x', ''].map((version) => ({ type: 'available', version })),
  { type: 'install-clicked' },
  // The null is a percentage that is not a number.
  ...[0, 41.4, 41.5, 100, 140, -3, null].map((percent) => ({ type: 'progress', percent })),
  { type: 'downloaded' },
  { type: 'error' },
  { type: 'disabled' },
];

const OPTIONS = [true, false].flatMap((packaged) =>
  [true, false].flatMap((portable) => [true, false].map((enabled) => ({ packaged, portable, enabled })))
);

function walk() {
  const keys = [JSON.stringify(INITIAL)];
  const states = [];
  for (let index = 0; index < keys.length; index++) {
    const state = JSON.parse(keys[index]);
    const next = EVENTS.map((event) => {
      const key = JSON.stringify(reduce(state, event));
      if (!keys.includes(key)) keys.push(key);
      return keys.indexOf(key);
    });
    const views = OPTIONS.map((options) => present(state, options));
    states.push({ busy: isBusy(state), checking: state.status === 'checking', next, views });
  }
  return { events: EVENTS, options: OPTIONS, states };
}

module.exports = { walk, EXPECTED };

if (require.main === module) {
  fs.mkdirSync(path.dirname(EXPECTED), { recursive: true });
  fs.writeFileSync(EXPECTED, `${JSON.stringify(walk(), null, 2)}\n`);
}

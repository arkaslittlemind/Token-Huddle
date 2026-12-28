const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { profileFolder, cardProblems, escapedFrom, sampleProblems } = require('../scripts/profile-tauri');

const instances = ['claude', 'opencode', 'codex'].map((provider) => ({
  key: `${provider}-1`,
  provider,
  label: 'Sample 2',
  enabled: true,
  alerts: false,
  options: { home: path.join('fixtures', provider) },
}));
const dataset = {
  instances,
  manifest: [
    { key: 'claude-1', expectedTokens: 1600 },
    { key: 'opencode-1', expectedTokens: 1_600_000 },
    { key: 'codex-1', expectedTokens: null },
  ],
};
const month = (value) => [
  { label: 'Today', value },
  { label: '30 days', value },
];
const snapshot = () => ({
  ready: true,
  demo: false,
  localOnly: true,
  providers: [
    { key: 'claude-1', state: 'ok', stats: month('1.6k'), windows: [] },
    { key: 'opencode-1', state: 'ok', stats: month('1.6M'), windows: [] },
    { key: 'codex-1', state: 'ok', windows: [{ usedPercent: 26 }] },
  ],
});

test('a measured Tauri build sees only temporary folders and only the synthetic cards', (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'huddle-profile-run-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const inherited = {
    PATH: 'kept',
    TOKEN_HUDDLE_DEMO: '1',
    webview2_additional_browser_arguments: '--inherited',
    CLAUDE_CONFIG_DIR: 'real',
  };

  const { env, settingsFile } = profileFolder(root, { dataset, scenario: 'compact', inherited });

  assert.equal(env.PATH, 'kept');
  assert.equal(env.TOKEN_HUDDLE_DEMO, undefined);
  assert.equal(env.webview2_additional_browser_arguments, undefined);
  assert.equal(env.TOKEN_HUDDLE_LOCAL_ONLY, '1');
  for (const name of ['APPDATA', 'CLAUDE_CONFIG_DIR', 'CODEX_HOME', 'XDG_DATA_HOME', 'WEBVIEW2_USER_DATA_FOLDER']) {
    assert.equal(path.dirname(env[name]), root, name);
    assert.deepEqual(fs.readdirSync(env[name]), name === 'APPDATA' ? ['Token Huddle'] : [], name);
  }
  assert.equal(settingsFile, path.join(env.APPDATA, 'Token Huddle', 'settings.json'));
  assert.deepEqual(JSON.parse(fs.readFileSync(settingsFile, 'utf8')), {
    onboarded: true,
    checkUpdates: false,
    localOnly: true,
    compact: true,
    instances,
  });
});

test('the cards pass only with every synthetic account ok and its exact total', () => {
  assert.deepEqual(cardProblems(snapshot(), dataset), []);

  const old = snapshot();
  old.providers[0].stats = month('0');
  assert.match(cardProblems(old, dataset).join(), /claude-1.*0.*1\.6k/);

  const failed = snapshot();
  failed.providers[1].state = 'error';
  assert.match(cardProblems(failed, dataset).join(), /opencode-1.*error/);

  const rolledOver = snapshot();
  rolledOver.providers[2].windows[0].usedPercent = 0;
  assert.match(cardProblems(rolledOver, dataset).join(), /codex-1.*0/);

  const real = snapshot();
  real.providers.push({ key: 'codex', state: 'ok', windows: [] });
  assert.match(cardProblems(real, dataset).join(), /codex-1,codex/);
});

test('a sample counts only with WebView2 in the tree and the widget in the expected state', () => {
  const good = {
    scenario: 'full',
    processes: [{ name: 'token-huddle.exe' }, { name: 'msedgewebview2.exe' }],
    visible: [true, true],
    instances,
    dataset,
  };
  assert.deepEqual(sampleProblems(good), []);
  assert.deepEqual(sampleProblems({ ...good, scenario: 'hidden', visible: [false, false] }), []);
  assert.match(sampleProblems({ ...good, processes: [{ name: 'token-huddle.exe' }] }).join(), /msedgewebview2\.exe/);
  assert.match(sampleProblems({ ...good, visible: [true, false] }).join(), /hidden/);
  assert.match(sampleProblems({ ...good, scenario: 'hidden', visible: [false, true] }).join(), /visible/);
  assert.match(sampleProblems({ ...good, instances: [...instances, { key: 'codex' }] }).join(), /cards/);
});

test('the hidden widget may close its window, but then WebView2 must have ended and not left the tree', () => {
  const closed = {
    scenario: 'hidden',
    processes: [{ name: 'token-huddle.exe' }],
    visible: [null, null],
    instances,
    dataset,
  };
  assert.deepEqual(sampleProblems(closed), []);
  assert.match(
    sampleProblems({ ...closed, escaped: [{ name: 'msedgewebview2.exe', pid: 7 }] }).join(),
    /msedgewebview2\.exe \(process 7\)/
  );
  assert.match(sampleProblems({ ...closed, scenario: 'full' }).join(), /hidden/);
  assert.match(sampleProblems({ ...closed, visible: [false, false] }).join(), /msedgewebview2\.exe/);
});

test('a process that left the tree but still runs is found, and a reused process id is not', () => {
  const before = [
    { pid: 1, started: 10 },
    { pid: 2, started: 11 },
    { pid: 3, started: 12 },
    { pid: 4, started: 13 },
  ];
  const now = [
    { pid: 1, started: 10 },
    { pid: 2, started: 11 },
    { pid: 3, started: 99 },
  ];
  assert.deepEqual(escapedFrom(before, now, [{ pid: 1 }]), [{ pid: 2, started: 11 }]);
});

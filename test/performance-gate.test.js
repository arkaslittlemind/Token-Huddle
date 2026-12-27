const test = require('node:test');
const assert = require('node:assert/strict');
const os = require('node:os');
const path = require('node:path');
const { gateReport, gateMarkdown } = require('../scripts/performance-gate');

const SMALL_INSTALLER = 4_000_000;

/** Five runs of both builds for every workload and scenario: Electron 100 MB, Tauri as given. */
function runs(tauriMB = () => 40) {
  const list = [];
  for (const workload of ['small', 'large'])
    for (const scenario of ['full', 'compact', 'hidden'])
      for (let run = 1; run <= 5; run++) {
        // Spread around the median, so a mean or a single run would give another number.
        const spread = [-3, -1, 0, 2, 40][run - 1];
        const sample = (totalMB, name) => ({
          afterLaunchMs: 60000,
          totalMB,
          processes: [
            { pid: 1, name, privateMB: totalMB * 0.2 },
            { pid: 2, name: 'msedgewebview2.exe', type: 'gpu-process', privateMB: totalMB * 0.5 },
            { pid: 3, name: 'msedgewebview2.exe', type: 'renderer', privateMB: totalMB * 0.3 },
          ],
        });
        list.push({ build: 'electron', workload, scenario, run, external: sample(100 + spread, 'Token Huddle.exe') });
        const tauri = tauriMB(workload, scenario) + spread;
        list.push({ build: 'tauri', workload, scenario, run, external: sample(tauri, 'token-huddle.exe') });
      }
  return list;
}

test('the gate passes when every scenario uses at most half the memory', () => {
  const report = gateReport({ runs: runs(), installerBytes: SMALL_INSTALLER });
  assert.equal(report.pass, true);
  assert.equal(report.scenarios.length, 6);
  const { workload, scenario, electronMB, tauriMB, ratio, pass } = report.scenarios[0];
  assert.deepEqual(
    { workload, scenario, electronMB, tauriMB, ratio, pass },
    { workload: 'small', scenario: 'full', electronMB: 100, tauriMB: 40, ratio: 0.4, pass: true }
  );
  assert.match(gateMarkdown(report), /Result: PASS/);
});

test('exactly 50 % passes, and just over does not', () => {
  assert.equal(gateReport({ runs: runs(() => 50), installerBytes: SMALL_INSTALLER }).pass, true);
  assert.equal(gateReport({ runs: runs(() => 50.004), installerBytes: SMALL_INSTALLER }).pass, false);
});

test('one scenario over half fails the gate and names the largest process of its tree', () => {
  const over = (workload, scenario) => (workload === 'large' && scenario === 'hidden' ? 80 : 40);
  const report = gateReport({ runs: runs(over), installerBytes: SMALL_INSTALLER });
  assert.equal(report.pass, false);
  assert.deepEqual(
    report.scenarios.filter((row) => !row.pass).map((row) => `${row.workload}/${row.scenario}`),
    ['large/hidden']
  );
  assert.deepEqual(report.scenarios.at(-1).largestProcess, {
    name: 'msedgewebview2.exe',
    type: 'gpu-process',
    privateMB: 40,
  });
  const text = gateMarkdown(report);
  assert.match(text, /Result: FAIL/);
  assert.match(text, /large\/hidden: 80\.0 % of the baseline.*msedgewebview2\.exe \(gpu-process\), 40\.0 MB/);
});

test('a missing run makes the gate incomplete, so it does not pass', () => {
  const missing = runs().filter((r) => !(r.build === 'tauri' && r.workload === 'small' && r.run === 3));
  const report = gateReport({ runs: missing, installerBytes: SMALL_INSTALLER });
  assert.equal(report.pass, false);
  assert.equal(report.scenarios[0].tauriRuns, 4);
  assert.equal(report.scenarios[0].pass, false);
  assert.match(gateMarkdown(report), /small\/full: incomplete, 5 Electron and 4 Tauri runs of 5/);
});

test('a scenario that was not measured at all is listed and fails', () => {
  const report = gateReport({
    runs: runs().filter((r) => r.scenario !== 'hidden'),
    installerBytes: SMALL_INSTALLER,
  });
  assert.equal(report.pass, false);
  assert.equal(report.scenarios.length, 6);
  assert.equal(report.scenarios[2].ratio, null);
});

test('the same run twice does not count as two', () => {
  const list = runs().filter((r) => r.run !== 5);
  const again = list.filter((r) => r.run === 4);
  assert.equal(gateReport({ runs: [...list, ...again], installerBytes: SMALL_INSTALLER }).pass, false);
});

test('the installer may be exactly 15 MB, not more, and must be there', () => {
  assert.equal(gateReport({ runs: runs(), installerBytes: 15_000_000 }).pass, true);
  const over = gateReport({ runs: runs(), installerBytes: 15_000_001 });
  assert.equal(over.pass, false);
  assert.match(gateMarkdown(over), /Installer: 15\.0 MB \(15000001 bytes\).*FAIL/);
  assert.equal(gateReport({ runs: runs(), installerBytes: null }).pass, false);
});

test('repeated runs are in the report with their reason', () => {
  const report = gateReport({
    runs: runs(),
    installerBytes: SMALL_INSTALLER,
    repeats: [{ build: 'tauri', workload: 'small', scenario: 'full', run: 2, reason: 'The widget was hidden' }],
  });
  assert.equal(report.pass, true);
  assert.match(gateMarkdown(report), /tauri small\/full run 2: The widget was hidden/);
});

test('the report says what was measured, and that the cards were right', () => {
  const build = {
    startedAt: '2026-12-28T01:00:00.000Z',
    finishedAt: '2026-12-28T02:15:00.000Z',
    executable: 'Token-Huddle-0.2.0-portable.exe',
    sha256: 'ab12',
    commit: 'c0ffee',
    baseline: { version: '0.1.4', commit: 'c476fa4' },
    environment: { cpu: 'Some CPU   ', ramMB: 16119, release: '10.0', scaling: [1.25] },
    cards: {
      small: { cards: 6, readyMs: 758, webview2: 'Edg/159.0' },
      large: { cards: 6, readyMs: 2199, webview2: 'Edg/159.0' },
    },
  };
  const text = gateMarkdown(gateReport({ runs: runs(), installerBytes: SMALL_INSTALLER, build }));
  assert.match(text, /Token-Huddle-0\.2\.0-portable\.exe.*SHA-256 ab12.*Edg\/159\.0.*c0ffee/);
  assert.match(text, /Electron 0\.1\.4.*c476fa4/);
  assert.match(text, /Some CPU, 16\.1 GB/);
  assert.match(text, /small: all 6 cards were right after 758 ms/);
  assert.match(text, /large: all 6 cards were right after 2199 ms/);
  assert.match(text, /2026-12-28T01:00:00\.000Z to 2026-12-28T02:15:00\.000Z/);
});

test('a reason for a repeat holds no personal path', () => {
  const { withoutPaths } = require('../scripts/performance-gate');
  const folder = path.join(os.tmpdir(), 'huddle-profile-run-x', 'webview');
  assert.equal(withoutPaths(`EBUSY: ${folder}`), `EBUSY: <temp>${path.sep}huddle-profile-run-x${path.sep}webview`);
  assert.equal(withoutPaths(`no ${path.join(os.homedir(), 'x')}`), `no <home>${path.sep}x`);
});

// The release gate of 0.2.0 (GitHub issue 15): what it needs, and the report on what was measured.
const os = require('node:os');
const { summarize } = require('./performance-data');
const { MAX_INSTALLER_BYTES } = require('./tauri-dist');

const RUNS = 5;
const WORKLOADS = ['small', 'large'];
// With the settings window closed; a run with it open does not count for the gate.
const SCENARIOS = ['full', 'compact', 'hidden'];
const MAX_RATIO = 0.5;

/** The five samples of one build in one scenario, by run number. */
function samplesOf(runs, build, workload, scenario) {
  const samples = new Map();
  for (const item of runs)
    if (item.build === build && item.workload === workload && item.scenario === scenario)
      samples.set(item.run, item.external);
  return [...samples.values()];
}

const median = (samples) => (samples.length ? summarize(samples.map((sample) => sample.totalMB)).median : null);

/** The largest process in the run whose total is the median. */
function largestProcess(samples, middle) {
  if (!samples.length) return null;
  const distance = (sample) => Math.abs(sample.totalMB - middle);
  const sample = samples.reduce((best, next) => (distance(next) < distance(best) ? next : best));
  const { name, type, privateMB } = sample.processes.reduce((a, b) => (b.privateMB > a.privateMB ? b : a));
  return { name, ...(type && { type }), privateMB };
}

function gateReport({ runs, installerBytes, repeats = [], build = {} }) {
  const scenarios = WORKLOADS.flatMap((workload) =>
    SCENARIOS.map((scenario) => {
      const electron = samplesOf(runs, 'electron', workload, scenario);
      const tauri = samplesOf(runs, 'tauri', workload, scenario);
      const [electronMB, tauriMB] = [median(electron), median(tauri)];
      const ratio = electronMB && tauriMB !== null ? tauriMB / electronMB : null;
      const complete = electron.length >= RUNS && tauri.length >= RUNS;
      return {
        workload,
        scenario,
        electronRuns: electron.length,
        tauriRuns: tauri.length,
        electronMB,
        tauriMB,
        ratio,
        complete,
        pass: complete && ratio !== null && ratio <= MAX_RATIO,
        largestProcess: largestProcess(tauri, tauriMB),
      };
    })
  );
  const installer = {
    bytes: installerBytes,
    limit: MAX_INSTALLER_BYTES,
    pass: Number.isFinite(installerBytes) && installerBytes <= MAX_INSTALLER_BYTES,
  };
  return { build, scenarios, installer, repeats, pass: installer.pass && scenarios.every((row) => row.pass) };
}

const verdict = (pass) => (pass ? 'PASS' : 'FAIL');
const megabytes = (value) => (value === null ? '-' : value.toFixed(1));
const percent = (ratio) => (ratio === null ? '-' : `${(ratio * 100).toFixed(1)} %`);
const describeProcess = (item) =>
  item ? `${item.name}${item.type ? ` (${item.type})` : ''}, ${megabytes(item.privateMB)} MB` : '-';

function failure(row) {
  const name = `${row.workload}/${row.scenario}`;
  if (!row.complete)
    return `- ${name}: incomplete, ${row.electronRuns} Electron and ${row.tauriRuns} Tauri runs of ${RUNS}.`;
  return `- ${name}: ${percent(row.ratio)} of the baseline. Largest process: ${describeProcess(row.largestProcess)}.`;
}

/** The report is published, so a message in it must not say whose machine this is. */
const withoutPaths = (message) => message.replaceAll(os.tmpdir(), '<temp>').replaceAll(os.homedir(), '<home>');

function measured({ startedAt, finishedAt, executable, sha256, commit, baseline, environment, cards }) {
  if (!executable) return [];
  const proofs = Object.entries(cards);
  return [
    '',
    'Measured:',
    '',
    `- Tauri: ${executable}, SHA-256 ${sha256}, WebView2 ${proofs[0]?.[1].webview2}. Checked out: commit ${commit}.`,
    ...(baseline ? [`- Baseline: Electron ${baseline.version} profiling build, commit ${baseline.commit}.`] : []),
    ...(environment
      ? [
          `- Machine: ${environment.cpu.trim()}, ${(environment.ramMB / 1000).toFixed(1)} GB, Windows ${environment.release}, scaling ${environment.scaling}.`,
        ]
      : []),
    `- Time: ${startedAt} to ${finishedAt}.`,
    ...proofs.map(
      ([workload, proof]) => `- ${workload}: all ${proof.cards} cards were right after ${proof.readyMs} ms.`
    ),
  ];
}

function gateMarkdown(report) {
  const { installer } = report;
  const size = Number.isFinite(installer.bytes)
    ? `${(installer.bytes / 1e6).toFixed(1)} MB (${installer.bytes} bytes)`
    : 'not found';
  const failures = report.scenarios.filter((row) => !row.pass);
  return [
    `Result: ${verdict(report.pass)}`,
    '',
    `Medians of ${RUNS} runs. Pass is at most ${MAX_RATIO * 100} % of the Electron baseline in every row.`,
    '',
    '| Workload | Scenario | Electron MB | Tauri MB | Ratio | Result | Largest process of the Tauri tree |',
    '| -------- | -------- | ----------- | -------- | ----- | ------ | --------------------------------- |',
    ...report.scenarios.map(
      (row) =>
        `| ${row.workload} | ${row.scenario} | ${megabytes(row.electronMB)} | ${megabytes(row.tauriMB)} | ${percent(row.ratio)} | ${verdict(row.pass)} | ${describeProcess(row.largestProcess)} |`
    ),
    '',
    `Installer: ${size}, limit ${(installer.limit / 1e6).toFixed(1)} MB: ${verdict(installer.pass)}`,
    ...(failures.length ? ['', 'Failed:', '', ...failures.map(failure)] : []),
    ...(report.repeats.length
      ? [
          '',
          'Disturbed runs, measured again:',
          '',
          ...report.repeats.map((r) => `- ${r.build} ${r.workload}/${r.scenario} run ${r.run}: ${r.reason}`),
        ]
      : []),
    ...measured(report.build),
    '',
  ].join('\n');
}

module.exports = { gateReport, gateMarkdown, withoutPaths, RUNS, WORKLOADS, SCENARIOS };

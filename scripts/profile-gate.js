// The memory gate of 0.2.0 (GitHub issues 15 and 29): the packaged Tauri build beside the Electron
// 0.1.4 baseline, measured from outside in the same session. Exits with 1 unless the gate passes.
//   npm run dist
//   npm run gate -- "--baseline-executable=<Electron profiling build>.exe" --baseline-commit=<sha>
// The baseline was made at commit c476fa4 (0.1.4) with `npm ci` and `node scripts/profile-package.js`,
// which are no longer on main.
// Leave the desktop alone meanwhile. A full gate takes over an hour. To try it out, use for example
// --runs=1 --workloads=small --scenarios=full; that is reported as incomplete.
const fs = require('node:fs');
const crypto = require('node:crypto');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { version } = require('../package.json');
const { fixtures } = require('./performance-data');
const { gateReport, gateMarkdown, withoutPaths, RUNS, WORKLOADS, SCENARIOS } = require('./performance-gate');
const { electronRun, discard } = require('./profile-run');
const { checkCards, tauriRun } = require('./profile-tauri');
const { outputNames } = require('./tauri-dist');

const packages = path.join(__dirname, '..', 'dist', 'tauri');
const flag = (name, fallback) =>
  process.argv.find((arg) => arg.startsWith(`--${name}=`))?.slice(name.length + 3) ?? fallback;
const list = (name, all) => {
  const chosen = flag(name, all.join()).split(',');
  if (chosen.some((item) => !all.includes(item))) throw new Error(`--${name} takes ${all.join()}`);
  return chosen;
};

const TRIES = 3;

function options() {
  const chosen = {
    baseline: flag('baseline-executable', ''),
    baselineCommit: flag('baseline-commit', 'unknown'),
    // The portable build is a shipped file that runs without an install.
    executable: path.resolve(flag('executable', path.join(packages, outputNames(version).portable))),
    installer: path.resolve(flag('installer', path.join(packages, outputNames(version).installer))),
    out: path.resolve(flag('out', 'coverage/memory-gate')),
    runs: Number(flag('runs', String(RUNS))),
    workloads: list('workloads', WORKLOADS),
    scenarios: list('scenarios', SCENARIOS),
  };
  if (!Number.isInteger(chosen.runs) || chosen.runs < 1 || chosen.runs > RUNS)
    throw new Error(`Runs must be 1..${RUNS}`);
  if (!chosen.baseline) throw new Error('The gate needs --baseline-executable, an Electron profiling build');
  for (const file of [chosen.baseline, chosen.executable, chosen.installer])
    if (!fs.existsSync(file)) throw new Error(`${file} does not exist; build it first`);
  if (fs.existsSync(chosen.out) && fs.readdirSync(chosen.out).length)
    throw new Error(`${chosen.out} already has results; choose a fresh --out`);
  return chosen;
}

const git = (...args) => execFileSync('git', args, { encoding: 'utf8', windowsHide: true }).trim();

/** Measures one run. A disturbed one is repeated, and the reason goes into the report. */
async function measure(run, repeats, attempt) {
  for (let count = 1; ; count++) {
    try {
      return await attempt();
    } catch (error) {
      console.error(`${run.build} ${run.workload}/${run.scenario} run ${run.run}: ${error.message}`);
      repeats.push({ ...run, reason: withoutPaths(error.message) });
      if (count === TRIES) return null;
    }
  }
}

async function main() {
  const chosen = options();
  const { out } = chosen;
  for (const build of ['electron', 'tauri']) fs.mkdirSync(path.join(out, build), { recursive: true });
  const runs = [];
  const repeats = [];
  const build = {
    startedAt: new Date().toISOString(),
    executable: path.basename(chosen.executable),
    sha256: crypto.createHash('sha256').update(fs.readFileSync(chosen.executable)).digest('hex'),
    commit: git('rev-parse', 'HEAD'),
    cards: {},
  };

  const measureElectron = async (run, fixtureFile) => {
    const result = await electronRun({
      ...run,
      executable: chosen.baseline,
      commit: chosen.baselineCommit,
      duration: 65,
      fixtureFile,
      output: path.join(out, 'electron', `${run.workload}-${run.scenario}-${run.run}.json`),
    });
    build.baseline = { version: result.version, commit: result.commit };
    build.environment = result.environment;
    return result.external;
  };
  const measureTauri = async (run, dataset) => {
    const external = await tauriRun({ ...run, executable: chosen.executable, dataset });
    const file = path.join(out, 'tauri', `${run.workload}-${run.scenario}-${run.run}.json`);
    fs.writeFileSync(file, JSON.stringify({ ...run, external }, null, 2) + '\n');
    return external;
  };

  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'huddle-profile-fixtures-'));
  try {
    const now = Math.floor(Date.now() / 1000) * 1000;
    const datasets = new Map(chosen.workloads.map((name) => [name, fixtures(path.join(root, name), name, now)]));
    // First, so that a wrong fixture does not show up only after half of the runs.
    for (const [workload, dataset] of datasets) {
      build.cards[workload] = await checkCards({ executable: chosen.executable, dataset });
      console.log(`${workload}: all cards are right after ${build.cards[workload].readyMs} ms`);
    }
    for (const [workload, dataset] of datasets) {
      const fixtureFile = path.join(root, `${workload}.json`);
      fs.writeFileSync(fixtureFile, JSON.stringify(dataset));
      for (const scenario of chosen.scenarios) {
        for (let number = 1; number <= chosen.runs; number++) {
          const builds = number % 2 ? ['electron', 'tauri'] : ['tauri', 'electron'];
          for (const name of builds) {
            const run = { build: name, workload, scenario, run: number };
            const external = await measure(run, repeats, () =>
              name === 'electron' ? measureElectron(run, fixtureFile) : measureTauri(run, dataset)
            );
            if (!external) continue;
            runs.push({ ...run, external });
            console.log(`${name} ${workload}/${scenario} run ${number}: ${external.totalMB.toFixed(1)} MB`);
          }
        }
      }
    }
  } finally {
    discard(root);
  }

  build.finishedAt = new Date().toISOString();
  const report = gateReport({ runs, repeats, build, installerBytes: fs.statSync(chosen.installer).size });
  fs.writeFileSync(path.join(out, 'report.json'), JSON.stringify({ ...report, runs }, null, 2) + '\n');
  fs.writeFileSync(path.join(out, 'report.md'), gateMarkdown(report));
  console.log(`\n${gateMarkdown(report)}`);
  if (!report.pass) process.exitCode = 1;
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});

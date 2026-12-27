const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const os = require('node:os');
const { fixtures } = require('./performance-data');
const { electronRun, removeTemporary } = require('./profile-run');

const flag = (name, fallback) =>
  process.argv.find((arg) => arg.startsWith(`--${name}=`))?.slice(name.length + 3) ?? fallback;
const runs = Number(flag('runs', '5'));
if (!Number.isInteger(runs) || runs < 1 || runs > 20) throw new Error('Runs must be 1..20');
const executable = flag('executable', '');
const baseline = flag('baseline-executable', '');
const baselineCommit = flag('baseline-commit', '');
if (baseline && !executable) throw new Error('A baseline comparison also needs --executable');
const out = path.resolve(flag('out', 'coverage/performance'));
fs.mkdirSync(out, { recursive: true });
const revision = spawnSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8', windowsHide: true });
const commit = revision.stdout?.trim() || 'unknown';

// One repetition of one build.
async function profileTarget({ workload, scenario, run, target, fixtureFile }) {
  const destination = target.label ? path.join(out, target.label) : out;
  fs.mkdirSync(destination, { recursive: true });
  console.log(`${workload}/${scenario} ${target.label} repetition ${run}/${runs}`);
  const { external } = await electronRun({
    executable: target.executable,
    commit: target.label === 'before' && baselineCommit ? baselineCommit : commit,
    workload,
    scenario,
    duration: flag('duration', '65'),
    fixtureFile,
    output: path.join(destination, `${workload}-${scenario}-${run}.json`),
  });
  console.log(`Outside memory ${external.totalMB.toFixed(1)} MB in ${external.processes.length} processes`);
}

async function main() {
  for (const workload of flag('workloads', 'small,large').split(',')) {
    const fixtureRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'huddle-profile-fixtures-'));
    const now = Math.floor(Date.now() / 1000) * 1000;
    const fixtureFile = path.join(fixtureRoot, 'manifest.json');
    fs.writeFileSync(fixtureFile, JSON.stringify(fixtures(fixtureRoot, workload, now)));
    try {
      for (const scenario of flag('scenarios', 'full,compact,settings,hidden').split(',')) {
        for (let run = 1; run <= runs; run++) {
          const targets = baseline
            ? [
                { label: 'before', executable: baseline },
                { label: 'after', executable },
              ]
            : [{ label: '', executable }];
          if (baseline && run % 2 === 0) targets.reverse();
          for (const target of targets) await profileTarget({ workload, scenario, run, target, fixtureFile });
        }
      }
    } finally {
      removeTemporary(fixtureRoot);
    }
  }
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});

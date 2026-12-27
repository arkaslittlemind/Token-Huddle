// What the profiling scripts share: temporary folders and one run of an Electron profiling build.
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawn } = require('node:child_process');
const { readProcesses, treeMemory } = require('./process-memory');

// The release-gate sample: the whole process tree, read from outside by process ID, 60 s after launch.
const SAMPLE_AFTER_MS = 60000;

function removeTemporary(directory) {
  const resolved = path.resolve(directory);
  if (path.dirname(resolved) !== path.resolve(os.tmpdir()) || !path.basename(resolved).startsWith('huddle-profile-'))
    throw new Error('Refusing to remove a directory outside profiling temporary folders');
  // WebView2 can hold its files for some seconds after it has ended.
  fs.rmSync(resolved, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
}

/** After a run: a folder that is still in use must not cost its measurement. */
function discard(directory) {
  try {
    removeTemporary(directory);
  } catch (error) {
    console.error(`Could not remove a temporary folder: ${error.message}`);
  }
}

// Runs one build and resolves with its outside memory sample; `options.timeout` kills a hung build.
function sampledRun(executable, args, options) {
  return new Promise((resolve, reject) => {
    const child = spawn(executable, args, options);
    const launched = Date.now();
    let sampling;
    let errors = '';
    child.stderr.on('data', (chunk) => {
      process.stderr.write(chunk);
      errors += chunk;
    });
    const timer = setTimeout(() => {
      sampling = readProcesses()
        .then((processes) => ({ afterLaunchMs: Date.now() - launched, ...treeMemory(processes, child.pid) }))
        .catch((error) => ({ error }));
    }, SAMPLE_AFTER_MS);
    child.once('error', reject);
    child.once('close', async (status) => {
      clearTimeout(timer);
      const sample = await sampling;
      const reason = errors.match(/Error: (.+)/)?.[1];
      if (status !== 0) reject(new Error(`Profiling failed: ${status}${reason ? `, ${reason}` : ''}`));
      else if (!sample) reject(new Error('The build exited before the outside memory sample'));
      else if (sample.error) reject(new Error(`Outside memory sample failed: ${sample.error.message}`));
      else resolve(sample);
    });
  });
}

/**
 * One run of an Electron profiling build (scripts/profile-package.js), or of the unpackaged entry
 * point without `executable`. Writes the build's own measurements and the outside sample to `output`.
 */
async function electronRun({ executable, commit, workload, scenario, duration, fixtureFile, output }) {
  const args = [`--workload=${workload}`, `--scenario=${scenario}`, `--duration=${duration}`, `--out=${output}`];
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'huddle-profile-run-'));
  const env = {
    ...process.env,
    HUDDLE_PROFILE_COMMIT: commit,
    HUDDLE_PROFILE_ROOT: root,
    HUDDLE_PROFILE_FIXTURE: fixtureFile,
    HUDDLE_PROFILE_LAUNCH: String(Date.now()),
  };
  delete env.ELECTRON_RUN_AS_NODE;
  try {
    const external = await sampledRun(
      executable || process.execPath,
      executable ? args : [path.join(__dirname, 'launch.js'), path.join(__dirname, 'profile-electron.js'), ...args],
      { env, stdio: ['ignore', 'inherit', 'pipe'], windowsHide: true, timeout: 240000 }
    );
    const result = { ...JSON.parse(fs.readFileSync(output, 'utf8')), external };
    fs.writeFileSync(output, JSON.stringify(result, null, 2) + '\n');
    return result;
  } finally {
    discard(root);
  }
}

module.exports = { electronRun, removeTemporary, discard, SAMPLE_AFTER_MS };

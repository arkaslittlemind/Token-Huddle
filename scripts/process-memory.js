// Measures a build's memory from outside, by process ID, the same way for any executable.
const { execFile } = require('node:child_process');

const MB = 1024 * 1024;

/** The process and all its descendants. */
function treeMembers(processes, rootPid) {
  const members = processes.filter((item) => item.pid === rootPid);
  if (!members.length) throw new Error(`Process ${rootPid} is not running`);
  for (let index = 0; index < members.length; index++) {
    const parent = members[index];
    // Windows reuses process IDs, so a real child never started before its parent.
    members.push(...processes.filter((item) => item.parentPid === parent.pid && item.started >= parent.started));
  }
  return members;
}

function treeMemory(processes, rootPid) {
  const rows = treeMembers(processes, rootPid).map(({ pid, name, privateBytes, type }) => ({
    pid,
    name,
    privateMB: privateBytes / MB,
    ...(type && { type }),
  }));
  return { totalMB: rows.reduce((sum, row) => sum + row.privateMB, 0), processes: rows };
}

// `type` is Chromium's own name for a child process (gpu-process, renderer, ...). Only that is taken
// from the command line, which also holds personal paths.
// Processes are listed first and their memory read second, so a process that exits in between drops out.
const QUERY = `
$list = @(Get-CimInstance Win32_Process)
$memory = @{}
Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | ForEach-Object { $memory[[int]$_.IDProcess] = [uint64]$_.WorkingSetPrivate }
$list | Where-Object { $memory.ContainsKey([int]$_.ProcessId) -and $_.CreationDate } | ForEach-Object {
  [pscustomobject]@{
    pid = [int]$_.ProcessId
    parentPid = [int]$_.ParentProcessId
    name = $_.Name
    started = ([DateTimeOffset]$_.CreationDate).ToUnixTimeMilliseconds()
    privateBytes = $memory[[int]$_.ProcessId]
    type = if ($_.CommandLine -match ' --type=([\\w-]+)') { $Matches[1] } else { $null }
  }
} | ConvertTo-Json -Compress`;

// Reads every process with its parent, start time, type and "Working Set - Private" (Task Manager "Memory").
function readProcesses() {
  return new Promise((resolve, reject) => {
    execFile(
      'powershell.exe',
      ['-NoProfile', '-NonInteractive', '-Command', QUERY],
      { windowsHide: true, timeout: 30000, maxBuffer: 16 * MB },
      (error, stdout) => (error ? reject(error) : resolve(JSON.parse(stdout)))
    );
  });
}

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function kill(pid) {
  try {
    process.kill(pid);
  } catch {
    /* already gone */
  }
}

/** Ends the process `rootPid` and its descendants, by process ID, and returns once they are gone. */
async function stopTree(rootPid) {
  const tree = treeMembers(await readProcesses(), rootPid);
  kill(rootPid);
  for (let look = 0; look < 10; look++) {
    // WebView2's processes end by themselves once the app is gone.
    await wait(500);
    const processes = await readProcesses();
    const left = tree.filter((item) => processes.some((p) => p.pid === item.pid && p.started === item.started));
    if (!left.length) return;
    left.forEach((item) => kill(item.pid));
  }
  throw new Error(`Processes of ${rootPid} are still running`);
}

module.exports = { treeMembers, treeMemory, readProcesses, stopTree, MB };

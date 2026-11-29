// Measures a build's memory from outside, by process ID, the same way for any executable.
const { execFile } = require('node:child_process');

const MB = 1024 * 1024;

function treeMemory(processes, rootPid) {
  const members = processes.filter((item) => item.pid === rootPid);
  if (!members.length) throw new Error(`Process ${rootPid} is not running`);
  for (let index = 0; index < members.length; index++) {
    const parent = members[index];
    // Windows reuses process IDs, so a real child never started before its parent.
    members.push(...processes.filter((item) => item.parentPid === parent.pid && item.started >= parent.started));
  }
  const rows = members.map(({ pid, name, privateBytes }) => ({ pid, name, privateMB: privateBytes / MB }));
  return { totalMB: rows.reduce((sum, row) => sum + row.privateMB, 0), processes: rows };
}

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
  }
} | ConvertTo-Json -Compress`;

// Reads every process with its parent, start time and "Working Set - Private" (Task Manager "Memory").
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

module.exports = { treeMemory, readProcesses, MB };

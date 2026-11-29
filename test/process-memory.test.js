const test = require('node:test');
const assert = require('node:assert/strict');
const { treeMemory, readProcesses } = require('../scripts/process-memory');

const MB = 1024 * 1024;

test('tree memory sums the root and every descendant, and ignores other processes', () => {
  const processes = [
    { pid: 10, parentPid: 1, name: 'Token Huddle.exe', started: 100, privateBytes: 40 * MB },
    { pid: 11, parentPid: 10, name: 'Token Huddle.exe', started: 110, privateBytes: 30 * MB },
    { pid: 12, parentPid: 11, name: 'Token Huddle.exe', started: 120, privateBytes: 20 * MB },
    { pid: 20, parentPid: 1, name: 'explorer.exe', started: 50, privateBytes: 500 * MB },
    { pid: 21, parentPid: 20, name: 'other.exe', started: 60, privateBytes: 7 * MB },
  ];
  assert.deepEqual(treeMemory(processes, 10), {
    totalMB: 90,
    processes: [
      { pid: 10, name: 'Token Huddle.exe', privateMB: 40 },
      { pid: 11, name: 'Token Huddle.exe', privateMB: 30 },
      { pid: 12, name: 'Token Huddle.exe', privateMB: 20 },
    ],
  });
});

test('a process older than the root is not a child, even when its parent ID was reused by the root', () => {
  const processes = [
    { pid: 30, parentPid: 4, name: 'stale-child.exe', started: 100, privateBytes: 9 * MB },
    { pid: 4, parentPid: 1, name: 'Token Huddle.exe', started: 200, privateBytes: 12 * MB },
    { pid: 31, parentPid: 4, name: 'Token Huddle.exe', started: 210, privateBytes: 3 * MB },
  ];
  assert.deepEqual(
    treeMemory(processes, 4).processes.map((item) => item.pid),
    [4, 31]
  );
  assert.equal(treeMemory(processes, 4).totalMB, 15);
});

test('a missing root process is an error, not an empty tree', () => {
  const processes = [{ pid: 5, parentPid: 1, name: 'other.exe', started: 1, privateBytes: MB }];
  assert.throws(() => treeMemory(processes, 99), /Process 99 is not running/);
});

test(
  'Windows reports this process with its parent, start time and private memory',
  {
    skip: process.platform !== 'win32' && 'Windows only',
  },
  async () => {
    const processes = await readProcesses();
    const self = processes.find((item) => item.pid === process.pid);
    assert(self, 'The test process must be listed');
    assert.equal(self.parentPid, process.ppid);
    assert.match(self.name, /node/i);
    assert(self.privateBytes > 0);
    assert(self.started > Date.now() - process.uptime() * 1000 - 60000 && self.started <= Date.now());
    assert(treeMemory(processes, process.ppid).processes.some((item) => item.pid === process.pid));
  }
);

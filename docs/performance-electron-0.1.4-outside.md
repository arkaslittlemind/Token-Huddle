# Electron 0.1.4 memory baseline, measured from outside

This is the reference for the 0.2.0 memory gate (issues #15, #16 and #29). The data is in
`performance-electron-0.1.4-outside.json`.

## Method

- Metric: the sum of the Windows "Working Set - Private" counter (the Task Manager "Memory"
  column) over the build's whole process tree. It is read from outside the app by process ID,
  60 s after launch (`scripts/process-memory.js`, `scripts/profile.js`).
- Build: the packaged profiling build of 0.1.4 (`scripts/profile-package.js`), made from commit
  `c476fa4`. Its app code (`src/`) is the same as the v0.1.4 release.
- Runs: 2 workloads (small, large) x 4 scenarios x 5 runs, same machine, synthetic fixtures. The
  values are medians of the 5 runs.
- The gate uses only the scenarios with the settings window closed (`settingsClosed: true`):
  full, compact and hidden.

## Result (median MB)

| Workload | full | compact | hidden | settings open |
| -------- | ----- | ------- | ------ | ------------- |
| small | 83.3 | 81.6 | 78.1 | 100.6 |
| large | 160.2 | 156.5 | 157.3 | 180.1 |

The largest single process is about 30 MB (small) and about 105 MB (large) out of 4 processes
(5 with the settings window open).

## Profiler load

The profiling build also runs in-app instruments during the sample (a debugger on each window,
an app metrics poll each second and an event-loop monitor). A Tauri build does not run them. A
paired check (3 runs each, alternating) found that turning them off does not lower the sample:

| Workload | Instruments on | Instruments off |
| ---------- | -------------- | --------------- |
| small/full | 80.5 | 83.4 |
| large/full | 154.5 | 180.0 |

The difference is inside the run-to-run spread, so the baseline is not inflated by the profiler.

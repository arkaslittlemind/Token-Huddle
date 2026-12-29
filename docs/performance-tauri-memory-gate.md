# Tauri memory gate, against Electron 0.1.4

Result: **pass**. In every scenario the Tauri build needs less than half the memory of Electron
0.1.4, and the installer is under 15 MB. This is the release gate for 0.2.0 (issues #15, #29 and
#51), measured on 2026-12-29 on the published files of 0.2.0-rc.1. The data of every run is in `performance-tauri-memory-gate.json`.

## Method

- Metric: the same as in `performance-electron-0.1.4-outside.md`, the sum of "Working Set -
  Private" over the build's whole process tree, WebView2 included, read from outside 60 s after
  launch.
- Command: `npm run gate`, which runs both packaged builds in turn on the same synthetic
  data: 2 workloads (small, large) x 3 scenarios x 5 runs for each build. The values are medians.
  No run was disturbed or repeated.
- Tauri: the portable `.exe` of the release `v0.2.0-rc.1` (commit `520ab6a`), with WebView2 159.0.4402.78.
- Electron: the profiling build of 0.1.4, commit `c476fa4`, measured beside it.
- Before the runs, the gate checked that all 6 cards of both workloads show the right totals.

## Result (median MB)

| Workload | Scenario | Electron | Tauri | Ratio  | Tauri, lowest to highest run |
| -------- | -------- | -------- | ----- | ------ | ---------------------------- |
| small | full | 84.5 | 38.3 | 45.3 % | 37.8 to 39.4 |
| small | compact | 81.1 | 37.3 | 46.0 % | 37.1 to 37.8 |
| small | hidden | 82.2 | 4.3 | 5.2 % | 4.0 to 4.4 |
| large | full | 165.4 | 59.3 | 35.9 % | 44.7 to 60.2 |
| large | compact | 167.5 | 54.4 | 32.5 % | 54.0 to 58.9 |
| large | hidden | 168.9 | 25.9 | 15.3 % | 25.6 to 26.8 |

Installer: 5.9 MB.

An earlier gate on 2026-12-28, on commit `d584b81`, passed with nearly the same numbers (32.5 to 46.0 % here,
36.4 to 46.0 % there with a visible widget). Its report is in the git history of this file.

## Where the memory goes

| Workload | Scenario | Token Huddle itself | WebView2 |
| -------- | -------- | ------------------- | -------- |
| small | full | 4.3 | 34.1 |
| small | compact | 4.2 | 33.1 |
| small | hidden | 4.3 | none |
| large | full | 25.7 | 34.2 |
| large | compact | 22.2 | 32.6 |
| large | hidden | 25.9 | none |

A hidden widget has no window, so WebView2 is not running then.

## How to read it

- The small workload with a visible widget is the tightest. WebView2 needs 33 to 34 MB there, about
  the same with any amount of data, so it leaves 3 to 4 MB of room. An update of WebView2 can change
  it, and so can new features in the widget.
- Part of the gain is WebView2's low memory level: Windows keeps less of the idle widget in physical
  memory. That lowers this metric, but not the amount of memory the widget has reserved.
- The Electron runs with large data vary a lot (130.5 to 191.6 MB). Even against the lowest of them,
  every Tauri run with large data stays under half.

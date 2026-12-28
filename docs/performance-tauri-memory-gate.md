# Tauri memory gate, against Electron 0.1.4

Result: **pass**. In every scenario the Tauri build needs less than half the memory of Electron
0.1.4, and the installer is under 15 MB. This is the release gate for 0.2.0 (issues #15, #29 and
#51), measured on 2026-12-28. The data of every run is in `performance-tauri-memory-gate.json`.

## Method

- Metric: the same as in `performance-electron-0.1.4-outside.md`, the sum of "Working Set -
  Private" over the build's whole process tree, WebView2 included, read from outside 60 s after
  launch.
- Command: `npm run tauri:gate`, which runs both packaged builds in turn on the same synthetic
  data: 2 workloads (small, large) x 3 scenarios x 5 runs for each build. The values are medians.
  No run was disturbed or repeated.
- Tauri: the portable build of commit `d584b81`, with WebView2 159.0.4402.78.
- Electron: the profiling build of 0.1.4, commit `c476fa4`, measured again beside it.
- Before the runs, the gate checked that all 6 cards of both workloads show the right totals.

## Result (median MB)

| Workload | Scenario | Electron | Tauri | Ratio  | Tauri, lowest to highest run |
| -------- | -------- | -------- | ----- | ------ | ---------------------------- |
| small    | full     | 84.7     | 38.6  | 45.6 % | 37.9 to 41.5                 |
| small    | compact  | 78.8     | 36.2  | 46.0 % | 35.7 to 37.4                 |
| small    | hidden   | 79.7     | 3.9   | 4.9 %  | 3.9 to 4.0                   |
| large    | full     | 162.1    | 59.0  | 36.4 % | 54.6 to 63.2                 |
| large    | compact  | 157.3    | 57.9  | 36.8 % | 57.6 to 58.7                 |
| large    | hidden   | 158.4    | 26.1  | 16.5 % | 25.4 to 26.8                 |

Installer: 5.4 MB.

## Where the memory goes

| Workload | Scenario | Token Huddle itself | WebView2 |
| -------- | -------- | ------------------- | -------- |
| small    | full     | 4.0                 | 34.6     |
| small    | compact  | 3.9                 | 32.3     |
| small    | hidden   | 3.9                 | none     |
| large    | full     | 25.5                | 33.5     |
| large    | compact  | 25.7                | 32.2     |
| large    | hidden   | 26.1                | none     |

A hidden widget has no window, so WebView2 is not running then.

## How to read it

- The small workload with a visible widget is the tightest. WebView2 needs 32 to 35 MB there, about
  the same with any amount of data, so it leaves 3 to 4 MB of room. An update of WebView2 can change
  it, and so can new features in the widget.
- Part of the gain is WebView2's low memory level: Windows keeps less of the idle widget in physical
  memory. That lowers this metric, but not the amount of memory the widget has reserved.
- The Electron runs with large data vary a lot (140.6 to 190.1 MB). Even against the lowest of them,
  every Tauri run with large data stays under half.

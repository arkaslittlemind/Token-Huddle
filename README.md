# Token Huddle

A small always-on-top desktop widget that shows where you stand on your coding-agent usage limits: Claude Code, Codex and OpenCode in one place, so you don't have to open each tool to check.

![Token Huddle widget](docs/widget.png)

Compact view:

![Compact view](docs/compact.png)

## It never touches your logins

Token Huddle does not read, store or use any tool's login token, and it makes no network calls of its own, except checking this project's GitHub Releases for a newer version, which **Automatically check for updates** turns off. That check sends no personal data. Otherwise it only reads what each tool hands over or writes to disk. That keeps it inside the vendors' terms, which reserve subscription logins for their own apps.

The installer is separate from the app: it downloads Microsoft's WebView2 runtime from Microsoft, only when Windows does not have it yet.

| Agent | What you see | Where it comes from |
| --- | --- | --- |
| Claude Code | Recorded tokens today, over 7 days and over 30 days; optional 5-hour and weekly limits | Local session files supply token totals automatically. Optionally enable subscription limits in Settings; Claude Code's status line then hands quota readings to a small local script. |
| Codex | 5-hour session and weekly limits, with reset times | The installed `codex` program is asked for your limits (Codex makes that call itself). If it cannot answer, the snapshot Codex writes to its session logs after each turn is used. |
| OpenCode | Tokens used today, in the last 7 days and the last 30 days | OpenCode's local database. OpenCode sits on top of many model providers, so it has no single quota to report. |

Each bar turns amber at 70% and red at 90%. The small tick on a bar marks how much of the window's time has passed: if the fill is past the tick, you are using your limit faster than the window is running out.

Every card says where its numbers came from: `live` (asked just now) or how long ago the tool last reported.

## Install

[Download for Windows](https://github.com/arkaslittlemind/token-huddle/releases/latest/download/Token-Huddle-Setup.exe), or choose the portable build from the [latest release](https://github.com/arkaslittlemind/token-huddle/releases/latest).

Two Windows builds:

- **`Token-Huddle-Setup-<version>.exe`** installs Token Huddle for your Windows user, with a Start menu entry and an uninstaller.
- **`Token-Huddle-<version>-portable.exe`** runs without installing.

The builds are not code-signed ([why](docs/code-signing.md)). The first time you run one, Windows SmartScreen may show "Windows protected your PC". Select **More info**, check that the file came from this project's GitHub Releases, then select **Run anyway**. To check a download first, see the checksum step under [Releasing](#releasing). Both keep their settings in `%APPDATA%\Token Huddle`, the same folder `npm start` uses.

### Updates

The installed and portable app check this project's GitHub Releases 30 seconds after they start and then every 6 hours. When a newer version exists, the tray menu and Settings say so. In the installed app, **Install update** downloads it and restarts into the new version; nothing is downloaded or installed before you click. The portable app cannot replace itself, so **Download** opens the release page instead. Click **Check for updates** in Settings to check immediately; the result shows whether Token Huddle is up to date or offers an update to install. Turn **Automatically check for updates** off in the tray menu or Settings to stop background checks. You can still check explicitly with the button without turning background checks back on.

### Uninstall

Uninstall Token Huddle from Windows Settings > Apps. The uninstaller removes the `statusLine` entry that **Connect** added to Claude Code's `settings.json`, the same way **Disconnect** does, and turns off "Start with Windows". Installing a newer version over an older one does not disconnect anything.

- The portable build has no uninstaller: click **Disconnect** in Settings before you delete it.
- If you linked your own status line, Token Huddle does not edit it on uninstall either. Delete the prefix from your command yourself.
- Token Huddle's own folder, `%APPDATA%\Token Huddle`, stays, because a linked status line still calls the script in it. Delete it by hand once nothing uses it.

## Run it from source

Requires Windows, [Node.js](https://nodejs.org) 22 or newer and the Rust toolchain from [rustup](https://rustup.rs), with the Microsoft C++ Build Tools that rustup asks for. `rust-toolchain.toml` pins the Rust version.

```sh
npm install
npm start
```

`npm run demo` starts it with sample data. The first start takes a few minutes, because it compiles the app.

The app is built with [Tauri](https://tauri.app): a small Rust program that shows its windows in WebView2, the web engine that is part of Windows. `npm run dist` builds the installer and the portable `.exe` in `dist/tauri/`; it never uploads anything. Versions up to 0.1.4 used Electron; the tag `v0.2.0-rc.1` is the last one with that code.

Drag the widget by its title bar; it remembers where you put it, and snaps to a screen edge when you let go close to one. Clicking the tray icon brings it forward on the first click and keeps it open. It stays above other apps when focus changes. Use the close button, **Hide widget** menu action, or **Ctrl+Alt+H** to hide it; the shortcut also reopens it. If a monitor goes away or the display scaling changes, the widget moves back into view on its own. A right-click on the tray icon (or the `···` button) opens the options: settings, compact view, theme (system, light or dark), style (solid or translucent), size (100, 115 or 130%), local files only, start with Windows.

## Settings

On start, Token Huddle looks for each supported tool and adds a card for every one it finds. A tool you install later appears on the next refresh. The very first time, the settings window opens with a short welcome: what was found, where each card's numbers come from, **Connect…** for Claude Code, and what Token Huddle never touches. **Done** (or closing the window) ends it for good. In **Settings…** you can:

- show, hide and reorder cards;
- connect or disconnect Claude Code;
- set the alert levels and switch alerts on or off for each card (see below);
- add another account of a tool that keeps its data in a separate folder (for example a work login). The folder is checked before it is saved.

### Alerts

Token Huddle shows a Windows notification when a card's session or weekly usage passes a level you set in **Settings…** (80% and 95% by default). Each level alerts once per limit until it resets, also across restarts. Every card has its own **Alerts** switch. Selecting a notification shows the widget. Demo mode never alerts.

### Connecting Claude Code

Claude Code token totals appear automatically from local session records. Totals include input, output, cache creation and cache read tokens; they are recorded activity, not subscription consumption. Coverage depends on each interface writing compatible local session records; terminal, VS Code and T3 Code coverage is still being verified. Local files are checked every minute, and Refresh checks them again. Token Huddle keeps only derived metadata in memory, without saving conversation content.

Subscription percentages require the optional bridge. **Connect…** shows the exact change first, then adds one `statusLine` entry to Claude Code's `settings.json` and keeps a backup copy of the file. **Disconnect** removes the entry again.

After each response, Claude Code runs the script. It saves your session and weekly percentages and their reset times, nothing else, and prints a short line such as `5h 24% | 7d 41%` that Claude Code shows at the bottom of the terminal.

Limits of this source:

- It updates only from Claude Code in a terminal. Claude Code in the VS Code extension and in T3 Code does not run the status line (checked in November 2026; the terminal ran Claude Code 2.1.325), so usage from those, and from other Claude apps, shows up at your next Claude Code response in a terminal.
- It carries the session and weekly limits only, not per-model limits.
- If you already have your own status line, Token Huddle will not replace it. See below to use both.
- Windows only for now.

### If you already have your own status line

Token Huddle never edits your own status line. Instead, Settings shows **Copy prefix** on the Claude Code card. Put the copied text at the very start of the `"command"` value under `"statusLine"` in Claude Code's `settings.json`, inside its quotes, and save. It is already escaped for JSON.

The prefix saves your session and weekly usage for the widget, then hands Claude Code's input on, unchanged, to your own command. Your status line looks the same as before. If saving fails, your command still gets its input. The card then shows **Linked**, and the usage arrives after your next Claude Code response in a terminal. Each response takes a little longer, because PowerShell starts first.

To unlink, delete the prefix from the command again.

## Caveats

- Built and tested on Windows 11.
- Codex's "read rate limits" request is marked experimental by Codex and may change. The session-log fallback keeps the card working if it does.
- A live Codex reading is refreshed every 5 minutes; local sources every minute. The refresh button forces an update.
- "Local files only" stops Token Huddle from starting the `codex` program; Codex then shows the reading from its last turn.

## Project layout

```text
src-tauri/core/              the logic, without Tauri: cards, readings, settings, alerts, placement, updates
src-tauri/core/src/providers/  one file per agent; mod.rs is the registry and the provider contract
src-tauri/app/               the app: windows, tray, hotkey, refresh loop, notifications, updater
src-tauri/app/windows/       what the installer adds: the move from 0.1.x and the uninstaller's disconnect step
src/renderer/                the widget and the settings window (plain HTML, CSS and JS)
scripts/tauri-dist.js        builds the packages and checks the installer size
scripts/tauri-screenshot.js  captures the widget to a PNG (debug builds only)
scripts/tauri-icons.js       draws the app, tray and alert icons from the mark
scripts/profile-gate.js      measures the packaged app's memory beside Electron 0.1.4
scripts/check-*.ps1          install, update, uninstall and move from 0.1.4, on GitHub Actions only
scripts/release-notes.js     takes a release's notes from CHANGELOG.md
scripts/latest-*.js          the update files that installed copies read
scripts/capture-statusline.ps1  records Claude Code's status line input to refresh a test fixture
test/                        tests of the pages and scripts, and sample vendor data for all tests
docs/                        screenshots, brand, code signing, beta guide, launch playbook, site deployment
.github/workflows/           Verify (pull requests and main) and the tagged release build
site/                        the landing page (Astro + TypeScript); reads the brand from src/renderer at build time
```

## Adding a provider

1. Add `src-tauri/core/src/providers/<id>.rs` with a struct that implements the `Provider` trait. The steps and the contract are at the top of [providers/mod.rs](src-tauri/core/src/providers/mod.rs).
2. Declare the module there and add the struct to `PROVIDERS`.
3. Add the tool's official mark to `src/renderer/agent-marks.js`.
4. Add a sample of the vendor's data to `test/fixtures/` and a test that reads it in `src-tauri/core/tests/`.

Two rules for every provider:

- **No logins.** Do not read a tool's token or credential file, and do not call a vendor's service with it. Use data the tool itself writes or hands over.
- **No shared state.** Keep per-account state in the `cache` passed to `read()`, not in statics, so two accounts of the same provider do not share it.

## Tests

```sh
npm test
cargo test --manifest-path src-tauri/Cargo.toml --workspace
```

The first command tests the pages and the scripts with Node's built-in runner, the second the app. Neither needs the network. `npm run icons` once draws the icons that a build of the app needs. [test/fixtures/README.md](test/fixtures/README.md) says where each sample came from.

Before sending a change, run the full check:

```sh
npm run verify
```

It runs ESLint, the Prettier format check (`npm run format` fixes formatting), the tests (and fails if no test ran), the Rust format check, Clippy and the Rust tests, then the landing page's own checks, tests and build. The landing page is a separate npm project that needs Node.js 22.23.4 or newer; install it once with `npm ci --prefix site`. GitHub Actions runs the same command on Windows for every pull request and every push to `main` ([.github/workflows/verify.yml](.github/workflows/verify.yml)).

## Landing page deployment

The static site in `site/` is deployed on Cloudflare Pages at
`tokenhuddle.arkaslittlemind.com`, with the custom domain active. See [deployment settings, DNS setup and rollback](docs/site-deployment.md);
its deployment record holds the live evidence and the acceptance checks.

To work on the page locally, run `npm run site:dev` (dev server) or `npm run site:build` (static build in `site/dist/`).

## Releasing

Releases are built by GitHub Actions from a version tag ([.github/workflows/release.yml](.github/workflows/release.yml)), never from a local machine:

1. Set `version` in `package.json` (`0.x` until the public launch is stable).
2. In `CHANGELOG.md`, rename `[Unreleased]` to `[X.Y.Z] - YYYY-MM-DD`, add a fresh empty `[Unreleased]` above it, and update the link references at the bottom. 
3. Commit, then push a tag `vX.Y.Z` that matches the version.
4. The workflow checks that the tag, the version and that `CHANGELOG.md` section belong together (it stops if the tag and version differ or the section is missing), runs the whole Verify workflow, which builds the installer and the portable `.exe` and tests them, takes the release notes from the section, and attaches both files to a **draft** GitHub Release with `SHA256SUMS.txt` and the files the in-app updater reads.
5. Review the draft on GitHub and publish it.

The workflow signs the installer for the updater and attaches `latest.json`, which the in-app updater reads. Installed copies accept only an installer that is signed for its version with the release key, so this needed, once:

- a key pair, made on your own computer with `npx tauri signer generate -w "$HOME/.tauri/token-huddle.key"` and a password;
- the private key and its password as the GitHub Actions secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, and a backup of both outside GitHub. Without them, installed copies can never update again. Never replace the key pair after a release from 0.2.0 on, for the same reason;
- the public key as `plugins.updater.pubkey` in `src-tauri/app/tauri.conf.json`. The workflow stops when it does not belong to the private key.

0.1.x installs (Electron) move to the current version with the same "Install update" click. They read `latest.yml`, always from the latest normal release, so every release from 0.2.0 on carries that file too and none may drop it. A pre-release (`v0.2.0-rc.1`) moves nobody: 0.1.x only asks GitHub for the latest release, and the workflow leaves the file out. The installer then takes over from the Electron install ([hooks.nsh](src-tauri/app/windows/hooks.nsh)); `scripts/check-handover.ps1` tests that on GitHub Actions with the published 0.1.4. If the old uninstaller fails, 0.1.x stays installed beside the new app and the next update of the Tauri build tries again. The app itself removes only the download cache of the old updater, at a normal start of the installed release build and never while 0.1.x is installed.

Check a download with `Get-FileHash <file> -Algorithm SHA256` against `SHA256SUMS.txt`. A tag with a suffix (`v0.1.0-rc.1`) makes a pre-release that takes its notes from `[Unreleased]`; use it only to test the pipeline. `npm run dist` builds the same two files locally.

The release workflow also attaches `Token-Huddle-Setup.exe`, a copy of the versioned installer included in the checksums. The landing page uses `/releases/latest/download/Token-Huddle-Setup.exe` so clicking Download starts the installer download even without JavaScript or a successful GitHub API lookup. This requires a public, published stable release.

## Disclaimer

Token Huddle is an independent, unofficial project. It is not affiliated with, endorsed by, or sponsored by Anthropic, OpenAI, or the OpenCode project. Claude and Claude Code are trademarks of Anthropic; Codex and ChatGPT are trademarks of OpenAI. The names and the official marks of Claude Code, Codex and OpenCode are used, unaltered, only to say which tools the widget reads from; the marks belong to their owners.

You are responsible for making sure your use fits the terms of the services you subscribe to. The software is provided as is, with no warranty; see the license.

## Security

See [SECURITY.md](SECURITY.md) for how to report a vulnerability and what the app does and does not touch.

## License

[MIT](LICENSE) © 2026 Arkadipta Mojumder

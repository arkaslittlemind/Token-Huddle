# Coding Standards

Conventions for Token Huddle: a Tauri desktop widget. The logic is Rust, the
pages are plain HTML, CSS and JavaScript with no framework and no build step.

## Project rules

These two rules override every other convention.

- **No logins.** Never read, store, log or send a tool's login token or
  credential file (for example `~/.claude/.credentials.json`,
  `~/.codex/auth.json`), and never call a vendor service with one. Use only
  data a tool hands over (Claude Code's status line, the `codex` program) or
  writes to disk. Token Huddle makes no network calls of its own, except
  checking this project's GitHub Releases for a newer version (Tauri's updater,
  packaged app only, "Check for updates" turns it off). It sends no personal data.
- **Another tool's settings are changed only on an explicit user action**, after
  showing the exact change, with a backup kept, and with a way to undo it. Never
  replace a user's own configuration (for example their own status line).
  One accepted exception: uninstalling undoes what Connect added (the same
  change as Disconnect) without a preview, because the uninstall is itself
  the explicit action and the README documents it. It never touches a
  user's own configuration either.

## Runtime and language

- Rust for the app, on the toolchain that `rust-toolchain.toml` pins; `cargo fmt`
  and Clippy without warnings. Add a crate only for a current requirement
- Plain JavaScript for the pages and scripts, no TypeScript and no transpiler.
  Use JSDoc one-liners only where a shape is not obvious
- Scripts run on Node.js 22+ as CommonJS (`require`, `module.exports`), with Node
  built-ins first. npm packages are development tools only
- Never block the main thread or hold an app lock during file, database or
  process work; providers read on their own threads

## Project structure

- `src-tauri/core/` - the logic: the user's card list (`instances.rs`), readings,
  settings file, alerts, placement, menu and update state. Must not depend on
  Tauri, so all of it runs under plain `cargo test`
- `src-tauri/core/src/providers/<id>.rs` - one module per tool, registered in
  `providers/mod.rs`, which documents the provider contract; shared helpers
  (window names, roll-over, clamping, number formatting) are in `util.rs`
- `src-tauri/app/` - the Tauri shell around the core: windows, tray, hotkey,
  commands and events, refresh loop, notifications, updater. Keep decisions in
  the core; the head of each module says what it does
- `src-tauri/app/capabilities/` - which commands each window may call
- `src-tauri/app/windows/hooks.nsh` - what the installer adds: the move from
  0.1.x, which must stay in every release, the wait for programs that read the
  app's file, the restart after an update that stopped, and the uninstaller's
  disconnect
- `src/renderer/` - one HTML, CSS and JS file per window (`index.*` for the
  widget, `settings.*` for the settings window), plus files both windows share:
  `tokens.css` (brand colours and fonts), `fonts/` (bundled Geist)
  and `mark.js` (the logo as data)
- `src/renderer/bridge.js` - the only way from a page to the app
  (`window.huddle`), on top of Tauri's commands and events
- `src/renderer/mark.js` - the one place the logo is defined. The widget page
  loads it with `<script>`; `scripts/icon.js` `require()`s it to draw the app,
  tray and alert icons as pixels. Keep it plain data with no imports
- `src/renderer/agent-marks.js` - the official agent marks the widget shows
  beside each tool's name, keyed by provider id, copied unaltered from
  `site/src/assets/agents/`. The widget page loads it with `<script>`;
  `test/agent-marks.test.js` `require()`s it. Keep it plain data with no imports
- `src/renderer/duration.js` - time spans as the widget writes them, shared
  the same way as `mark.js` (`<script>` in the widget, `require()` in tests)
- `src/renderer/guidance.js` - what a card without a usable reading says (state label and
  next action), plus the shared `ago()` wording; same sharing as `duration.js`
- `scripts/` - developer and release scripts (icons, packages, screenshot, memory
  gate, status line capture, installer checks, release notes and update files)
- `.github/workflows/` - `verify.yml` (pull requests and `main`) and
  `release.yml` (version tags, draft GitHub Release)
- `test/` - tests of the pages and scripts, and `test/fixtures/` with sample tool
  data for these and the Rust tests

## Providers

- Implement the `Provider` trait: `id`, `name`, `accent`, `about`, `detect` and
  `read`. A tool that hands its data over only after the user connects it also
  returns a `Connection` (`status`, `plan`, `connect`, `disconnect`)
- `read()` returns a Reading (`state`, `source`, `via`, `windows`, ...) and
  never fails for expected conditions such as a missing tool or file; it
  returns `state: 'missing'` or `'error'` with a short user-facing `message`
- Keep per-account state in the `cache` passed to `read()`, never in statics, so two accounts of one tool do not share it
- Every path comes from `options.home` (one account's folder) or the tool's
  default; never hard-code a user's path
- Take the time from the context so tests can control it
- A window past its reset time reads as 0% (`rollOver`), never as the old value
- To add a provider, follow the steps at the top of
  `src-tauri/core/src/providers/mod.rs`

## Tauri and security

- Each window has its own capability file that lists its commands by name; give a
  window a command only when its page uses it. No shell, file system or HTTP
  plugin
- Each HTML file keeps the strict content security policy (`default-src 'none'`,
  only the app's own styles, fonts and scripts, and Tauri's IPC as the only
  connection); no inline scripts or styles, no remote content
- Renderer code builds DOM with `textContent` and `createElement`, never
  `innerHTML` with data
- Page scripts call `window.huddle` only, never `window.__TAURI__` itself
- Commands validate their arguments and report `{ ok, error }` to the settings
  window rather than failing across IPC

## Naming

- Files: lowercase, kebab-case where needed (`fake-codex.js`)
- Functions and variables: camelCase
- Constants: SCREAMING_SNAKE_CASE for fixed values (`CACHE_MS`, `SCRIPT_NAME`)
- Provider ids and card keys: lowercase `[a-z0-9-]`; card keys become file
  names, so `sanitize` enforces the pattern

## Styling

- Plain CSS per window on top of the shared `tokens.css`; use its custom
  properties instead of literal colours (see `docs/brand.md`)
- Light and dark themes: the app resolves the theme (`system` follows the
  Windows app mode) and each window sets `data-theme` on `<html>`. The
  tray icon follows the taskbar's own theme instead
- `test/contrast.test.js` checks every text token in both themes and in the
  translucent style; change a colour only with that test passing
- Geist for text and the wordmark, bundled; tabular numbers for percentages.
  The landing page adds Newsreader (bundled in `site/src/fonts`) for serif
  accents only. Never load fonts from the network
- State is shown by text and value as well as colour (amber 70%, red 90%)
- Respect `prefers-reduced-motion`

## Error handling

- Expected failures (tool not installed, file missing, program does not answer)
  become a Reading with a clear next step, not an exception
- One failing provider never breaks the other cards: `collect` isolates each
  read, and `normalize` repairs whatever a provider returns
- Settings writes are best-effort and never crash the app
- When parsing another tool's file fails, leave that file untouched

## Testing

The blueprint installs no test runner; testing is opt-in at the project level,
because the overlay can't know your stack. Adding unit testing is an explicit
setup task the AI can do through the normal workflow, either as a build-plan item
or with `/tests`. The setup should choose the stack-native runner, wire the
scripts or commands, add a small example test, and update the Commands section
of `AGENTS.md`.

When `AGENTS.md` declares a `Verify` command, treat it as the umbrella automated
gate. It combines only the checks this project actually has, in this order when
available: typecheck, tests, then build. The command does not enable an absent
test runner or replace focused evidence. It gives local work and optional CI one
exact command to run. `/ci` owns Verify and CI setup. `/tests` adds the real test
command to Verify when it already exists, but never creates CI only because
testing was configured.

**The opt-in switch is one signal: a `test` command in the Commands section of
`AGENTS.md`.** Declare one and **tests become a gate for logic-bearing steps**,
not an optional extra; leave it out and the loop verifies logic with the evidence
it already uses (run it, a screenshot, the build). Adding the runner is itself a
deliberate step, never a silent mid-step install. This is the single definition
of the switch; the skills and `ai-interaction.md` only point back here.

- **What to test (the scope rule):** pure logic where a wrong answer is possible -
  parsers, formatters, validators, id/slug builders, server actions. These have
  assertable inputs and outputs and real edge cases (empty, missing, malformed).
- **What not to test:** UI components and integration-level surfaces (render or
  export routes, anything driving a real browser or external service). Verify those
  with a screenshot and the build, not brittle unit tests.
- **The gate (when a runner is configured):** a build step that adds in-scope logic
  must ship a passing test in the same reviewable diff. The project's test command
  must be green before the step is approved, before any checkpoint commit, and
  before `/complete` merges. UI and integration-only steps are exempt and ride on
  screenshot plus build evidence.
- **When it's named:** the `/feature` spec's Testing section predicts the coverage,
  `/implement` writes the test with the step, and if a step surfaces logic the spec
  didn't foresee, add a focused test then.
- An empty suite should fail, not pass, so "no tests ran" never looks like "passed".
- Rust tests live in `src-tauri/core/tests/` and `src-tauri/app/tests/`, one file
  per module; tests of the pages and scripts in `test/`, with sample tool data in `test/fixtures/`. Record each fixture's provenance in
  `test/fixtures/README.md`, and never commit tokens, emails or account ids.
- The landing page (`site/`) is its own stack: Vitest, with tests beside the code
  (`site/src/**/*.test.ts`), run by `npm --prefix site test` and the root Verify.
- Run them via the project's test command (see Commands in `AGENTS.md`), not a
  hardcoded tool name.

Stack binding: `cargo test` for the app, Node's built-in runner (`node:test`,
`node:assert/strict`) for the pages and scripts. Use temporary folders instead of
real tool folders, a stand-in program for external tools (see
`test/fixtures/fake-codex.js`), and an explicit time for time-dependent logic. Tests never touch the network or the developer's real tool data.

## Browser Verification

Token Huddle is a desktop app, so "browser evidence" means a capture of the real
windows: `npm run screenshot -- out.png` (demo data), with `--real`
for real tool data and `--settings` for the settings window. It runs in a
separate profile and never touches the user's settings. Capture the widget for
every UI change.

For UI and integration behavior, prefer real evidence over reading the code and
assuming it works.

- Browser automation is separately opt-in through `/tests browser`. That setup
  reuses a compatible runner or prefers Playwright for supported projects, then
  documents the exact command as `Browser tests` in `AGENTS.md`.
- When `Browser tests` is declared, add focused coverage for stable behavioral
  done-whens when it is proportionate, and run the documented command during
  `/check`. Do not assume it proves visual fidelity, real authenticated-profile
  behavior, browser chrome, or another claim the test does not observe.
- If no Browser tests command is declared, do not add a runner silently in the
  middle of an unrelated feature. Use the available dev server, browser
  screenshots, build output, API output, or manual evidence instead.
- Browser tests are not part of the default Verify command or CI unless the user
  separately chooses that slower gate.
- Browser evidence is especially important for flows that click, type, submit,
  navigate, download files, render complex layouts, or depend on client-side
  state.

## Code Quality

- No commented-out code unless specified
- No unused imports or variables
- Keep functions under 50 lines when possible

## Comments

Write code that explains itself; comment only what the code cannot say.
Over-commenting is a common AI tell, so resist it.

- Comment the **why**, not the **what**. Delete any comment that restates the code.
- No banner/header blocks, section dividers, or step-by-step narration of obvious
  code. A file does not need a comment announcing each region.
- A comment earns its place only when it captures something the code can't: a
  non-obvious decision, a gotcha or workaround, why a value is what it is, or a
  link to a spec or issue.
- Prefer self-documenting names and small functions over explanatory comments.
- Keep doc comments minimal: a one-line purpose on an exported type or function is
  plenty; don't write JSDoc that just repeats the signature.
- When in doubt, leave the comment out.

## Writing

- No em dashes (U+2014) in generated content: docs, comments, commit messages,
  READMEs, specs. They read as AI-generated.
- Use a hyphen for `term - description` separators; rephrase prose with commas,
  parentheses, or a colon. Avoid en dashes and the ellipsis character too.

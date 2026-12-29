# AGENTS.md

Instructions for AI coding agents working in this project. This is the cross-tool
entry point. Codex, Google Antigravity, and OpenCode read `AGENTS.md`. Other
compatible tools do too. Claude Code reads `CLAUDE.md`, which imports this file,
so there is a single source of truth.

Claude Code, Codex, and every other AI tool must not add AI attribution to
commits or pull requests, including AI `Co-Authored-By` trailers or generated-by
signatures. Preserve genuine human attribution. See
[Commit and PR attribution](blueprint/context/ai-interaction.md#commit-and-pr-attribution)
for optional tool settings.

## What this is

Token Huddle is a small always-on-top Windows desktop widget (Tauri: Rust and WebView2) that shows
the usage limits of several AI coding agents in one place: Claude Code, Codex and
OpenCode. Developers otherwise have to open each tool to see where they stand.

Two project rules override convenience everywhere:

- **No logins.** Never read, store or send a tool's login token or credential
  file, and never call a vendor service with one. Use only data a tool hands over
  or writes to disk. Token Huddle makes no network calls of its own, except
  checking this project's GitHub Releases for a newer version, which "Check for
  updates" turns off.
- **Changelog.** Every behaviour change adds a line under `[Unreleased]` in
  `CHANGELOG.md` (Keep a Changelog, Semantic Versioning).

This project is built with the **AI Blueprint**, a workflow layer, not an
app skeleton. To start a new project, scaffold the app first in an empty folder
(create-next-app, Vite, etc.), then overlay these files on top. Never run a
framework scaffolder inside a directory that already holds the blueprint files
(`AGENTS.md`, `CLAUDE.md`, `.agents/`, `.claude/`, `blueprint/`); it fails
because the directory isn't empty.

The workflow is defined by the local skills and context files below.

## Proportional engineering

Build for established requirements, not hypothetical scale, threats, or future
flexibility. Reuse existing code, the standard library, native platform features,
and installed dependencies before adding machinery.

- Unknown scale or extensibility defaults to the smaller reversible design. Do
  not infer enterprise, multi-tenant, hostile-user, or compliance requirements.
- Derive trust and data-integrity boundaries from actual reachability: untrusted
  input, auth/session/ownership, shared persisted data, destructive operations,
  payments, secrets, and sensitive data.
- Ask only when an unknown materially changes behavior, architecture, persisted
  data, interoperability, a real security boundary, or cost. Otherwise choose the
  simplest repository-native implementation.
- Add an abstraction, dependency, service, configuration surface, compatibility
  layer, or security mechanism only for a current requirement.
- Simplicity never removes real trust-boundary validation, data-loss prevention,
  accessibility, explicit security requirements, configured tests, or project rules.
- Stack-specific template standards apply only when the project uses that stack.

## Read these when relevant

- `blueprint/config.json` - deterministic project workflow settings
- `blueprint/workflow.md` - workflow reference for configuration, skills, dashboard activity, and checks
- `blueprint/context/project-overview.md` - the project's source of truth
- `blueprint/context/coding-standards.md` - read before changing code
- `blueprint/context/ai-interaction.md` - read when running the Blueprint workflow
- `blueprint/context/current-feature.md` - the one feature or fix being built in this checkout

Reuse relevant context already loaded in the session. Claude Code imports only
this file; its Blueprint skills load the other files on demand.

## Workflow

Build one feature or fix at a time, behind review gates. The feature
loop is `/feature` -> `/implement` -> `/check` -> `/audit current` ->
`/complete`; approve the Feature spec before Implement. Each command is a local
skill at `.agents/skills/<skill>/SKILL.md` or `.claude/skills/<skill>/SKILL.md`
that carries its own instructions. Claude Code and Google Antigravity use slash
commands such as `/feature`, Codex uses `$feature`, and other tools can follow
the matching `SKILL.md` when asked.

Skills: `adopt`, `audit`, `blueprint-doctor`, `blueprint-status`, `brief`,
`check`, `ci`, `complete`, `debug`, `discovery`, `explore`, `feature`, `fix`,
`implement`, `onboard`, `overview`, `prototype`, and `tests`, plus the
explicit-only `autopilot` and `continuous`.

- Keep one active work item per checkout. Parallel work needs its own clone or
  Git worktree and branch; never replace another worker's active spec.
- `blueprint/config.json` can make review or verification stricter and tune
  local workflow settings. It never grants permission to commit, merge, push,
  deploy, publish, send, delete data, waive a failing check, or accept a finding.
- Never create or edit `blueprint/.state/run.json` directly. Tracked skills
  record dashboard activity through the managed helper.

## Commands

Node.js 22 or newer, npm, and rustup; `rust-toolchain.toml` pins the toolchain.
The logic is in `src-tauri/core`, the app around it in `src-tauri/app`, and the
pages in `src/renderer` are plain files that Tauri embeds without a build step.

- Run the app: `npm start`
- Run with sample data: `npm run demo`
- Icons: `npm run icons` draws the git-ignored `src-tauri/app/icons/` (the
  `.ico`, the tray images and the alert image) that Cargo builds need. The npm
  commands that build the app run it first
- Test: `npm test` for the pages and scripts (Node's built-in runner,
  `test/*.test.js`, no network; `scripts/test.js` fails the run when the pattern
  matches no test file. A file with zero tests still counts as one test in
  Node's report), and `cargo test --manifest-path src-tauri/Cargo.toml --workspace`
  for the app
- Rust checks: `npm run rust:verify` (format check, clippy with `-D warnings`,
  `cargo test`)
- Lint: `npm run lint` (ESLint, `eslint.config.js`)
- Format: `npm run format` to rewrite, `npm run format:check` to check
  (Prettier, `.prettierrc.json`); `cargo fmt` for Rust
- Verify: `npm run verify` (lint, format check, tests, `rust:verify`, then the landing page's
  own verify; the one automated gate, also run by `.github/workflows/verify.yml`
  for pull requests and pushes to `main`: `npm run verify:app`, all but the landing
  page, on Windows, and the landing page on Linux)
- Landing page (`site/`, Astro 7 + TypeScript, its own npm project; needs
  Node.js 22.23.4 or newer): install once with `npm ci --prefix site`, then
  `npm run site:dev` (dev server; the CSP is not applied in dev),
  `npm run site:build` (static build in `site/dist/`), or inside `site/`:
  `npm run preview`, `npm run check` (astro check), `npm test` (Vitest),
  `npm run format`, `npm run verify` (check, format check, tests, build)
- Build the Windows packages: `npm run dist` (installer and portable `.exe` in
  `dist/tauri/`; local only, never publishes; fails when the installer is over
  15 MB; `-- installer` or `-- portable` builds only that one, as CI does). CI also installs, updates and uninstalls the installer
  (`scripts/check-tauri-installer.ps1`) and moves the published 0.1.4 to it
  (`scripts/check-handover.ps1`); both refuse to run outside GitHub Actions.
  The second runs in four parts (`-Part`), each on its own runner
- Memory gate: `npm run gate -- "--baseline-executable=<exe>"
  --baseline-commit=<sha>` after `npm run dist`. The baseline is a profiling
  build of Electron 0.1.4, made at commit `c476fa4` with `npm ci` and
  `node scripts/profile-package.js`. It runs both packaged builds in turn,
  writes `report.md` and `report.json` to `coverage/memory-gate/` and exits
  with 1 unless the gate passes. It takes over an hour with the desktop
  untouched; close every other copy of the app first
- Release: push a `vX.Y.Z` tag matching `package.json` `version`, with a
  matching `CHANGELOG.md` section; `.github/workflows/release.yml` builds a
  draft GitHub Release (see README "Releasing") with a signed `latest.json`
  (`scripts/latest-json.js`). Every release that is not a pre-release also
  carries the `latest.yml` that moves 0.1.x installs (`scripts/latest-yml.js`);
  never drop it, nor the move in `src-tauri/app/windows/hooks.nsh`
- Screenshot the widget: `npm run screenshot -- out.png` (add `--real` for real
  data, `--settings` to also capture the settings window, `--view=compact` for
  the compact widget; uses a separate profile). Only debug builds have the
  capture mode; `npm run dist` fails if a release build contains it

The Blueprint skill folders (`.agents/`, `.claude/skills/`) are not tracked in
git. On a fresh clone, restore them with
`npx create-ai-blueprint@1.16.1 update`.

The Electron app of 0.1.x was removed for 0.2.0. The tag `v0.2.0-rc.1` is the
last version with its code (`src/main/`).

Browser testing is also opt-in. Run `/tests browser` or `$tests browser` to add
or normalize a browser harness and document its exact command as `Browser
tests`. Check and Continuous Mode can then reuse it without installing tooling
mid-feature.

## Agent skills

### Issue tracker

Issues and specs live in GitHub Issues on `arkaslittlemind/Token-Huddle`, used
through the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

The five default roles, each named as its label: `needs-triage`, `needs-info`,
`ready-for-agent`, `ready-for-human`, `wontfix`. See
`docs/agents/triage-labels.md`.

### Domain docs

Single-context: a root `CONTEXT.md` and `docs/adr/`, created when first needed.
See `docs/agents/domain.md`.

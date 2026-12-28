# Test fixtures

Sample vendor data the provider tests run against. When a vendor changes a format, update the fixture from a real sample and the failing tests show what broke.

| File | What it is | Provenance |
| --- | --- | --- |
| `codex-rollout.jsonl` | Lines from a Codex session log, including the `rate_limits` snapshot | **Recorded.** Structure copied from a real Codex log (November 2026); ids and token counts replaced. |
| `codex-app-server.json` | Answer of `codex app-server` to `account/rateLimits/read` | **Recorded** from Codex 0.169.0 (November 2026, Plus plan); account id redacted, reset-credit details removed. |
| `fake-codex.js` | A stand-in for `codex app-server` that replays the file above, or fails in the ways its first lines list | Written for the tests. |
| `codex-parity/cases.json` | Codex session logs, app-server answers and the refreshes to run on them, that both apps get, for `src-tauri/core/tests/codex_parity.rs` and `test/codex-parity.test.js` | **Written for the tests** in the shape of the two recordings above. Every percentage and time is invented. |
| `codex-parity/expected.json` | The cards the Electron app shows after each refresh | **Generated** by the JS provider with `node scripts/codex-parity.js`. Regenerate after a change to the cases or the JS provider, never by hand. |
| `demo-reading.json` | What `src/main/providers/demo.js` returns, for the Rust demo port (`src-tauri/core/tests/demo.rs`) | **Generated** with `Date.now` fixed at `1798000000000`: `node -e "Date.now=()=>1798000000000;console.log(JSON.stringify(require('./src/main/providers/demo').read(),null,2))"`. Regenerate when the demo data changes. |
| `claude-parity/cases.json` | Claude Code folders (session records, settings, status line snapshots) that both apps read, for `src-tauri/core/tests/parity.rs` and `test/claude-parity.test.js` | **Written for the tests.** Every id, count and time is invented. `{data}` stands for the case's Token Huddle data folder. |
| `claude-parity/expected.json` | The cards the Electron app shows for those folders | **Generated** by the JS providers with `node scripts/claude-parity.js`. Regenerate after a change to the cases or the JS providers, never by hand. |
| `connect-parity/cases.json` | Claude Code settings files, as text, on which both apps run Connect, Disconnect and link, for `src-tauri/core/tests/connect_parity.rs` and `test/connect-parity.test.js` | **Written for the tests.** `{data}` stands for the case's Token Huddle data folder. |
| `connect-parity/expected.json` | The status line script, and the settings file, backup and answer after each step | **Generated** by the JS provider with `node scripts/connect-parity.js`. Regenerate after a change to the cases or the JS provider, never by hand. |
| `opencode-parity/cases.json` | OpenCode databases as SQL (`{now}` is 2026-11-17 12:00 UTC in ms) that both apps read, for `src-tauri/core/tests/opencode_parity.rs` and `test/opencode-parity.test.js` | **Written for the tests** on the columns the provider reads. Every id, count, cost and model name is invented. |
| `opencode-parity/expected.json` | The cards the Electron app shows for those databases | **Generated** by the JS provider with `node scripts/opencode-parity.js`. Regenerate after a change to the cases or the JS provider, never by hand. |
| `settings-0.1.4.json` | A settings file as 0.1.4 writes it, plus one field it does not know, for the Rust settings round trip (`src-tauri/core/tests/settings.rs`) | **Written for the tests** in the shape `src/main/main.js` saves; card keys, folders and times invented. |
| `settings-parity/cases.json` | Steps in the settings window (commands with right and wrong values), for `src-tauri/app/tests/settings_window.rs` and `test/settings-parity.test.js` | **Written for the tests.** `{root}` stands for the case's temporary folder and `{added}` for the key of the account added last. With `"agree": false`, the user cancels the Connect dialog. |
| `settings-parity/expected.json` | What `src/main/main.js` answers to each step, then sends to the settings window, and does with a connection, the Connect dialog and the clipboard, and its state after a restart | **Generated** by running `main.js` under plain Node with stand-ins for Electron and the providers: `node scripts/settings-parity.js`. Regenerate after a change to the cases or `main.js`, never by hand. |
| `updates-parity/expected.json` | Every state of an update that `src/main/updates.js` can reach, where each event leads and what the tray and Settings show, for `src-tauri/core/tests/updates_parity.rs` and `test/updates-parity.test.js` | **Generated** by the JS module with `node scripts/updates-parity.js`. Regenerate after a change to the JS module, never by hand. |
| `updater/` | A stand-in for the installer (`setup.bin`), a public key, and signatures for version 99.0.0, for 98.0.0, without a version, and with another key, for `src-tauri/app/tests/releases.rs` and `test/latest-json.test.js` | **Generated** with `npx tauri signer generate` and `npx tauri signer sign` and two throwaway key pairs. The private keys are gone, and neither is the release key: to change a file, make all of them again. |
| `claude-statusline-input.json` | The JSON Claude Code passes to a status line command | **Recorded** from Claude Code 2.1.325 in a terminal (November 2026). Keys, nesting and value types are real; ids, paths, repository, model, cost, token and usage numbers replaced. |

Never commit real tokens, emails or account ids in a fixture.

## Recording the Claude Code status line input again

1. Save a copy of `~/.claude/settings.json`.
2. Set its `statusLine` to
   `{ "type": "command", "command": "powershell -NoProfile -ExecutionPolicy Bypass -File \"<repo>/scripts/capture-statusline.ps1\" \"<temp folder>/claude-statusline-raw.json\"" }`,
   with forward slashes in both paths and the output outside the repository.
3. Start a new `claude` session in a terminal and send one message. The status line shows `recording`.
4. Put the saved `settings.json` back.
5. Copy the recording's keys, nesting and value types into the fixture. Replace every id, path, repository and model name, and every cost, token and usage number. Keep the `rate_limits` values the tests expect. Delete the raw recording.

Claude local-session reader tests construct synthetic metadata-only records in temporary folders. Field names and nesting follow the locally observed assistant timestamp, requestId, message.id and message.usage structure (November 2026). No conversation text, paths or real IDs are copied. Cross-interface origin remains unverified.

Performance profiling fixtures are generated by scripts/performance-data.js in temporary folders. They contain metadata-only synthetic Claude assistant messages, duplicate OpenCode v1/v2 rows, and a Codex local rate-limit event. Two accounts use different token totals (15 and 16 tokens per message). Small: 100 messages/account; large: 100,000 messages/account. Time is fixed at local 2026-11-18 15:00; no personal records or credentials are copied.

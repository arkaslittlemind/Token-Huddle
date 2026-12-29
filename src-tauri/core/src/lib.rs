//! Token Huddle's logic, with no Tauri dependency, so all of it runs under
//! plain `cargo test`. The `app` crate wires it to windows and events.
//!
//! It was ported from the Electron app, versions 0.1.x. The files in
//! `src/main/`, `test/` and `scripts/` that comments in both crates call the
//! original are in the tag `v0.2.0-rc.1`. The results of that app in
//! `test/fixtures/*-parity/` were recorded there too and do not change.

pub mod alerts;
pub mod appearance;
pub mod cleanup;
pub mod debounce;
pub mod demo;
pub mod desktop;
pub mod instances;
mod js;
pub mod menu;
pub mod missing_webview;
pub mod placement;
pub mod providers;
pub mod settings;
pub mod settings_window;
pub mod snapshot;
pub mod tooltip;
pub mod updater_cache;
pub mod updates;

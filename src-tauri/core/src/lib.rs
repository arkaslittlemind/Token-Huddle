//! Token Huddle's logic, with no Tauri dependency, so all of it runs under
//! plain `cargo test`. The `app` crate wires it to windows and events.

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

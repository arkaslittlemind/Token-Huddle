//! Token Huddle's logic, with no Tauri dependency, so all of it runs under
//! plain `cargo test`. The `app` crate wires it to windows and events.

pub mod appearance;
pub mod debounce;
pub mod demo;
pub mod desktop;
pub mod instances;
pub mod menu;
pub mod placement;
pub mod providers;
pub mod settings;
pub mod snapshot;
pub mod tooltip;

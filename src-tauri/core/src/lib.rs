//! Token Huddle's logic, with no Tauri dependency, so all of it runs under
//! plain `cargo test`. The `app` crate wires it to windows and events.

pub mod appearance;
pub mod demo;
pub mod menu;
pub mod settings;
pub mod snapshot;
pub mod tooltip;

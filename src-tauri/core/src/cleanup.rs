//! What the uninstaller undoes in other tools' settings. Ported from
//! src/main/cleanup.js. The app runs it for `--uninstall-cleanup`.

use std::path::Path;

use serde_json::Value;

use crate::providers::Provider;

/// One card that was tried.
#[derive(Debug, Clone, PartialEq)]
pub struct Disconnected {
    pub key: String,
    pub result: Result<(), String>,
}

pub fn disconnect_all(
    _saved: &Value,
    _providers: &[&dyn Provider],
    _data_dir: &Path,
) -> Vec<Disconnected> {
    unimplemented!()
}

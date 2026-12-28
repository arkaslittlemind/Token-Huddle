//! What the uninstaller undoes in other tools' settings. Ported from
//! src/main/cleanup.js. The app runs it for `--uninstall-cleanup`.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
};

use serde_json::Value;

use crate::{instances, providers::Provider};

/// One card that was tried.
#[derive(Debug, Clone, PartialEq)]
pub struct Disconnected {
    pub key: String,
    pub result: Result<(), String>,
}

/// Disconnects every saved card whose provider has a connection, which removes
/// only what Token Huddle added. The saved list is sanitized first, as on every
/// normal start: card keys become file names. Cards run one at a time, so two
/// cards that share a settings file never race. One failure never stops the others.
pub fn disconnect_all(
    saved: &Value,
    providers: &[&dyn Provider],
    data_dir: &Path,
) -> Vec<Disconnected> {
    let mut results = Vec::new();
    for instance in instances::sanitize(saved, providers) {
        let provider = providers.iter().find(|p| p.id() == instance.provider);
        let Some(connection) = provider.and_then(|p| p.connection()) else {
            continue;
        };
        let disconnect = || connection.disconnect(&instances::account(&instance, data_dir));
        let result = catch_unwind(AssertUnwindSafe(disconnect))
            .unwrap_or_else(|_| Err("The provider panicked".into()));
        results.push(Disconnected {
            key: instance.key,
            result,
        });
    }
    results
}

use std::path::PathBuf;

use huddle_core::demo;
use serde_json::Value;

/// What the JS demo provider returned at this time; see test/fixtures/README.md.
const FIXTURE_NOW: i64 = 1_798_000_000_000;

#[test]
fn demo_reading_matches_the_electron_demo_provider() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures/demo-reading.json");
    let expected: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();

    assert_eq!(Value::Array(demo::read(FIXTURE_NOW)), expected);
}

use std::fs;

use stretchedx_lib::observability;
use tempfile::TempDir;

#[test]
fn tracing_writes_to_a_rotating_local_log_directory() {
    let temp = TempDir::new().unwrap();
    let guard = observability::initialize(temp.path()).unwrap();

    tracing::info!(target: "stretchedx::test", "release-observability-test");
    drop(guard);

    let logs = temp.path().join("logs");
    let contents = fs::read_dir(logs)
        .unwrap()
        .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect::<String>();
    assert!(contents.contains("release-observability-test"));
}

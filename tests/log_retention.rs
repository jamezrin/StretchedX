use std::fs;

use stretchedx_lib::observability;
use tempfile::TempDir;

#[test]
fn old_daily_logs_are_removed() {
    let temp = TempDir::new().unwrap();
    let logs = temp.path().join("logs");
    fs::create_dir_all(&logs).unwrap();
    for day in 1..=28 {
        fs::write(logs.join(format!("stretchedx.log.2026-02-{day:02}")), "old").unwrap();
    }
    fs::write(logs.join("notes.txt"), "not a log").unwrap();

    let guard = observability::initialize(temp.path()).unwrap();
    drop(guard);

    let names = fs::read_dir(&logs)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    let kept = names
        .iter()
        .filter(|name| name.starts_with("stretchedx.log."))
        .count();
    assert!(kept <= observability::MAX_LOG_FILES, "kept {kept} logs");
    assert!(names.contains(&"notes.txt".to_owned()));
}

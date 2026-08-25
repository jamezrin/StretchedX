use std::{fs, path::Path};

use chrono::Utc;
use gameresx_lib::{
    domain::{
        AutomationRules, DisplaySettings, DisplaySnapshot, ExecutableMatcher, Game, GameProfile,
        Resolution, SCHEMA_VERSION, ScalingMode,
    },
    storage::{AppConfigV1, ProfileStore, RecoveryJournal},
};
use serde_json::json;
use tempfile::tempdir;
use uuid::Uuid;

fn profile() -> GameProfile {
    GameProfile {
        schema_version: SCHEMA_VERSION,
        id: Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap(),
        game: Game {
            id: Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap(),
            name: "Example Game".into(),
            steam_app_id: Some(252_490),
            executable_matchers: vec![ExecutableMatcher {
                executable_name: "RustClient.exe".into(),
            }],
            artwork: None,
        },
        target_display_id: "display-1".into(),
        display_settings: DisplaySettings {
            game_resolution: Resolution::new(1920, 1440).unwrap(),
            output_resolution: Resolution::new(2560, 1440).unwrap(),
            refresh_rate_millihertz: Some(240_000),
            scaling_mode: ScalingMode::Stretch,
            fullscreen: true,
        },
        automation_rules: AutomationRules {
            apply_on_process_start: true,
            restore_on_final_process_exit: true,
        },
        enabled: true,
    }
}

fn snapshot() -> DisplaySnapshot {
    DisplaySnapshot {
        schema_version: SCHEMA_VERSION,
        backend_id: "test-backend".into(),
        captured_at: Utc::now(),
        payload: json!({ "mode": "native" }),
        summary: "Test snapshot".into(),
    }
}

#[test]
fn save_then_load_round_trips_atomically() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("profiles.json");
    let store = ProfileStore::new(&path);
    let config = AppConfigV1::new(vec![profile()]);

    store.save(&config).unwrap();

    assert_eq!(store.load().unwrap(), config);
    assert!(path.exists());
    assert!(
        !directory
            .path()
            .read_dir()
            .unwrap()
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().contains(".tmp"))
    );
}

#[test]
fn invalid_json_is_preserved_and_reported() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("profiles.json");
    let invalid_document = b"{ definitely not valid JSON";
    fs::write(&path, invalid_document).unwrap();

    let error = ProfileStore::new(&path).load().unwrap_err();

    assert_eq!(error.code(), "invalid_profile_document");
    assert!(
        invalid_copy(directory.path(), "profiles.json")
            .is_some_and(|copy| { fs::read(copy).unwrap() == invalid_document })
    );
}

#[test]
fn recovery_is_only_cleared_explicitly() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("recovery.json");
    let journal = RecoveryJournal::new(&path);
    let expected = snapshot();

    journal.write(&expected).unwrap();

    assert_eq!(RecoveryJournal::new(&path).load().unwrap(), Some(expected));
    assert!(path.exists());

    journal.clear().unwrap();

    assert_eq!(journal.load().unwrap(), None);
    assert!(!path.exists());
}

fn invalid_copy(directory: &Path, original_name: &str) -> Option<std::path::PathBuf> {
    directory
        .read_dir()
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name().is_some_and(|name| {
                name.to_string_lossy()
                    .starts_with(&format!("{original_name}."))
            }) && path
                .extension()
                .is_some_and(|extension| extension == "invalid")
        })
}

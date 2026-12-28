use std::{fs, path::Path};

use chrono::Utc;
use serde_json::{json, to_vec, to_vec_pretty};
use stretchedx_lib::{
    app::AppPaths,
    domain::{
        AutomationRules, DisplaySettings, DisplaySnapshot, ExecutableMatcher, Game, GameProfile,
        Resolution, SCHEMA_VERSION, ScalingMode,
    },
    settings::{AppSettings, SettingsStore},
    storage::{AppConfigV1, ProfileStore, RecoveryJournal},
};
use tempfile::tempdir;
use uuid::Uuid;

fn profile() -> GameProfile {
    GameProfile {
        preset_id: None,
        preset_name: "Default".into(),
        presets: Vec::new(),
        schema_version: SCHEMA_VERSION,
        id: Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap(),
        game: Game {
            id: Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap(),
            name: "Example Game".into(),
            steam_app_id: Some(252_490),
            executable_matchers: vec![ExecutableMatcher {
                executable_name: "RustClient.exe".into(),
            }],
            launcher: None,
            launch: None,
            artwork: None,
        },
        target_display_id: "display-1".into(),
        display_settings: DisplaySettings {
            game_resolution: Resolution::new(1920, 1440).unwrap(),
            output_resolution: Resolution::new(2560, 1440).unwrap(),
            refresh_rate_millihertz: Some(240_000),
            scaling_mode: ScalingMode::Stretch,
            fullscreen: true,
            use_driver_scaling: false,
            color_vibrance: None,
            hdr: None,
            vrr: None,
            keep_desktop_scale: false,
            turn_off_other_monitors: false,
        },
        automation_rules: AutomationRules {
            apply_on_process_start: true,
            restore_on_final_process_exit: true,
            only_in_front: false,
            wait_before_switching: false,
            switch_before_launching: false,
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
        driver_scaling: Vec::new(),
        driver_vibrance: Vec::new(),
        hdr: Vec::new(),
        vrr: Vec::new(),
        added_sizes: Vec::new(),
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
fn save_rejects_a_profile_with_an_unsupported_schema_before_replacing_the_document() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("profiles.json");
    let original = b"existing profile document";
    fs::write(&path, original).unwrap();
    let mut invalid_profile = profile();
    invalid_profile.schema_version = 2;

    let error = ProfileStore::new(&path)
        .save(&AppConfigV1::new(vec![invalid_profile]))
        .unwrap_err();

    assert_eq!(error.code(), "unsupported_schema_version");
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn save_overwrites_an_existing_destination_with_the_new_config() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("profiles.json");
    let store = ProfileStore::new(&path);
    let first = AppConfigV1::new(vec![profile()]);
    let replacement = AppConfigV1::new(Vec::new());

    store.save(&first).unwrap();
    store.save(&replacement).unwrap();

    assert_eq!(store.load().unwrap(), replacement);
}

#[test]
fn save_writes_camel_case_schema_versioned_json() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("profiles.json");

    ProfileStore::new(&path)
        .save(&AppConfigV1::new(vec![profile()]))
        .unwrap();

    let document: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(document["schemaVersion"], 1);
    assert_eq!(document["profiles"][0]["schemaVersion"], 1);
    assert_eq!(document["profiles"][0]["targetDisplayId"], "display-1");
    assert!(document.get("schema_version").is_none());
}

#[test]
fn settings_save_round_trips_atomically_and_replaces_the_destination() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let store = SettingsStore::new(&path);
    let replacement = AppSettings {
        start_with_os: true,
        close_to_tray: false,
        watcher_poll_interval_ms: 750,
        ..AppSettings::default()
    };
    fs::write(&path, b"old settings").unwrap();

    store.save(&replacement).unwrap();

    assert_eq!(store.load().unwrap(), replacement);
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
fn settings_from_before_start_minimised_still_open_the_window() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("settings.json");
    fs::write(&path, br#"{"schemaVersion":1,"startWithOs":true}"#).unwrap();

    let settings = SettingsStore::new(&path).load().unwrap();

    assert!(settings.start_with_os);
    assert!(!settings.start_minimised);
}

#[test]
fn invalid_settings_json_is_preserved_and_reported() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let invalid_document = b"{ definitely not valid JSON";
    fs::write(&path, invalid_document).unwrap();

    let error = SettingsStore::new(&path).load().unwrap_err();

    assert_eq!(error.code(), "invalid_settings_document");
    assert!(
        invalid_copy(directory.path(), "settings.json")
            .is_some_and(|copy| fs::read(copy).unwrap() == invalid_document)
    );
}

#[test]
fn invalid_settings_schema_is_preserved_and_reported() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let mut document = serde_json::to_value(AppSettings::default()).unwrap();
    document["schemaVersion"] = 2.into();
    let invalid_document = to_vec_pretty(&document).unwrap();
    fs::write(&path, &invalid_document).unwrap();

    let error = SettingsStore::new(&path).load().unwrap_err();

    assert_eq!(error.code(), "invalid_settings_document");
    assert!(
        invalid_copy(directory.path(), "settings.json")
            .is_some_and(|copy| fs::read(copy).unwrap() == invalid_document)
    );
}

#[test]
fn invalid_settings_are_rejected_before_replacing_the_document() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let original = b"existing settings document";
    fs::write(&path, original).unwrap();
    let invalid = AppSettings {
        schema_version: 2,
        ..AppSettings::default()
    };

    let error = SettingsStore::new(&path).save(&invalid).unwrap_err();

    assert_eq!(error.code(), "unsupported_schema_version");
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn invalid_schema_document_is_preserved_and_reported() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("profiles.json");
    let mut document = serde_json::to_value(AppConfigV1::new(vec![profile()])).unwrap();
    document["profiles"][0]["schemaVersion"] = 2.into();
    let invalid_document = to_vec_pretty(&document).unwrap();
    fs::write(&path, &invalid_document).unwrap();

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

#[test]
fn invalid_recovery_journal_is_preserved_and_reported() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("recovery.json");
    let mut document = serde_json::to_value(snapshot()).unwrap();
    document["schemaVersion"] = 2.into();
    let invalid_document = to_vec(&document).unwrap();
    fs::write(&path, &invalid_document).unwrap();

    let error = RecoveryJournal::new(&path).load().unwrap_err();

    assert_eq!(error.code(), "invalid_recovery_journal");
    assert!(
        invalid_copy(directory.path(), "recovery.json")
            .is_some_and(|copy| { fs::read(copy).unwrap() == invalid_document })
    );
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

#[test]
fn the_data_folder_did_not_move() {
    let folder = AppPaths::standard().unwrap();

    assert!(folder.is_absolute());
    assert_eq!(folder.file_name().unwrap(), "com.jamezrin.stretchedx");
}

#[test]
fn a_game_saved_before_presets_keeps_its_existing_setup_as_default() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("profiles.json");
    let original = AppConfigV1::new(vec![profile()]);
    let mut old = json!(original);
    let game = old["profiles"][0].as_object_mut().unwrap();
    game.remove("presetName");
    game.remove("presets");
    fs::write(&path, to_vec(&old).unwrap()).unwrap();
    assert_eq!(ProfileStore::new(&path).load().unwrap(), original);
}

#[test]
fn saving_a_game_keeps_both_the_selected_preset_and_the_other_monitors_settings() {
    use stretchedx_lib::rules::presets::{PresetChange, change};

    let directory = tempdir().unwrap();
    let path = directory.path().join("profiles.json");
    let store = ProfileStore::new(&path);
    let mut game = profile();
    change(&mut game, PresetChange::Create("TV".into())).unwrap();
    game.target_display_id = "tv".into();
    game.display_settings.color_vibrance = Some(75);
    let config = AppConfigV1::new(vec![game]);
    store.save(&config).unwrap();
    let mut saved = store.load().unwrap();
    assert_eq!(saved, config);
    change(
        &mut saved.profiles[0],
        PresetChange::Select("Default".into()),
    )
    .unwrap();
    assert_eq!(saved.profiles[0].target_display_id, "display-1");
    assert_eq!(
        saved.profiles[0].display_settings,
        profile().display_settings
    );
}

#[test]
fn ambiguous_names_and_invalid_inactive_settings_are_rejected_before_switching() {
    use stretchedx_lib::rules::presets::{PresetChange, change};

    let mut game = profile();
    change(&mut game, PresetChange::Create("TV".into())).unwrap();
    game.presets[0].name = "tv".into();
    assert_eq!(
        game.validate_for_saving().unwrap_err().code(),
        "preset_name_taken"
    );
    assert!(serde_json::from_value::<GameProfile>(json!(game)).is_err());

    game.presets[0].name = "Main".into();
    game.presets[0].display_settings.refresh_rate_millihertz = Some(0);
    assert_eq!(
        game.validate_for_saving().unwrap_err().code(),
        "invalid_refresh_rate"
    );
    assert!(serde_json::from_value::<GameProfile>(json!(game)).is_err());
}

#[test]
fn old_profiles_and_recovery_files_leave_hdr_unchanged() {
    let game = json!(profile());
    assert!(game["displaySettings"].get("hdr").is_none());
    let saved: GameProfile = serde_json::from_value(game).unwrap();
    assert_eq!(saved.display_settings.hdr, None);

    let desktop = json!(snapshot());
    assert!(desktop.get("hdr").is_none());
    let saved: DisplaySnapshot = serde_json::from_value(desktop).unwrap();
    assert!(saved.hdr.is_empty());
}

#[test]
fn a_new_preset_copies_hdr_and_keeps_its_own_choice_on_disk() {
    use stretchedx_lib::rules::presets::{PresetChange, change};

    let directory = tempdir().unwrap();
    let store = ProfileStore::new(directory.path().join("profiles.json"));
    let mut game = profile();
    game.display_settings.hdr = Some(true);
    change(&mut game, PresetChange::Create("Standard".into())).unwrap();
    assert_eq!(game.display_settings.hdr, Some(true));
    game.display_settings.hdr = Some(false);
    store.save(&AppConfigV1::new(vec![game])).unwrap();

    let mut saved = store.load().unwrap();
    let game = &mut saved.profiles[0];
    assert_eq!(game.display_settings.hdr, Some(false));
    change(game, PresetChange::Select("Default".into())).unwrap();
    assert_eq!(game.display_settings.hdr, Some(true));
}

#[test]
fn recovery_keeps_the_first_hdr_state_of_each_monitor_across_games() {
    use stretchedx_lib::{domain::HdrState, switching::undoing_all};

    let directory = tempdir().unwrap();
    let journal = RecoveryJournal::new(directory.path().join("recovery.json"));
    let state = |id: &str, enabled| HdrState {
        display_id: id.into(),
        enabled,
    };
    let mut first = snapshot();
    first.hdr.push(state("main", false));
    let mut later = snapshot();
    later.hdr = vec![state("main", true), state("side", true)];
    let desktop = undoing_all([&first, &later].into_iter()).unwrap();
    journal.write(&desktop).unwrap();
    assert_eq!(
        journal.load().unwrap().unwrap().hdr,
        [state("main", false), state("side", true)]
    );
}

#[test]
fn profiles_keep_the_launcher_key_and_old_profiles_need_no_launcher() {
    use stretchedx_lib::integrations::launchers::{Launcher, Target};
    let directory = tempdir().unwrap();
    let path = directory.path().join("profiles.json");
    let store = ProfileStore::new(&path);
    let mut game = profile();
    game.game.steam_app_id = None;
    let legacy = serde_json::to_value(&game).unwrap();
    assert!(legacy["game"].get("launcher").is_none());
    assert_eq!(serde_json::from_value::<GameProfile>(legacy).unwrap(), game);
    game.game.launcher = Target::new(Launcher::HeroicEpic, "Quail").map(Box::new);
    let config = AppConfigV1::new(vec![game]);
    store.save(&config).unwrap();
    assert_eq!(store.load().unwrap(), config);
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(
        json["profiles"][0]["game"]["launcher"],
        serde_json::json!({"provider":"HeroicEpic","id":"Quail"})
    );
}

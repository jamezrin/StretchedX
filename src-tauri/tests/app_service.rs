use std::{
    collections::{BTreeSet, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use chrono::Utc;
use gameresx_lib::{
    app::{
        AppEvent, AppPaths, AppService, BackendDescriptor, EventSink, RecoveryState, TEST_DURATION,
    },
    backend::DisplayBackend,
    domain::{
        AutomationRules, BackendCapabilities, Display, DisplayMode, DisplaySettings,
        DisplaySnapshot, ExecutableMatcher, Game, GameProfile, Resolution, SCHEMA_VERSION,
        ScalingMode,
    },
    error::AppError,
    process::{ProcessInfo, ProcessSnapshot, ProcessSource},
    settings::AppSettings,
    storage::{AppConfigV1, ProfileStore, RecoveryJournal},
};
use serde_json::json;
use tempfile::TempDir;
use tokio::task::yield_now;
use uuid::Uuid;

#[derive(Clone, Default)]
struct FakeBackend {
    calls: Arc<Mutex<Vec<String>>>,
}

impl FakeBackend {
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl DisplayBackend for FakeBackend {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        Ok(BackendCapabilities::all())
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        Ok(vec![Display {
            id: "display-1".into(),
            name: "Test Display".into(),
            current_mode: DisplayMode::new(Resolution::new(2560, 1440)?, 240_000)?,
            available_modes: vec![DisplayMode::new(Resolution::new(2560, 1440)?, 240_000)?],
            primary: true,
        }])
    }

    async fn snapshot(&self) -> Result<DisplaySnapshot, AppError> {
        self.calls.lock().unwrap().push("snapshot".into());
        Ok(snapshot("Desktop before GameResX"))
    }

    async fn apply(&self, profile: &GameProfile) -> Result<(), AppError> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("apply:{}", profile.id));
        Ok(())
    }

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("restore:{}", snapshot.summary));
        Ok(())
    }
}

#[derive(Default)]
struct RecordingEvents(Mutex<Vec<AppEvent>>);

impl RecordingEvents {
    fn events(&self) -> Vec<AppEvent> {
        self.0.lock().unwrap().clone()
    }
}

impl EventSink for RecordingEvents {
    fn emit(&self, event: AppEvent) {
        self.0.lock().unwrap().push(event);
    }
}

struct SequenceSource {
    snapshots: Mutex<VecDeque<ProcessSnapshot>>,
}

#[async_trait]
impl ProcessSource for SequenceSource {
    async fn snapshot(&self) -> Result<ProcessSnapshot, AppError> {
        let mut snapshots = self.snapshots.lock().unwrap();
        Ok(snapshots
            .pop_front()
            .or_else(|| snapshots.back().cloned())
            .unwrap_or_else(ProcessSnapshot::empty))
    }
}

fn snapshot(summary: &str) -> DisplaySnapshot {
    DisplaySnapshot {
        schema_version: SCHEMA_VERSION,
        backend_id: "fake".into(),
        captured_at: Utc::now(),
        payload: json!({ "mode": "desktop" }),
        summary: summary.into(),
    }
}

fn profile(id: Uuid, executable: &str) -> GameProfile {
    GameProfile {
        schema_version: SCHEMA_VERSION,
        id,
        game: Game {
            id,
            name: "Example Game".into(),
            steam_app_id: Some(252_490),
            executable_matchers: vec![ExecutableMatcher {
                executable_name: executable.into(),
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

async fn service(temp: &TempDir, backend: FakeBackend, events: Arc<RecordingEvents>) -> AppService {
    AppService::new(
        AppPaths::in_directory(temp.path()),
        Arc::new(backend),
        BackendDescriptor::test("Fake display backend"),
        events,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn command_shaped_operations_persist_validate_and_restore_profiles() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let service = service(&temp, backend.clone(), Arc::default()).await;
    let id = Uuid::new_v4();
    let mut saved = profile(id, "game.exe");

    service.save_profile(saved.clone()).await.unwrap();
    saved.game.name = "Renamed Game".into();
    service.save_profile(saved.clone()).await.unwrap();

    assert_eq!(service.list_profiles().await.unwrap(), vec![saved.clone()]);
    assert_eq!(service.list_displays().await.unwrap()[0].id, "display-1");

    service.apply_profile(id).await.unwrap();
    let status = service.get_status().await;
    assert_eq!(status.active_profile_ids, BTreeSet::from([id]));
    assert!(status.automation_paused);

    service.restore_desktop().await.unwrap();
    assert!(service.get_status().await.active_profile_ids.is_empty());
    assert_eq!(
        backend.calls(),
        vec![
            "snapshot",
            &format!("apply:{id}"),
            "restore:Desktop before GameResX"
        ]
    );

    service.delete_profile(id).await.unwrap();
    assert!(service.list_profiles().await.unwrap().is_empty());
}

#[tokio::test]
async fn startup_recovery_is_surfaced_and_pauses_automation() {
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::in_directory(temp.path());
    RecoveryJournal::new(paths.recovery_path())
        .write(&snapshot("Recovered desktop"))
        .unwrap();

    let service = AppService::new(
        paths,
        Arc::new(FakeBackend::default()),
        BackendDescriptor::test("Fake display backend"),
        Arc::new(RecordingEvents::default()),
    )
    .await
    .unwrap();

    let status = service.get_status().await;
    assert!(status.automation_paused);
    assert_eq!(
        status.recovery,
        RecoveryState::Pending {
            summary: "Recovered desktop".into()
        }
    );
}

#[tokio::test(start_paused = true)]
async fn safe_test_timeout_reverts_after_exactly_fifteen_seconds() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let events = Arc::new(RecordingEvents::default());
    let service = service(&temp, backend.clone(), events.clone()).await;
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();

    service.test_profile(id).await.unwrap();
    assert_eq!(service.get_status().await.test_seconds_remaining, Some(15));
    yield_now().await;

    tokio::time::advance(TEST_DURATION - Duration::from_millis(1)).await;
    yield_now().await;
    assert!(
        !backend
            .calls()
            .iter()
            .any(|call| call.starts_with("restore:"))
    );

    tokio::time::advance(Duration::from_millis(1)).await;
    yield_now().await;
    assert!(service.get_status().await.active_profile_ids.is_empty());
    assert_eq!(
        backend.calls().last().unwrap(),
        "restore:Desktop before GameResX"
    );
    assert!(events.events().iter().any(
        |event| matches!(event, AppEvent::TestCountdown(payload) if payload.seconds_remaining == 0)
    ));
}

#[tokio::test(start_paused = true)]
async fn keep_commits_the_active_test_until_graceful_quit_restores_it() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let service = service(&temp, backend.clone(), Arc::default()).await;
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();

    service.test_profile(id).await.unwrap();
    service.keep_test().await.unwrap();
    tokio::time::advance(TEST_DURATION * 2).await;
    yield_now().await;

    assert_eq!(
        service.get_status().await.active_profile_ids,
        BTreeSet::from([id])
    );
    assert!(
        !backend
            .calls()
            .iter()
            .any(|call| call.starts_with("restore:"))
    );

    service.shutdown().await.unwrap();
    assert_eq!(
        backend.calls().last().unwrap(),
        "restore:Desktop before GameResX"
    );
}

#[tokio::test(start_paused = true)]
async fn process_watcher_drives_the_automation_engine_and_stops_cleanly() {
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::in_directory(temp.path());
    let id = Uuid::new_v4();
    ProfileStore::new(paths.profiles_path())
        .save(&AppConfigV1::new(vec![profile(id, "game.exe")]))
        .unwrap();
    let backend = FakeBackend::default();
    let events = Arc::new(RecordingEvents::default());
    let service = AppService::new(
        paths,
        Arc::new(backend.clone()),
        BackendDescriptor::test("Fake display backend"),
        events.clone(),
    )
    .await
    .unwrap();
    service
        .start_automation(Arc::new(SequenceSource {
            snapshots: Mutex::new(VecDeque::from([
                ProcessSnapshot::new(vec![ProcessInfo::new(42, "game.exe")]),
                ProcessSnapshot::new(vec![ProcessInfo::new(42, "game.exe")]),
            ])),
        }))
        .await
        .unwrap();
    yield_now().await;

    tokio::time::advance(Duration::from_secs(1)).await;
    yield_now().await;

    assert!(
        backend
            .calls()
            .iter()
            .any(|call| call == &format!("apply:{id}"))
    );
    assert!(events.events().iter().any(
        |event| matches!(event, AppEvent::Automation(payload) if payload.profile_id() == Some(id))
    ));

    service.shutdown().await.unwrap();
}

#[tokio::test]
async fn settings_round_trip_with_safe_opt_in_defaults() {
    let temp = TempDir::new().unwrap();
    let service = service(&temp, FakeBackend::default(), Arc::default()).await;

    assert_eq!(service.get_settings().await, AppSettings::default());
    assert!(!service.get_settings().await.start_with_os);

    let settings = AppSettings {
        start_with_os: true,
        close_to_tray: false,
        watcher_poll_interval_ms: 750,
    };
    service.save_settings(settings.clone()).await.unwrap();
    assert_eq!(service.get_settings().await, settings);
}

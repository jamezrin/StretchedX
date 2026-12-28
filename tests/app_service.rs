mod support;

use std::{
    collections::{BTreeSet, VecDeque},
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use stretchedx_lib::{
    app::{
        AppEvent, AppPaths, AppService, BackendDescriptor, EventSink, RecoveryState, TEST_DURATION,
    },
    backend::DisplayBackend,
    domain::{
        BackendCapabilities, Display, DisplaySnapshot, ExecutableMatcher, GameProfile,
        SCHEMA_VERSION, ScalingMode,
    },
    error::AppError,
    process::{ProcessInfo, ProcessSnapshot, ProcessSource},
    settings::{AppSettings, Pause, SettingsStore},
    storage::{AppConfigV1, ProfileStore, RecoveryJournal},
};
use tempfile::TempDir;
use tokio::{sync::Notify, task::yield_now};
use uuid::Uuid;

use support::{BusySource, FakeBackend, profile, snapshot};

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

struct CountingSource(AtomicUsize);

#[async_trait]
impl ProcessSource for CountingSource {
    async fn snapshot(&self) -> Result<ProcessSnapshot, AppError> {
        self.0.fetch_add(1, Ordering::AcqRel);
        Ok(ProcessSnapshot::empty())
    }
}

async fn let_watcher_poll(times: usize) {
    for _ in 0..times {
        tokio::time::advance(Duration::from_millis(500)).await;
        for _ in 0..10 {
            yield_now().await;
        }
    }
}

#[derive(Clone, Default)]
struct BlockingRestoreBackend {
    calls: Arc<Mutex<Vec<String>>>,
    restore_started: Arc<Notify>,
    allow_restore: Arc<Notify>,
}

#[derive(Clone, Default)]
struct BlockingApplyBackend {
    calls: Arc<Mutex<Vec<String>>>,
    physical_apply_completed: Arc<Notify>,
    allow_apply_return: Arc<Notify>,
}

#[derive(Clone, Default)]
struct FailOnceRestoreBackend {
    attempts: Arc<AtomicUsize>,
}

#[async_trait]
impl DisplayBackend for FailOnceRestoreBackend {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        Ok(BackendCapabilities::all())
    }
    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        Ok(Vec::new())
    }
    async fn snapshot(&self, _profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        Ok(snapshot("Retry baseline"))
    }
    async fn apply(
        &self,
        _profile: &GameProfile,
        _before: &DisplaySnapshot,
    ) -> Result<(), AppError> {
        Ok(())
    }
    async fn restore(&self, _snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        if self.attempts.fetch_add(1, Ordering::AcqRel) == 0 {
            Err(AppError::backend(
                "restore_once",
                "First restore fails.",
                None,
            ))
        } else {
            Ok(())
        }
    }
}

#[async_trait]
impl DisplayBackend for BlockingApplyBackend {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        Ok(BackendCapabilities::all())
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        Ok(Vec::new())
    }

    async fn snapshot(&self, _profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        Ok(snapshot("Pre-test desktop"))
    }

    async fn apply(
        &self,
        profile: &GameProfile,
        _before: &DisplaySnapshot,
    ) -> Result<(), AppError> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("apply:{}", profile.id));
        self.physical_apply_completed.notify_one();
        self.allow_apply_return.notified().await;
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

#[async_trait]
impl DisplayBackend for BlockingRestoreBackend {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        Ok(BackendCapabilities::all())
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        Ok(Vec::new())
    }

    async fn snapshot(&self, _profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        Ok(snapshot("Blocking baseline"))
    }

    async fn apply(
        &self,
        profile: &GameProfile,
        _before: &DisplaySnapshot,
    ) -> Result<(), AppError> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("apply:{}", profile.id));
        Ok(())
    }

    async fn restore(&self, _snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        self.calls.lock().unwrap().push("restore".into());
        self.restore_started.notify_one();
        self.allow_restore.notified().await;
        Ok(())
    }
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

    service.test_profile(id).await.unwrap();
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
            "restore:Desktop before Stretched X"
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

#[tokio::test]
async fn startup_preserves_pending_recovery_when_profiles_and_settings_are_invalid() {
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::in_directory(temp.path());
    RecoveryJournal::new(paths.recovery_path())
        .write(&snapshot("Recover me first"))
        .unwrap();
    fs::write(paths.profiles_path(), b"{").unwrap();
    fs::write(paths.settings_path(), b"{").unwrap();
    let events = Arc::new(RecordingEvents::default());

    let service = AppService::new(
        paths,
        Arc::new(FakeBackend::default()),
        BackendDescriptor::test("Fake display backend"),
        events.clone(),
    )
    .await
    .unwrap();

    assert_eq!(service.get_settings().await, AppSettings::default());
    assert!(service.list_profiles().await.unwrap().is_empty());
    assert_eq!(
        service.get_status().await.recovery,
        RecoveryState::Pending {
            summary: "Recover me first".into()
        }
    );
    let persistent_codes = service
        .get_status()
        .await
        .startup_errors
        .into_iter()
        .map(|error| error.code().to_owned())
        .collect::<Vec<_>>();
    assert!(persistent_codes.contains(&"invalid_profile_document".to_owned()));
    assert!(persistent_codes.contains(&"invalid_settings_document".to_owned()));
    let critical_codes = events
        .events()
        .into_iter()
        .filter_map(|event| match event {
            AppEvent::Critical(error) => Some(error.code().to_owned()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(critical_codes.contains(&"invalid_profile_document".to_owned()));
    assert!(critical_codes.contains(&"invalid_settings_document".to_owned()));
}

#[tokio::test]
async fn profile_mutation_is_rejected_during_an_active_lifecycle_then_rebuilds_after_restore() {
    let temp = TempDir::new().unwrap();
    let active = service(&temp, FakeBackend::default(), Arc::default()).await;
    let id = Uuid::new_v4();
    let saved = profile(id, "game.exe");
    active.save_profile(saved.clone()).await.unwrap();
    active.test_profile(id).await.unwrap();
    let mut renamed = saved.clone();
    renamed.game.name = "Changed under engine".into();
    assert_eq!(
        active
            .save_profile(renamed.clone())
            .await
            .unwrap_err()
            .code(),
        "profile_in_use"
    );
    assert_eq!(
        active.delete_profile(id).await.unwrap_err().code(),
        "profile_in_use"
    );
    active.restore_desktop().await.unwrap();
    active.save_profile(renamed.clone()).await.unwrap();
    assert_eq!(active.list_profiles().await.unwrap(), vec![renamed]);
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
        "restore:Desktop before Stretched X"
    );
    assert!(events.events().iter().any(|event| matches!(
        event,
        AppEvent::TestCountdown {
            seconds_remaining: 0,
            ..
        }
    )));
}

#[tokio::test(start_paused = true)]
async fn dropping_the_last_service_handle_terminates_watcher_and_countdown_tasks() {
    let temp = TempDir::new().unwrap();
    let backend: Arc<dyn DisplayBackend> = Arc::new(FakeBackend::default());
    let weak_backend = Arc::downgrade(&backend);
    let service = AppService::new(
        AppPaths::in_directory(temp.path()),
        backend.clone(),
        BackendDescriptor::test("Fake display backend"),
        Arc::new(RecordingEvents::default()),
    )
    .await
    .unwrap();
    drop(backend);
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();
    service
        .start_automation(Arc::new(CountingSource(AtomicUsize::new(0))))
        .await
        .unwrap();
    service.test_profile(id).await.unwrap();

    drop(service);
    yield_now().await;

    assert!(weak_backend.upgrade().is_none());
}

#[tokio::test(start_paused = true)]
async fn shutdown_cannot_miss_a_countdown_registration_after_a_successful_apply() {
    let temp = TempDir::new().unwrap();
    let backend = BlockingApplyBackend::default();
    let events = Arc::new(RecordingEvents::default());
    let service = AppService::new(
        AppPaths::in_directory(temp.path()),
        Arc::new(backend.clone()),
        BackendDescriptor::test("Blocking apply backend"),
        events.clone(),
    )
    .await
    .unwrap();
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();

    let test_service = service.clone();
    let test = tokio::spawn(async move { test_service.test_profile(id).await });
    backend.physical_apply_completed.notified().await;

    let first_service = service.clone();
    let first_shutdown = tokio::spawn(async move { first_service.shutdown().await });
    while !service.get_status().await.shutting_down {
        yield_now().await;
    }
    let second_service = service.clone();
    let second_shutdown = tokio::spawn(async move { second_service.shutdown().await });

    backend.allow_apply_return.notify_one();

    assert_eq!(test.await.unwrap().unwrap_err().code(), "app_shutting_down");
    assert_eq!(first_shutdown.await.unwrap(), Ok(()));
    assert_eq!(second_shutdown.await.unwrap(), Ok(()));
    assert!(service.shutdown_complete());
    assert!(service.get_status().await.active_profile_ids.is_empty());
    assert_eq!(service.get_status().await.test_seconds_remaining, None);
    assert_eq!(service.get_status().await.recovery, RecoveryState::None);
    assert_eq!(
        backend
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|call| call.starts_with("restore:"))
            .count(),
        1
    );
    assert!(
        !events
            .events()
            .iter()
            .any(|event| matches!(event, AppEvent::TestCountdown { .. }))
    );

    let event_count = events.events().len();
    tokio::time::advance(TEST_DURATION * 2).await;
    yield_now().await;
    assert_eq!(events.events().len(), event_count);
}

#[tokio::test]
async fn shutdown_admission_rejects_a_concurrent_display_apply() {
    let temp = TempDir::new().unwrap();
    let backend = BlockingRestoreBackend::default();
    let service = AppService::new(
        AppPaths::in_directory(temp.path()),
        Arc::new(backend.clone()),
        BackendDescriptor::test("Blocking backend"),
        Arc::new(RecordingEvents::default()),
    )
    .await
    .unwrap();
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();
    service.test_profile(id).await.unwrap();

    let shutdown_service = service.clone();
    let shutdown = tokio::spawn(async move { shutdown_service.shutdown().await });
    backend.restore_started.notified().await;

    assert_eq!(
        service.test_profile(id).await.unwrap_err().code(),
        "app_shutting_down"
    );

    backend.allow_restore.notify_waiters();
    shutdown.await.unwrap().unwrap();
}

#[tokio::test]
async fn failed_shutdown_is_retryable_and_the_second_attempt_restores() {
    let temp = TempDir::new().unwrap();
    let backend = FailOnceRestoreBackend::default();
    let service = AppService::new(
        AppPaths::in_directory(temp.path()),
        Arc::new(backend.clone()),
        BackendDescriptor::test("Retry backend"),
        Arc::new(RecordingEvents::default()),
    )
    .await
    .unwrap();
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();
    service.test_profile(id).await.unwrap();

    assert_eq!(service.shutdown().await.unwrap_err().code(), "restore_once");
    assert!(!service.get_status().await.shutting_down);
    service.shutdown().await.unwrap();
    assert!(service.shutdown_complete());
    assert_eq!(backend.attempts.load(Ordering::Acquire), 2);
}

#[tokio::test]
async fn ordinary_restore_is_safe_even_when_engine_rebuild_fails() {
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::in_directory(temp.path());
    let backend = FakeBackend::default();
    let events = Arc::new(RecordingEvents::default());
    RecoveryJournal::new(paths.recovery_path())
        .write(&snapshot("Pending recovery"))
        .unwrap();
    let service = AppService::new(
        paths.clone(),
        Arc::new(backend.clone()),
        BackendDescriptor::test("Fake display backend"),
        events.clone(),
    )
    .await
    .unwrap();
    fs::write(paths.profiles_path(), b"{").unwrap();

    assert_eq!(
        service.restore_desktop().await.unwrap_err().code(),
        "invalid_profile_document"
    );
    assert!(service.get_status().await.active_profile_ids.is_empty());
    assert_eq!(service.get_status().await.recovery, RecoveryState::None);
    assert!(service.get_status().await.automation_paused);
    assert!(
        RecoveryJournal::new(paths.recovery_path())
            .load()
            .unwrap()
            .is_none()
    );
    assert!(events.events().iter().any(
        |event| matches!(event, AppEvent::Critical(error) if error.code() == "invalid_profile_document")
    ));

    ProfileStore::new(paths.profiles_path())
        .save(&AppConfigV1::default())
        .unwrap();
    service.restore_desktop().await.unwrap();
    assert!(!service.get_status().await.automation_paused);
    assert_eq!(backend.count("restore:Pending recovery"), 1);
}

#[tokio::test]
async fn shutdown_succeeds_after_physical_restore_even_when_engine_rebuild_fails() {
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::in_directory(temp.path());
    let events = Arc::new(RecordingEvents::default());
    RecoveryJournal::new(paths.recovery_path())
        .write(&snapshot("Pending recovery"))
        .unwrap();
    let service = AppService::new(
        paths.clone(),
        Arc::new(FakeBackend::default()),
        BackendDescriptor::test("Fake display backend"),
        events.clone(),
    )
    .await
    .unwrap();
    fs::write(paths.profiles_path(), b"{").unwrap();

    service.shutdown().await.unwrap();

    assert!(service.shutdown_complete());
    assert!(events.events().iter().any(
        |event| matches!(event, AppEvent::Critical(error) if error.code() == "invalid_profile_document")
    ));
}

#[tokio::test]
async fn restore_failure_retains_critical_recovery_state() {
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::in_directory(temp.path());
    let backend = FakeBackend::default();
    let events = Arc::new(RecordingEvents::default());
    let service = AppService::new(
        paths.clone(),
        Arc::new(backend.clone()),
        BackendDescriptor::test("Fake display backend"),
        events.clone(),
    )
    .await
    .unwrap();
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();
    service.test_profile(id).await.unwrap();
    backend.fail_restore();

    assert_eq!(
        service.restore_desktop().await.unwrap_err().code(),
        "fake_restore_failed"
    );
    assert!(service.get_status().await.restore_failed);
    assert!(service.get_status().await.automation_paused);
    assert_eq!(
        service.get_status().await.active_profile_ids,
        BTreeSet::from([id])
    );
    assert!(
        RecoveryJournal::new(paths.recovery_path())
            .load()
            .unwrap()
            .is_some()
    );
    assert!(events.events().iter().any(
        |event| matches!(event, AppEvent::Critical(error) if error.code() == "fake_restore_failed")
    ));
}

#[tokio::test(start_paused = true)]
async fn keep_at_the_deadline_has_one_linearized_winner() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let service = service(&temp, backend.clone(), Arc::default()).await;
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();
    service.test_profile(id).await.unwrap();

    tokio::time::advance(TEST_DURATION).await;
    let keep_service = service.clone();
    let keep = tokio::spawn(async move { keep_service.keep_test().await });
    yield_now().await;
    let keep_result = keep.await.unwrap();
    let restore_count = backend
        .calls()
        .iter()
        .filter(|call| call.starts_with("restore:"))
        .count();

    match keep_result {
        Ok(()) => {
            assert_eq!(restore_count, 0);
            assert_eq!(
                service.get_status().await.active_profile_ids,
                BTreeSet::from([id])
            );
        }
        Err(error) => {
            assert_eq!(error.code(), "no_active_test");
            assert_eq!(restore_count, 1);
            assert!(service.get_status().await.active_profile_ids.is_empty());
        }
    }
}

#[tokio::test(start_paused = true)]
async fn saving_watcher_interval_restarts_the_running_watcher() {
    let temp = TempDir::new().unwrap();
    let source = Arc::new(CountingSource(AtomicUsize::new(0)));
    let service = service(&temp, FakeBackend::default(), Arc::default()).await;
    service.start_automation(source.clone()).await.unwrap();
    yield_now().await;
    assert_eq!(source.0.load(Ordering::Acquire), 1);

    service
        .save_settings(AppSettings {
            watcher_poll_interval_ms: 2_000,
            ..AppSettings::default()
        })
        .await
        .unwrap();
    yield_now().await;
    let after_restart = source.0.load(Ordering::Acquire);

    tokio::time::advance(Duration::from_secs(1)).await;
    yield_now().await;
    assert_eq!(source.0.load(Ordering::Acquire), after_restart);

    tokio::time::advance(Duration::from_secs(1)).await;
    yield_now().await;
    assert!(source.0.load(Ordering::Acquire) > after_restart);
    service.shutdown().await.unwrap();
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
        "restore:Desktop before Stretched X"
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

#[tokio::test(start_paused = true)]
async fn automation_applies_and_restores_while_unrelated_processes_churn() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let service = service(&temp, backend.clone(), Arc::default()).await;
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();
    let source = Arc::new(BusySource::default());
    service.start_automation(source.clone()).await.unwrap();

    source.start("game.exe");
    let_watcher_poll(4).await;
    assert_eq!(
        service.get_status().await.active_profile_ids,
        BTreeSet::from([id])
    );

    source.stop("game.exe");
    let_watcher_poll(4).await;
    assert!(service.get_status().await.active_profile_ids.is_empty());
    assert_eq!(backend.count("restore:Desktop before Stretched X"), 1);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn the_program_list_is_read_once_a_second_while_no_game_runs() {
    let temp = TempDir::new().unwrap();
    let source = Arc::new(CountingSource(AtomicUsize::new(0)));
    let service = service(&temp, FakeBackend::default(), Arc::default()).await;
    service.start_automation(source.clone()).await.unwrap();

    tokio::time::sleep(Duration::from_secs(10)).await;
    let before = source.0.load(Ordering::Acquire);
    tokio::time::sleep(Duration::from_secs(60)).await;

    let looks = source.0.load(Ordering::Acquire) - before;
    assert!((59..=61).contains(&looks), "{looks} looks in a minute");
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_game_is_noticed_quickly_although_the_list_is_read_less_often() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = watching(&temp, &backend, &[]).await;
    // Whatever moment between two looks the game starts at.
    for wait in [0, 100, 400, 700, 950] {
        tokio::time::sleep(Duration::from_millis(5_000 + wait)).await;
        source.start("game.exe");
        tokio::time::sleep(Duration::from_millis(1_260)).await;
        assert_eq!(
            service.get_status().await.active_profile_ids,
            BTreeSet::from([id]),
            "{wait} ms"
        );

        source.stop("game.exe");
        tokio::time::sleep(Duration::from_millis(1_010)).await;
        assert!(
            service.get_status().await.active_profile_ids.is_empty(),
            "{wait} ms"
        );
    }
    service.shutdown().await.unwrap();
}

/// A service that watches one game, `game.exe`, and has seen the programs in `running` start.
async fn watching(
    temp: &TempDir,
    backend: &FakeBackend,
    running: &[&'static str],
) -> (AppService, Arc<BusySource>, Uuid) {
    let service = service(temp, backend.clone(), Arc::default()).await;
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();
    let source = Arc::new(BusySource::default());
    for executable in running {
        source.start(executable);
    }
    service.start_automation(source.clone()).await.unwrap();
    let_watcher_poll(4).await;
    (service, source, id)
}

#[tokio::test(start_paused = true)]
async fn restoring_during_a_game_leaves_it_alone_until_it_starts_again() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = watching(&temp, &backend, &["game.exe"]).await;
    let applied = format!("apply:{id}");
    assert_eq!(backend.count(&applied), 1);

    service.restore_desktop().await.unwrap();
    let_watcher_poll(6).await;
    assert!(!service.get_status().await.automation_paused);
    assert!(service.get_status().await.active_profile_ids.is_empty());
    assert_eq!(backend.count(&applied), 1);

    source.stop("game.exe");
    let_watcher_poll(4).await;
    source.start("game.exe");
    let_watcher_poll(4).await;
    assert_eq!(backend.count(&applied), 2);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn restoring_during_a_game_does_not_hold_back_other_games() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, _) = watching(&temp, &backend, &["game.exe"]).await;
    let other = Uuid::new_v4();
    service
        .save_profile(profile(other, "other.exe"))
        .await
        .unwrap();

    service.restore_desktop().await.unwrap();
    source.start("other.exe");
    let_watcher_poll(4).await;

    assert_eq!(
        service.get_status().await.active_profile_ids,
        BTreeSet::from([other])
    );
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn ending_a_test_early_is_not_undone_by_the_running_game() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = watching(&temp, &backend, &[]).await;
    service.test_profile(id).await.unwrap();
    source.start("game.exe");
    let_watcher_poll(4).await;

    service.restore_desktop().await.unwrap();
    let_watcher_poll(6).await;

    assert!(!service.get_status().await.automation_paused);
    assert_eq!(backend.count(&format!("apply:{id}")), 1);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_game_started_during_a_display_test_switches_when_the_test_ends() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = watching(&temp, &backend, &[]).await;
    service.test_profile(id).await.unwrap();
    source.start("game.exe");
    let_watcher_poll(4).await;
    assert_eq!(backend.count(&format!("apply:{id}")), 1);

    service.revert_test().await.unwrap();
    let_watcher_poll(4).await;

    assert_eq!(backend.count(&format!("apply:{id}")), 2);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_display_test_does_not_switch_back_a_game_the_user_restored() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, _source, id) = watching(&temp, &backend, &["game.exe"]).await;
    service.restore_desktop().await.unwrap();
    let_watcher_poll(4).await;

    service.test_profile(id).await.unwrap();
    service.revert_test().await.unwrap();
    let_watcher_poll(6).await;

    // Once by automation, once by the test.
    assert_eq!(backend.count(&format!("apply:{id}")), 2);
    assert!(service.get_status().await.active_profile_ids.is_empty());
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn automation_works_again_after_a_failed_restore_is_retried() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = watching(&temp, &backend, &["game.exe"]).await;
    backend.fail_restore();
    source.stop("game.exe");
    let_watcher_poll(4).await;
    assert!(service.get_status().await.automation_paused);

    backend.allow_restore();
    service.restore_desktop().await.unwrap();
    source.start("game.exe");
    let_watcher_poll(4).await;

    assert_eq!(
        service.get_status().await.active_profile_ids,
        BTreeSet::from([id])
    );
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn automation_keeps_going_after_the_process_list_fails() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let events = Arc::new(RecordingEvents::default());
    let service = service(&temp, backend.clone(), events.clone()).await;
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();
    let source = Arc::new(BusySource::default());
    let reports = || {
        let failed = |event: &AppEvent| matches!(event, AppEvent::Critical(error) if error.code() == "process_list_failed");
        events.events().iter().filter(|event| failed(event)).count()
    };
    service.start_automation(source.clone()).await.unwrap();

    source.failing.store(true, Ordering::Release);
    let_watcher_poll(2).await;
    assert_eq!(reports(), 0, "one hiccup is not worth an alarm");
    let_watcher_poll(20).await;
    assert_eq!(reports(), 1, "a lasting failure is reported once");
    assert!(!service.get_status().await.automation_paused);

    source.failing.store(false, Ordering::Release);
    source.start("game.exe");
    let_watcher_poll(4).await;
    assert_eq!(
        service.get_status().await.active_profile_ids,
        BTreeSet::from([id])
    );
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn other_profiles_stay_editable_while_a_game_is_running() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let service = service(&temp, backend.clone(), Arc::default()).await;
    let playing = Uuid::new_v4();
    let other = Uuid::new_v4();
    let unwanted = Uuid::new_v4();
    let mut other_profile = profile(other, "wrong-name.exe");
    for saved in [
        profile(playing, "game.exe"),
        other_profile.clone(),
        profile(unwanted, "unwanted.exe"),
    ] {
        service.save_profile(saved).await.unwrap();
    }
    let source = Arc::new(BusySource::default());
    source.start("game.exe");
    service.start_automation(source.clone()).await.unwrap();
    let_watcher_poll(4).await;

    assert_eq!(
        service
            .save_profile(profile(playing, "renamed.exe"))
            .await
            .unwrap_err()
            .code(),
        "profile_in_use"
    );
    assert_eq!(
        service.delete_profile(playing).await.unwrap_err().code(),
        "profile_in_use"
    );
    other_profile.game.executable_matchers[0].executable_name = "other.exe".into();
    service.save_profile(other_profile).await.unwrap();
    service.delete_profile(unwanted).await.unwrap();

    let_watcher_poll(4).await;
    assert_eq!(backend.count(&format!("apply:{playing}")), 1);
    source.start("other.exe");
    let_watcher_poll(4).await;
    assert_eq!(
        service.get_status().await.active_profile_ids,
        BTreeSet::from([playing, other])
    );

    source.stop("other.exe");
    source.stop("game.exe");
    let_watcher_poll(4).await;
    assert!(service.get_status().await.active_profile_ids.is_empty());
    assert_eq!(backend.count("restore:Desktop before Stretched X"), 2);
    service.shutdown().await.unwrap();
}

async fn service_with_pending_recovery(
    temp: &TempDir,
    backend: FakeBackend,
    events: Arc<RecordingEvents>,
) -> AppService {
    RecoveryJournal::new(AppPaths::in_directory(temp.path()).recovery_path())
        .write(&snapshot("Before the crash"))
        .unwrap();
    service(temp, backend, events).await
}

#[tokio::test]
async fn a_desktop_left_changed_by_a_crash_is_restored_at_startup() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let events = Arc::new(RecordingEvents::default());
    let service = service_with_pending_recovery(&temp, backend.clone(), events.clone()).await;

    service.recover_at_startup().await;

    assert_eq!(backend.calls(), vec!["restore:Before the crash"]);
    let status = service.get_status().await;
    assert_eq!(status.recovery, RecoveryState::None);
    assert!(!status.automation_paused);
    assert!(events.events().contains(&AppEvent::DesktopRecovered));
}

#[tokio::test]
async fn a_failed_startup_recovery_stays_pending_and_is_reported() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    backend.fail_restore();
    let events = Arc::new(RecordingEvents::default());
    let service = service_with_pending_recovery(&temp, backend, events.clone()).await;

    service.recover_at_startup().await;

    let status = service.get_status().await;
    assert!(matches!(status.recovery, RecoveryState::Pending { .. }));
    assert!(status.automation_paused);
    assert!(!events.events().contains(&AppEvent::DesktopRecovered));
    assert!(events.events().iter().any(
        |event| matches!(event, AppEvent::Critical(error) if error.code() == "fake_restore_failed")
    ));
}

#[tokio::test]
async fn a_clean_startup_does_not_touch_the_display() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let events = Arc::new(RecordingEvents::default());
    let service = service(&temp, backend.clone(), events.clone()).await;

    service.recover_at_startup().await;

    assert!(backend.calls().is_empty());
    assert!(!events.events().contains(&AppEvent::DesktopRecovered));
}

/// Prepares launch options and never switches the screen, like Gamescope.
fn launch_only() -> FakeBackend {
    let mut capabilities = BackendCapabilities::all();
    capabilities.physical_switching = false;
    capabilities.snapshot_restoration = false;
    FakeBackend {
        capabilities: Some(capabilities),
        ..FakeBackend::default()
    }
}

#[tokio::test]
async fn closing_the_window_only_hides_it_when_there_is_background_work() {
    let temp = TempDir::new().unwrap();
    let switching = service(&temp, FakeBackend::default(), Arc::default()).await;
    assert!(switching.runs_in_background());
    assert!(switching.close_to_tray());

    let temp = TempDir::new().unwrap();
    let gamescope = service(&temp, launch_only(), Arc::default()).await;
    assert!(gamescope.get_settings().await.close_to_tray);
    assert!(!gamescope.runs_in_background());
    assert!(!gamescope.close_to_tray());
}

#[tokio::test]
async fn starting_minimised_is_asked_for_or_a_setting() {
    let minimised = AppSettings {
        start_minimised: true,
        ..AppSettings::default()
    };
    let temp = TempDir::new().unwrap();
    let switching = service(&temp, FakeBackend::default(), Arc::default()).await;
    assert!(!switching.starts_minimised(false).await);
    assert!(switching.starts_minimised(true).await);

    switching.save_settings(minimised.clone()).await.unwrap();
    assert!(switching.starts_minimised(false).await);
    assert!(switching.starts_minimised(true).await);

    // Without a tray nobody could get to the window.
    let temp = TempDir::new().unwrap();
    let gamescope = service(&temp, launch_only(), Arc::default()).await;
    gamescope.save_settings(minimised).await.unwrap();
    assert!(!gamescope.starts_minimised(false).await);
    assert!(!gamescope.starts_minimised(true).await);
}

#[tokio::test]
async fn settings_round_trip_with_safe_opt_in_defaults() {
    let temp = TempDir::new().unwrap();
    let service = service(&temp, FakeBackend::default(), Arc::default()).await;

    assert_eq!(service.get_settings().await, AppSettings::default());
    assert!(!service.get_settings().await.start_with_os);

    let settings = AppSettings {
        schema_version: SCHEMA_VERSION,
        start_with_os: true,
        start_minimised: true,
        close_to_tray: false,
        watcher_poll_interval_ms: 750,
        switch_desktop: true,
        switch_plasma: false,
        run_unseen: true,
        look_for_updates: true,
        prereleases: true,
        show_on_discord: true,
        ignored_programs: vec!["tool.exe".into()],
        restore_shortcut: Some(stretchedx_lib::settings::RestoreShortcut::CtrlAltR),
        user_pause: None,
    };
    service.save_settings(settings.clone()).await.unwrap();
    assert_eq!(service.get_settings().await, settings);
}

#[tokio::test(start_paused = true)]
async fn a_failed_restore_is_part_of_the_status_until_one_works() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, _) = watching(&temp, &backend, &["game.exe"]).await;
    assert!(!service.get_status().await.restore_failed);

    backend.fail_restore();
    source.stop("game.exe");
    let_watcher_poll(4).await;
    assert!(service.get_status().await.restore_failed);

    backend.allow_restore();
    service.restore_desktop().await.unwrap();
    assert!(!service.get_status().await.restore_failed);
}

#[tokio::test]
async fn a_change_that_could_not_be_undone_counts_as_a_failed_restore() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let service = service(&temp, backend.clone(), Arc::default()).await;
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();
    backend.fail_apply.store(true, Ordering::Release);
    backend.fail_restore();

    service.test_profile(id).await.unwrap_err();

    assert!(service.get_status().await.restore_failed);
}

#[tokio::test(start_paused = true)]
async fn an_edit_never_switches_a_game_that_is_already_running() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    backend.fail_apply.store(true, Ordering::Release);
    let (service, source, id) = watching(&temp, &backend, &["game.exe", "tool.exe"]).await;
    backend.fail_apply.store(false, Ordering::Release);
    let applied = format!("apply:{id}");
    assert_eq!(backend.count(&applied), 1);

    let mut edited = profile(id, "game.exe");
    edited.display_settings.refresh_rate_millihertz = None;
    service.save_profile(edited.clone()).await.unwrap();
    let_watcher_poll(4).await;
    assert_eq!(backend.count(&applied), 1);

    edited.game.executable_matchers.push(ExecutableMatcher {
        executable_name: "tool.exe".into(),
    });
    service.save_profile(edited).await.unwrap();
    let_watcher_poll(4).await;
    assert_eq!(backend.count(&applied), 1);
    drop(source);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn an_edited_game_switches_the_next_time_it_starts() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = watching(&temp, &backend, &["other.exe"]).await;
    let applied = format!("apply:{id}");

    service
        .save_profile(profile(id, "other.exe"))
        .await
        .unwrap();
    let_watcher_poll(4).await;
    assert_eq!(backend.count(&applied), 0);

    source.stop("other.exe");
    let_watcher_poll(4).await;
    source.start("other.exe");
    let_watcher_poll(4).await;
    assert_eq!(backend.count(&applied), 1);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_game_started_right_after_an_edit_still_switches() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = watching(&temp, &backend, &[]).await;

    let mut edited = profile(id, "game.exe");
    edited.display_settings.refresh_rate_millihertz = None;
    service.save_profile(edited).await.unwrap();
    source.start("game.exe");
    let_watcher_poll(4).await;

    assert_eq!(backend.count(&format!("apply:{id}")), 1);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_game_added_while_it_runs_still_switches_at_once() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, _source, _) = watching(&temp, &backend, &["other.exe"]).await;
    let added = Uuid::new_v4();

    service
        .save_profile(profile(added, "other.exe"))
        .await
        .unwrap();
    let_watcher_poll(4).await;

    assert_eq!(backend.count(&format!("apply:{added}")), 1);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_damaged_recovery_file_can_be_left_behind() {
    let temp = TempDir::new().unwrap();
    let journal = temp.path().join("recovery.json");
    std::fs::write(&journal, "{ damaged").unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = watching(&temp, &backend, &[]).await;
    assert!(service.get_status().await.automation_paused);

    service.forget_saved_desktop().await.unwrap();

    assert!(!journal.exists());
    let copies = std::fs::read_dir(temp.path())
        .unwrap()
        .filter(|entry| {
            std::fs::read_to_string(entry.as_ref().unwrap().path())
                .is_ok_and(|contents| contents == "{ damaged")
        })
        .count();
    assert_eq!(copies, 1);
    assert_eq!(service.get_status().await.recovery, RecoveryState::None);
    source.start("game.exe");
    let_watcher_poll(4).await;
    assert_eq!(backend.count(&format!("apply:{id}")), 1);
    service.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_readable_saved_desktop_is_never_forgotten() {
    let temp = TempDir::new().unwrap();
    let journal = RecoveryJournal::new(temp.path().join("recovery.json"));
    let backend = FakeBackend::default();
    journal
        .write(&snapshot("Desktop before Stretched X"))
        .unwrap();
    let service = service(&temp, backend.clone(), Arc::default()).await;

    let error = service.forget_saved_desktop().await.unwrap_err();

    assert_eq!(error.code(), "nothing_to_forget");
    assert!(journal.load().unwrap().is_some());

    // Trying again may help after any other failure.
    backend.fail_restore();
    service.restore_desktop().await.unwrap_err();
    let error = service.forget_saved_desktop().await.unwrap_err();
    assert_eq!(error.code(), "nothing_to_forget");
    assert!(journal.load().unwrap().is_some());
}

/// Every file beside the recovery file that holds the same.
fn copies_of(saved: &str, folder: &TempDir) -> usize {
    let files = fs::read_dir(folder.path()).unwrap();
    files
        .filter(|file| {
            fs::read_to_string(file.as_ref().unwrap().path()).is_ok_and(|text| text == saved)
        })
        .count()
}

#[tokio::test(start_paused = true)]
async fn a_desktop_that_fits_other_monitors_can_be_left_behind() {
    let temp = TempDir::new().unwrap();
    let journal = temp.path().join("recovery.json");
    let backend = FakeBackend::default();
    RecoveryJournal::new(&journal)
        .write(&snapshot("Docked"))
        .unwrap();
    let saved = fs::read_to_string(&journal).unwrap();
    backend.change_monitors(true);
    let (service, source, id) = watching(&temp, &backend, &[]).await;
    service.recover_at_startup().await;
    assert!(service.get_status().await.restore_failed);

    service.forget_saved_desktop().await.unwrap();

    assert!(!journal.exists());
    assert_eq!(copies_of(&saved, &temp), 1);
    let status = service.get_status().await;
    assert_eq!(status.recovery, RecoveryState::None);
    assert!(!status.restore_failed && !status.does_not_fit);
    source.start("game.exe");
    let_watcher_poll(4).await;
    assert_eq!(backend.count(&format!("apply:{id}")), 1);
    backend.change_monitors(false);
    service.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_tested_profile_can_be_left_on_when_the_monitors_changed() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let id = Uuid::new_v4();
    let service = service(&temp, backend.clone(), Arc::default()).await;
    service.save_profile(profile(id, "game.exe")).await.unwrap();
    service.test_profile(id).await.unwrap();
    backend.change_monitors(true);
    service.restore_desktop().await.unwrap_err();

    service.forget_saved_desktop().await.unwrap();

    assert!(service.get_status().await.active_profile_ids.is_empty());
    // Nothing is left of it, so it can be tested again.
    service.test_profile(id).await.unwrap();
}

#[tokio::test]
async fn changed_monitors_do_not_keep_the_app_from_quitting() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let id = Uuid::new_v4();
    let service = service(&temp, backend.clone(), Arc::default()).await;
    service.save_profile(profile(id, "game.exe")).await.unwrap();
    service.test_profile(id).await.unwrap();
    backend.change_monitors(true);

    service.shutdown().await.unwrap();

    assert!(service.shutdown_complete());
    // The next start tries again, perhaps with the old monitors.
    let journal = RecoveryJournal::new(temp.path().join("recovery.json"));
    assert!(journal.load().unwrap().is_some());

    let service = AppService::new(
        AppPaths::in_directory(temp.path()),
        Arc::new(backend.clone()),
        BackendDescriptor::test("Fake display backend"),
        Arc::new(RecordingEvents::default()),
    )
    .await
    .unwrap();
    service.recover_at_startup().await;
    service.shutdown().await.unwrap();
    assert!(journal.load().unwrap().is_some());
}

/// Links to itself, so it is there and cannot be opened.
#[cfg(unix)]
fn lock(path: &std::path::Path) {
    std::os::unix::fs::symlink(path, path).unwrap();
}

#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn files_that_cannot_be_opened_are_left_alone() {
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::in_directory(temp.path());
    lock(paths.profiles_path());
    lock(paths.settings_path());

    let service = service(&temp, FakeBackend::default(), Arc::default()).await;

    assert!(paths.profiles_path().is_symlink());
    assert!(paths.settings_path().is_symlink());
    let status = service.get_status().await;
    let codes: Vec<_> = status.startup_errors.iter().map(AppError::code).collect();
    assert_eq!(
        codes,
        ["read_profile_document_failed", "read_settings_failed"]
    );
    // Nor is the list replaced later by one with a single game.
    let game = profile(Uuid::new_v4(), "game.exe");
    service.save_profile(game).await.unwrap_err();
    assert!(paths.profiles_path().is_symlink());
}

#[cfg(unix)]
#[tokio::test]
async fn a_file_that_is_busy_for_a_moment_is_read_after_all() {
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::in_directory(temp.path());
    let ready = temp.path().join("ready.json");
    let game = profile(Uuid::new_v4(), "game.exe");
    let config = AppConfigV1::new(vec![game]);
    ProfileStore::new(&ready).save(&config).unwrap();
    lock(paths.profiles_path());
    let busy = paths.profiles_path().to_owned();
    let freed = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        fs::rename(ready, busy).unwrap();
    });

    let service = service(&temp, FakeBackend::default(), Arc::default()).await;

    freed.join().unwrap();
    assert!(service.get_status().await.startup_errors.is_empty());
    assert_eq!(service.list_profiles().await.unwrap(), config.profiles);
}

#[tokio::test]
async fn an_unreadable_recovery_file_does_not_keep_the_app_from_quitting() {
    let temp = TempDir::new().unwrap();
    std::fs::write(temp.path().join("recovery.json"), "{ damaged").unwrap();
    let service = service(&temp, FakeBackend::default(), Arc::default()).await;

    service.shutdown().await.unwrap();

    assert!(service.shutdown_complete());
    assert!(temp.path().join("recovery.json").exists());
}

/// Launch options first, and `monitor` for someone who would rather have that switched.
async fn with_a_choice(
    temp: &TempDir,
    monitor: &FakeBackend,
    settings: AppSettings,
    events: Arc<RecordingEvents>,
) -> AppService {
    let paths = AppPaths::in_directory(temp.path());
    SettingsStore::new(paths.settings_path())
        .save(&settings)
        .unwrap();
    let backend = FakeBackend {
        saves_as: Some("never saves"),
        alternative: Some(Box::new(monitor.clone())),
        ..launch_only()
    };
    support::service_on(paths, backend, events).await.unwrap()
}

fn switching(on: bool) -> AppSettings {
    AppSettings {
        switch_desktop: on,
        ..AppSettings::default()
    }
}

#[tokio::test(start_paused = true)]
async fn choosing_to_switch_the_monitor_counts_at_once() {
    let temp = TempDir::new().unwrap();
    let monitor = FakeBackend::default();
    let service = with_a_choice(&temp, &monitor, switching(false), Arc::default()).await;
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();
    let source = Arc::new(BusySource::default());
    source.start("game.exe");
    service.start_automation(source.clone()).await.unwrap();
    let_watcher_poll(4).await;
    // Nothing looks for programs while there is nothing to do about them.
    assert_eq!(source.polls.load(Ordering::Acquire), 0);
    assert!(service.get_status().await.launch_only());

    service.save_settings(switching(true)).await.unwrap();
    assert!(!service.get_status().await.launch_only());
    let_watcher_poll(4).await;
    // It would be a surprise in the middle of a game.
    assert_eq!(monitor.calls(), [""; 0]);
    source.stop("game.exe");
    let_watcher_poll(4).await;
    source.start("game.exe");
    let_watcher_poll(4).await;
    assert_eq!(monitor.count(&format!("apply:{id}")), 1);

    // What is changed now has to be put back first.
    let refused = service.save_settings(switching(false)).await.unwrap_err();
    assert_eq!(refused.code(), "display_change_active");
    assert!(service.get_settings().await.switch_desktop);
    source.stop("game.exe");
    let_watcher_poll(4).await;
    assert_eq!(monitor.count("restore:Desktop before Stretched X"), 1);

    service.save_settings(switching(false)).await.unwrap();
    assert!(service.get_status().await.launch_only());
    let polls = source.polls.load(Ordering::Acquire);
    let_watcher_poll(4).await;
    assert_eq!(source.polls.load(Ordering::Acquire), polls);
}

#[tokio::test]
async fn a_game_prepared_for_gamescope_can_be_set_up_again_one_choice_at_a_time() {
    let temp = TempDir::new().unwrap();
    let monitor = FakeBackend {
        capabilities: Some(BackendCapabilities {
            scaling_fit: false,
            ..BackendCapabilities::all()
        }),
        ..FakeBackend::default()
    };
    let service = with_a_choice(&temp, &monitor, switching(false), Arc::default()).await;
    let mut game = profile(Uuid::new_v4(), "RustClient");
    let programs = std::mem::take(&mut game.game.executable_matchers);
    game.target_display_id.clear();
    game.display_settings.scaling_mode = ScalingMode::Fit;
    game.enabled = false;
    service.save_profile(game.clone()).await.unwrap();
    service.save_settings(switching(true)).await.unwrap();

    // Every choice saves itself, whichever comes first.
    game.game.executable_matchers = programs;
    game.enabled = true;
    service.save_profile(game.clone()).await.unwrap();
    // The screen is left alone until nothing is missing.
    let refused = service.test_profile(game.id).await.unwrap_err();
    assert_eq!(refused.code(), "invalid_target_display");
    game.target_display_id = "display-1".into();
    service.save_profile(game.clone()).await.unwrap();
    let refused = service.test_profile(game.id).await.unwrap_err();
    assert_eq!(refused.code(), "unsupported_scaling");
    assert_eq!(monitor.calls(), [""; 0]);
    game.display_settings.scaling_mode = ScalingMode::Stretch;
    service.save_profile(game.clone()).await.unwrap();

    service.test_profile(game.id).await.unwrap();
    assert_eq!(monitor.count(&format!("apply:{}", game.id)), 1);
    service.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_game_that_makes_no_sense_anywhere_is_not_saved() {
    let temp = TempDir::new().unwrap();
    let service = service(&temp, FakeBackend::default(), Arc::default()).await;
    let mut game = profile(Uuid::new_v4(), "game.exe");
    game.display_settings.game_resolution.width = 0;

    let refused = service.save_profile(game).await.unwrap_err();

    assert_eq!(refused.code(), "invalid_resolution");
    assert_eq!(service.list_profiles().await.unwrap(), []);
}

#[tokio::test]
async fn a_desktop_changed_by_a_test_keeps_the_way_it_was_changed() {
    let temp = TempDir::new().unwrap();
    let monitor = FakeBackend::default();
    let service = with_a_choice(&temp, &monitor, switching(true), Arc::default()).await;
    let id = Uuid::new_v4();
    service.save_profile(profile(id, "game.exe")).await.unwrap();
    service.test_profile(id).await.unwrap();

    let refused = service.save_settings(switching(false)).await.unwrap_err();
    assert_eq!(refused.code(), "display_change_active");

    service.restore_desktop().await.unwrap();
    service.save_settings(switching(false)).await.unwrap();
}

#[tokio::test]
async fn a_desktop_left_changed_comes_back_whatever_was_chosen_since() {
    let temp = TempDir::new().unwrap();
    let journal = RecoveryJournal::new(temp.path().join("recovery.json"));
    journal.write(&support::snapshot("Desktop")).unwrap();
    let monitor = FakeBackend::default();
    let events = Arc::new(RecordingEvents::default());
    let service = with_a_choice(&temp, &monitor, switching(false), events.clone()).await;

    service.recover_at_startup().await;

    assert_eq!(monitor.calls(), ["restore:Desktop"]);
    assert_eq!(journal.load().unwrap(), None);
    assert!(events.events().contains(&AppEvent::DesktopRecovered));
    assert!(service.get_status().await.launch_only());
}

#[tokio::test]
async fn a_start_at_sign_in_ends_when_there_is_nothing_to_watch_or_put_back() {
    let unneeded = async |on: bool, monitor: FakeBackend, left_changed: bool| {
        let temp = TempDir::new().unwrap();
        let journal = RecoveryJournal::new(temp.path().join("recovery.json"));
        if left_changed {
            journal.write(&support::snapshot("Desktop")).unwrap();
        }
        let service = with_a_choice(&temp, &monitor, switching(on), Arc::default()).await;
        service.is_not_needed_unseen().await
    };
    assert!(!unneeded(true, FakeBackend::default(), false).await);
    assert!(!unneeded(true, FakeBackend::default(), true).await);
    assert!(unneeded(false, FakeBackend::default(), false).await);

    let monitor = FakeBackend::default();
    assert!(unneeded(false, monitor.clone(), true).await);
    assert_eq!(monitor.calls(), ["restore:Desktop"]);

    // Someone has to be told.
    let monitor = FakeBackend::default();
    monitor.fail_restore();
    assert!(!unneeded(false, monitor, true).await);
}

#[tokio::test(start_paused = true)]
async fn leaving_a_game_that_counts_in_front_brings_the_desktop_back_and_unlocks_its_settings() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = watching(&temp, &backend, &[]).await;
    let mut game = profile(id, "game.exe");
    game.automation_rules.only_in_front = true;
    service.save_profile(game.clone()).await.unwrap();
    let applied = format!("apply:{id}");

    source.go_to("explorer.exe");
    source.start("game.exe");
    let_watcher_poll(6).await;
    assert_eq!(backend.count(&applied), 0);

    source.go_to("game.exe");
    let_watcher_poll(4).await;
    assert_eq!(backend.count(&applied), 1);
    assert_eq!(
        service.save_profile(game.clone()).await.unwrap_err().code(),
        "profile_in_use"
    );

    source.go_to("explorer.exe");
    let_watcher_poll(4).await;
    let status = service.get_status().await;
    assert!(status.active_profile_ids.is_empty());
    assert_eq!(status.recovery, RecoveryState::None);
    assert_eq!(backend.count("restore:Desktop before Stretched X"), 1);

    // What is changed meanwhile counts when it comes back.
    game.display_settings.refresh_rate_millihertz = Some(60_000);
    service.save_profile(game).await.unwrap();
    source.go_to("game.exe");
    let_watcher_poll(4).await;
    let applied = backend.applied.lock().unwrap().clone();
    let rates: Vec<_> = applied
        .iter()
        .map(|now| now.refresh_rate_millihertz)
        .collect();
    assert_eq!(rates, [Some(240_000), Some(60_000)]);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_program_ignored_in_the_settings_leaves_the_screen_as_it_is() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = watching(&temp, &backend, &["tool.exe"]).await;
    let mut game = profile(id, "game.exe");
    game.automation_rules.only_in_front = true;
    service.save_profile(game).await.unwrap();
    let mut settings = service.get_settings().await;
    settings.ignored_programs = vec!["tool.exe".into()];
    service.save_settings(settings.clone()).await.unwrap();
    let restored = "restore:Desktop before Stretched X";

    source.go_to("game.exe");
    source.start("game.exe");
    let_watcher_poll(6).await;
    source.go_to("tool.exe");
    let_watcher_poll(20).await;
    assert_eq!(backend.count(&format!("apply:{id}")), 1);
    assert_eq!(backend.count(restored), 0);

    // It counts again as soon as it is off the list.
    settings.ignored_programs.clear();
    service.save_settings(settings).await.unwrap();
    let_watcher_poll(4).await;
    assert_eq!(backend.count(restored), 1);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_game_that_waits_keeps_its_settings_until_another_window_stays_in_front() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = watching(&temp, &backend, &[]).await;
    let mut game = profile(id, "game.exe");
    game.automation_rules.only_in_front = true;
    game.automation_rules.wait_before_switching = true;
    service.save_profile(game).await.unwrap();
    let applied = format!("apply:{id}");
    let restored = "restore:Desktop before Stretched X";

    source.go_to("game.exe");
    source.start("game.exe");
    let_watcher_poll(6).await;
    assert_eq!(backend.count(&applied), 1);

    source.go_to("explorer.exe");
    let_watcher_poll(4).await;
    source.go_to("game.exe");
    let_watcher_poll(20).await;
    assert_eq!(backend.count(restored), 0);

    // Nothing else changes, and the desktop still comes back once the wait is over.
    source.go_to("explorer.exe");
    let_watcher_poll(4).await;
    assert_eq!(backend.count(restored), 0);
    let_watcher_poll(20).await;
    assert_eq!(backend.count(restored), 1);
    assert!(service.get_status().await.active_profile_ids.is_empty());

    source.go_to("game.exe");
    let_watcher_poll(4).await;
    assert_eq!(backend.count(&applied), 1);
    let_watcher_poll(20).await;
    assert_eq!(backend.count(&applied), 2);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn pausing_puts_the_desktop_back_and_resuming_includes_running_games() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, _, id) = watching(&temp, &backend, &["game.exe"]).await;
    let before = service.list_profiles().await.unwrap();
    let mut stale = service.get_settings().await;
    service.set_pause(Some(Pause::Indefinite)).await.unwrap();
    stale.start_minimised = true;
    service.save_settings(stale).await.unwrap();
    let_watcher_poll(5).await;
    let paused = service.get_status().await;
    assert_eq!(paused.user_pause, Some(Pause::Indefinite));
    assert!(paused.active_profile_ids.is_empty());
    assert_eq!(paused.recovery, RecoveryState::None);
    assert_eq!(backend.count("restore:Desktop before Stretched X"), 1);
    let saved = SettingsStore::new(temp.path().join("settings.json"))
        .load()
        .unwrap();
    assert!(saved.start_minimised);
    assert_eq!(saved.user_pause, Some(Pause::Indefinite));
    service.set_pause(None).await.unwrap();
    let_watcher_poll(4).await;
    assert_eq!(backend.count(&format!("apply:{id}")), 2);
    assert_eq!(service.list_profiles().await.unwrap(), before);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn resuming_never_bypasses_a_failed_restore() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, _) = watching(&temp, &backend, &["game.exe"]).await;
    backend.fail_restore();
    assert!(service.set_pause(Some(Pause::Indefinite)).await.is_err());
    service.set_pause(None).await.unwrap();
    source.stop("game.exe");
    let_watcher_poll(5).await;
    let status = service.get_status().await;
    assert!(status.automation_paused && status.restore_failed);
    assert!(temp.path().join("recovery.json").exists());
    backend.allow_restore();
    service.restore_desktop().await.unwrap();
    assert!(!service.get_status().await.automation_paused);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn pausing_ends_a_test_and_stays_in_effect_after_a_restart() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (app, _, id) = watching(&temp, &backend, &[]).await;
    app.test_profile(id).await.unwrap();
    app.set_pause(Some(Pause::Indefinite)).await.unwrap();
    assert!(app.get_status().await.test_seconds_remaining.is_none());
    assert!(!temp.path().join("recovery.json").exists());
    app.shutdown().await.unwrap();

    let app = service(&temp, backend, Arc::default()).await;
    let source = Arc::new(CountingSource(AtomicUsize::new(0)));
    app.start_automation(source.clone()).await.unwrap();
    let_watcher_poll(5).await;
    assert_eq!(source.0.load(Ordering::Acquire), 0);
    app.set_pause(None).await.unwrap();
    let_watcher_poll(4).await;
    assert!(source.0.load(Ordering::Acquire) > 0);
    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_timed_pause_expires_without_a_window_or_a_settings_change() {
    let temp = TempDir::new().unwrap();
    let app = service(&temp, FakeBackend::default(), Arc::default()).await;
    let source = Arc::new(CountingSource(AtomicUsize::new(0)));
    let until = chrono::Utc::now() + chrono::Duration::milliseconds(100);
    app.set_pause(Some(Pause::Until(until))).await.unwrap();
    app.start_automation(source.clone()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while app.get_status().await.user_pause.is_some() || source.0.load(Ordering::Acquire) == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    app.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn resuming_does_not_reapply_a_mode_the_player_explicitly_restored() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = watching(&temp, &backend, &["game.exe"]).await;
    service.restore_desktop().await.unwrap();
    service.set_pause(Some(Pause::Indefinite)).await.unwrap();
    service.set_pause(None).await.unwrap();
    let_watcher_poll(5).await;
    assert_eq!(backend.count(&format!("apply:{id}")), 1);
    source.stop("game.exe");
    let_watcher_poll(4).await;
    source.start("game.exe");
    let_watcher_poll(4).await;
    assert_eq!(backend.count(&format!("apply:{id}")), 2);
    service.shutdown().await.unwrap();
}

async fn ready_to_launch(
    temp: &TempDir,
    backend: &FakeBackend,
) -> (AppService, Arc<BusySource>, Uuid) {
    let (service, source, id) = watching(temp, backend, &[]).await;
    let mut game = profile(id, "game.exe");
    game.automation_rules.switch_before_launching = true;
    service.save_profile(game).await.unwrap();
    (service, source, id)
}

#[tokio::test(start_paused = true)]
async fn a_prepared_launch_waits_for_the_game_then_restores_once() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend {
        required_journal: Some(temp.path().join("recovery.json")),
        ..Default::default()
    };
    let (service, source, id) = ready_to_launch(&temp, &backend).await;
    let request = service
        .prepare_launch(id, Default::default())
        .await
        .unwrap();
    assert!(temp.path().join("recovery.json").exists());
    assert_eq!(backend.calls(), ["snapshot", &format!("apply:{id}")]);
    assert_eq!(
        request
            .dispatch(|request| {
                assert!(matches!(request, stretchedx_lib::launch::Request::Steam(_)));
                assert_eq!(backend.applied.lock().unwrap().len(), 1);
                Ok(())
            })
            .unwrap(),
        Some(())
    );
    assert!(
        service
            .prepare_launch(id, Default::default())
            .await
            .is_err()
    );
    assert!(service.delete_profile(id).await.is_err());
    source.start("launcher.exe");
    let_watcher_poll(5).await;
    source.stop("launcher.exe");
    let_watcher_poll(5).await;
    assert_eq!(service.get_status().await.pending_launch, Some(id));
    source.start("game.exe");
    let_watcher_poll(5).await;
    assert_eq!(service.get_status().await.pending_launch, None);
    let_watcher_poll(125).await;
    assert_eq!(backend.calls().len(), 2);
    source.stop("game.exe");
    let_watcher_poll(5).await;
    assert_eq!(backend.calls().len(), 3);
    assert!(!temp.path().join("recovery.json").exists());
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn cancel_prevents_dispatch_and_a_late_start_switches_normally() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = ready_to_launch(&temp, &backend).await;
    let request = service
        .prepare_launch(id, Default::default())
        .await
        .unwrap();
    request.cancel();
    assert!(
        request
            .dispatch::<()>(|_| panic!("cancelled"))
            .unwrap()
            .is_none()
    );
    let_watcher_poll(2).await;
    assert!(!temp.path().join("recovery.json").exists());
    source.start("game.exe");
    let_watcher_poll(5).await;
    assert_eq!(backend.count(&format!("apply:{id}")), 2);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn timeout_runs_even_when_polls_fail_and_a_late_game_still_switches() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = ready_to_launch(&temp, &backend).await;
    let mut game = service.list_profiles().await.unwrap().remove(0);
    game.automation_rules.restore_on_final_process_exit = false;
    service.save_profile(game).await.unwrap();
    service
        .prepare_launch(id, Default::default())
        .await
        .unwrap()
        .dispatch(|_| Ok(()))
        .unwrap();
    source.failing.store(true, Ordering::Release);
    let_watcher_poll(119).await;
    assert_eq!(service.get_status().await.pending_launch, Some(id));
    let_watcher_poll(1).await;
    assert!(!temp.path().join("recovery.json").exists());
    source.failing.store(false, Ordering::Release);
    source.start("game.exe");
    let_watcher_poll(5).await;
    assert_eq!(backend.count(&format!("apply:{id}")), 2);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_background_game_waits_for_focus_then_follows_normal_window_rules() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = ready_to_launch(&temp, &backend).await;
    let mut game = service.list_profiles().await.unwrap().remove(0);
    game.automation_rules.only_in_front = true;
    service.save_profile(game).await.unwrap();
    service
        .prepare_launch(id, Default::default())
        .await
        .unwrap()
        .dispatch(|_| Ok(()))
        .unwrap();
    source.go_to("other");
    source.start("game.exe");
    let_watcher_poll(6).await;
    assert_eq!(service.get_status().await.pending_launch, Some(id));
    source.go_to("game.exe");
    let_watcher_poll(6).await;
    assert_eq!(service.get_status().await.pending_launch, None);
    assert_eq!(backend.calls().len(), 2);
    source.go_to("other");
    let_watcher_poll(6).await;
    assert_eq!(backend.calls().len(), 3);
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_failed_launch_restore_blocks_switching_until_startup_recovery() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (first, _, id) = ready_to_launch(&temp, &backend).await;
    let request = first.prepare_launch(id, Default::default()).await.unwrap();
    backend.fail_restore();
    request.cancel();
    let_watcher_poll(2).await;
    assert!(first.get_status().await.restore_failed);
    assert!(first.prepare_launch(id, Default::default()).await.is_err());
    drop(first);
    backend.allow_restore();
    let next = service(&temp, backend.clone(), Arc::default()).await;
    next.start_automation(Arc::new(BusySource::default()))
        .await
        .unwrap();
    assert!(next.prepare_launch(id, Default::default()).await.is_err());
    next.recover_at_startup().await;
    assert!(!temp.path().join("recovery.json").exists());
    next.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn failed_cancellation_stops_other_games_from_overwriting_the_journal() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = ready_to_launch(&temp, &backend).await;
    let other = Uuid::new_v4();
    service
        .save_profile(profile(other, "other.exe"))
        .await
        .unwrap();
    let request = service
        .prepare_launch(id, Default::default())
        .await
        .unwrap();
    backend.fail_restore();
    request.cancel();
    let_watcher_poll(2).await;
    assert!(service.get_status().await.automation_paused);
    source.start("other.exe");
    let_watcher_poll(5).await;
    assert!(service.get_status().await.automation_paused);
    assert_eq!(backend.count(&format!("apply:{other}")), 0);
    backend.allow_restore();
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn another_game_unwinds_a_pending_launch_and_its_old_timer_cannot_restore_again() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = ready_to_launch(&temp, &backend).await;
    let other = Uuid::new_v4();
    service
        .save_profile(profile(other, "other.exe"))
        .await
        .unwrap();
    let request = service
        .prepare_launch(id, Default::default())
        .await
        .unwrap();
    source.start("other.exe");
    let_watcher_poll(130).await;
    assert_eq!(
        backend.calls(),
        [
            "snapshot",
            &format!("apply:{id}"),
            "restore:Desktop before Stretched X",
            "snapshot",
            &format!("apply:{other}")
        ]
    );
    assert!(
        request
            .dispatch::<()>(|_| panic!("stale"))
            .unwrap()
            .is_none()
    );
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn launch_targets_are_checked_before_switching_and_spawn_errors_restore() {
    use stretchedx_lib::{domain::profile::LaunchProgram, launch::Request};
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend {
        required_journal: Some(temp.path().join("recovery.json")),
        ..Default::default()
    };
    let (service, _, id) = ready_to_launch(&temp, &backend).await;
    let mut game = service.list_profiles().await.unwrap().remove(0);
    let path = temp.path().join("bootstrap.exe");
    game.game.steam_app_id = None;
    game.game.launch = Some(Box::new(LaunchProgram {
        path: path.clone(),
        arguments: vec![],
    }));
    service.save_profile(game).await.unwrap();
    assert!(
        service
            .prepare_launch(id, Default::default())
            .await
            .is_err()
    );
    assert!(backend.calls().is_empty());
    fs::write(&path, []).unwrap();
    backend.fail_apply.store(true, Ordering::Release);
    assert!(
        service
            .prepare_launch(id, Default::default())
            .await
            .is_err()
    );
    assert!(!temp.path().join("recovery.json").exists());
    backend.fail_apply.store(false, Ordering::Release);
    let request = service
        .prepare_launch(id, Default::default())
        .await
        .unwrap();
    let result = request.dispatch::<()>(|route| {
        assert!(matches!(route, Request::Standalone { wrapped: false, .. }));
        assert_eq!(backend.applied.lock().unwrap().len(), 1);
        assert!(temp.path().join("recovery.json").exists());
        Err(AppError::validation("launch_failed", "spawn failed"))
    });
    assert!(result.is_err());
    let_watcher_poll(1).await;
    assert!(!temp.path().join("recovery.json").exists());
    service.shutdown().await.unwrap();
}

async fn blocking_launch(temp: &TempDir) -> (AppService, BlockingApplyBackend, Uuid) {
    let paths = AppPaths::in_directory(temp.path());
    let blocked = BlockingApplyBackend::default();
    let first = AppService::new(
        paths.clone(),
        Arc::new(blocked.clone()),
        BackendDescriptor::test("Fake"),
        Arc::new(RecordingEvents::default()),
    )
    .await
    .unwrap();
    let id = Uuid::new_v4();
    let mut game = profile(id, "game.exe");
    game.automation_rules.switch_before_launching = true;
    first.save_profile(game).await.unwrap();
    first
        .start_automation(Arc::new(BusySource::default()))
        .await
        .unwrap();
    (first, blocked, id)
}

#[tokio::test(start_paused = true)]
async fn cancelling_during_apply_restores_once_without_dispatch() {
    let temp = TempDir::new().unwrap();
    let (service, blocked, id) = blocking_launch(&temp).await;
    let token = stretchedx_lib::launch::LaunchToken::default();
    let launch = service.clone();
    let attempt_token = token.clone();
    let attempt = tokio::spawn(async move { launch.prepare_launch(id, attempt_token).await });
    blocked.physical_apply_completed.notified().await;
    token.cancel();
    blocked.allow_apply_return.notify_one();
    assert!(
        attempt
            .await
            .unwrap()
            .unwrap()
            .dispatch::<()>(|_| panic!("cancelled"))
            .unwrap()
            .is_none()
    );
    let_watcher_poll(3).await;
    service.shutdown().await.unwrap();
    assert_eq!(
        *blocked.calls.lock().unwrap(),
        [format!("apply:{id}"), "restore:Pre-test desktop".to_owned()]
    );
}

#[tokio::test(start_paused = true)]
async fn a_crash_during_launch_is_recovered_before_a_running_game_switches() {
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::in_directory(temp.path());
    let (first, blocked, id) = blocking_launch(&temp).await;
    let attempt = tokio::spawn(async move { first.prepare_launch(id, Default::default()).await });
    blocked.physical_apply_completed.notified().await;
    assert!(paths.recovery_path().exists());
    attempt.abort();
    assert!(matches!(attempt.await, Err(error) if error.is_cancelled()));
    let backend = FakeBackend::default();
    let next = service(&temp, backend.clone(), Arc::default()).await;
    let source = Arc::new(BusySource::default());
    source.start("game.exe");
    next.start_automation(source).await.unwrap();
    let_watcher_poll(5).await;
    assert!(backend.calls().is_empty());
    next.recover_at_startup().await;
    let_watcher_poll(5).await;
    assert_eq!(
        backend.calls(),
        [
            "restore:Pre-test desktop",
            "snapshot",
            &format!("apply:{id}")
        ]
    );
    next.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn pause_manual_restore_and_shutdown_end_the_pending_attempt() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = ready_to_launch(&temp, &backend).await;
    let request = service
        .prepare_launch(id, Default::default())
        .await
        .unwrap();
    service.set_pause(Some(Pause::Indefinite)).await.unwrap();
    assert!(
        request
            .dispatch::<()>(|_| panic!("paused"))
            .unwrap()
            .is_none()
    );
    let ordinary = service
        .prepare_launch(id, Default::default())
        .await
        .unwrap();
    assert_eq!(ordinary.dispatch(|_| Ok(())).unwrap(), Some(()));
    assert!(!temp.path().join("recovery.json").exists());
    service.set_pause(None).await.unwrap();
    let request = service
        .prepare_launch(id, Default::default())
        .await
        .unwrap();
    source.start("game.exe");
    service.restore_desktop().await.unwrap();
    assert!(
        request
            .dispatch::<()>(|_| panic!("restored"))
            .unwrap()
            .is_none()
    );
    let_watcher_poll(5).await;
    assert_eq!(backend.count(&format!("apply:{id}")), 2);
    source.stop("game.exe");
    let_watcher_poll(5).await;
    let request = service
        .prepare_launch(id, Default::default())
        .await
        .unwrap();
    service.shutdown().await.unwrap();
    assert!(
        request
            .dispatch::<()>(|_| panic!("shutdown"))
            .unwrap()
            .is_none()
    );
    assert_eq!(backend.count("restore:Desktop before Stretched X"), 3);
}

#[tokio::test(start_paused = true)]
async fn a_second_game_in_the_same_poll_sits_above_the_launched_game() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = ready_to_launch(&temp, &backend).await;
    let other = Uuid::new_v4();
    service
        .save_profile(profile(other, "other.exe"))
        .await
        .unwrap();
    service
        .prepare_launch(id, Default::default())
        .await
        .unwrap()
        .dispatch(|_| Ok(()))
        .unwrap();
    source.start("game.exe");
    source.start("other.exe");
    let_watcher_poll(5).await;
    assert_eq!(
        service.get_status().await.active_profile_ids,
        BTreeSet::from([id, other])
    );
    source.stop("other.exe");
    let_watcher_poll(5).await;
    assert_eq!(
        service.get_status().await.active_profile_ids,
        BTreeSet::from([id])
    );
    assert_eq!(backend.count(&format!("apply:{id}")), 1);
    source.stop("game.exe");
    let_watcher_poll(5).await;
    assert!(!temp.path().join("recovery.json").exists());
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_game_can_relaunch_with_its_own_settings_still_on() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = ready_to_launch(&temp, &backend).await;
    let mut game = service.list_profiles().await.unwrap().remove(0);
    game.automation_rules.restore_on_final_process_exit = false;
    service.save_profile(game).await.unwrap();
    service
        .prepare_launch(id, Default::default())
        .await
        .unwrap()
        .dispatch(|_| Ok(()))
        .unwrap();
    source.start("game.exe");
    let_watcher_poll(5).await;
    assert!(
        service
            .prepare_launch(id, Default::default())
            .await
            .is_err()
    );
    source.stop("game.exe");
    let_watcher_poll(5).await;
    assert!(service.get_status().await.active_profile_ids.contains(&id));
    let attempt = service
        .prepare_launch(id, Default::default())
        .await
        .unwrap();
    assert_eq!(backend.count(&format!("apply:{id}")), 1);
    attempt.cancel();
    let_watcher_poll(2).await;
    assert!(!temp.path().join("recovery.json").exists());
    service.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn late_focus_after_a_launch_timeout_switches_without_an_extra_wait() {
    let temp = TempDir::new().unwrap();
    let backend = FakeBackend::default();
    let (service, source, id) = ready_to_launch(&temp, &backend).await;
    let mut game = service.list_profiles().await.unwrap().remove(0);
    game.automation_rules.only_in_front = true;
    game.automation_rules.wait_before_switching = true;
    service.save_profile(game).await.unwrap();
    service
        .prepare_launch(id, Default::default())
        .await
        .unwrap()
        .dispatch(|_| Ok(()))
        .unwrap();
    source.go_to("other");
    source.start("game.exe");
    let_watcher_poll(121).await;
    assert!(!temp.path().join("recovery.json").exists());
    source.go_to("game.exe");
    let_watcher_poll(5).await;
    assert_eq!(backend.count(&format!("apply:{id}")), 2);
    service.shutdown().await.unwrap();
}

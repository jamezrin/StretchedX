mod support;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use stretchedx_lib::{
    app::{AppPaths, AppService, BackendDescriptor, NoopEventSink, TEST_DURATION},
    backend::{
        DisplayBackend,
        vrr::{NOT_APPLIED, NOT_PUT_BACK, VrrBackend, VrrControl},
    },
    domain::GameProfile,
    error::AppError,
    storage::RecoveryJournal,
    switching::switch,
};
use support::{BusySource, FakeBackend, profile};
use uuid::Uuid;

#[test]
fn older_games_keep_the_current_refresh_policy() {
    let game = profile(Uuid::new_v4(), "game.exe");
    let mut json = serde_json::to_value(&game.display_settings).unwrap();
    json.as_object_mut().unwrap().remove("vrr");
    let settings: stretchedx_lib::domain::DisplaySettings = serde_json::from_value(json).unwrap();
    assert_eq!(settings.vrr, None);
}

#[derive(Default)]
struct Driver {
    values: HashMap<String, bool>,
    ignore: Option<String>,
    unreadable: bool,
    readings: std::collections::VecDeque<Option<bool>>,
    writes: Vec<(String, bool)>,
    warnings: Vec<String>,
    journal: Option<Arc<RecoveryJournal>>,
}

#[derive(Clone, Default)]
struct Control(Arc<Mutex<Driver>>);
impl VrrControl for Control {
    fn read(&self, id: &str) -> Result<Option<bool>, AppError> {
        let mut driver = self.0.lock().unwrap();
        if let Some(reading) = driver.readings.pop_front() {
            return Ok(reading);
        }
        if driver.unreadable {
            return Err(AppError::backend(
                "unreadable",
                "Cannot read preference",
                None,
            ));
        }
        Ok(driver.values.get(id).copied())
    }
    fn set(&self, id: &str, enabled: bool) -> Result<(), AppError> {
        let mut driver = self.0.lock().unwrap();
        let saved = driver.journal.as_ref().unwrap().load().unwrap().unwrap();
        assert!(saved.vrr.iter().any(|entry| entry.display_id == id));
        driver.writes.push((id.into(), enabled));
        if driver.ignore.as_deref() != Some(id) {
            *driver.values.get_mut(id).unwrap() = enabled;
        }
        Ok(())
    }
}
impl Control {
    fn backend(&self, journal: &Arc<RecoveryJournal>) -> VrrBackend<FakeBackend> {
        self.0.lock().unwrap().journal = Some(journal.clone());
        let errors = self.clone();
        VrrBackend::new(
            FakeBackend::default(),
            Some(Arc::new(self.clone())),
            move |error| {
                errors.0.lock().unwrap().warnings.push(error.code().into());
            },
        )
    }
}
fn request(id: &str, on: bool) -> GameProfile {
    let mut game = profile(Uuid::new_v4(), "game.exe");
    game.target_display_id = id.into();
    game.display_settings.vrr = Some(on);
    game
}

#[tokio::test]
async fn an_interrupted_handoff_keeps_the_first_value_per_monitor() {
    let folder = tempfile::tempdir().unwrap();
    let journal = Arc::new(RecoveryJournal::new(folder.path().join("recovery.json")));
    let control = Control::default();
    control.0.lock().unwrap().values =
        HashMap::from([("display-1".into(), false), ("side".into(), true)]);
    let backend = control.backend(&journal);
    let first = switch(&backend, &journal, &request("display-1", true), &[])
        .await
        .unwrap();
    let second = switch(&backend, &journal, &request("side", false), &[&first])
        .await
        .unwrap();
    switch(
        &backend,
        &journal,
        &request("display-1", true),
        &[&first, &second],
    )
    .await
    .unwrap();
    let saved = journal.load().unwrap().unwrap();
    assert_eq!(saved.vrr.len(), 2);
    assert!(!saved.vrr[0].enabled);
    assert_eq!(control.0.lock().unwrap().writes.len(), 2);
    control.0.lock().unwrap().ignore = Some("display-1".into());
    control.backend(&journal).restore(&saved).await.unwrap();
    assert_eq!(control.read("side").unwrap(), Some(true));
    assert_eq!(control.0.lock().unwrap().warnings, [NOT_PUT_BACK]);
}

#[tokio::test]
async fn unsupported_and_unverified_preferences_warn_without_stopping_the_switch() {
    let folder = tempfile::tempdir().unwrap();
    let journal = Arc::new(RecoveryJournal::new(folder.path().join("recovery.json")));
    let control = Control::default();
    let backend = control.backend(&journal);
    let game = request("display-1", true);
    let before = backend.snapshot(&game).await.unwrap();
    assert!(before.vrr.is_empty());
    control
        .0
        .lock()
        .unwrap()
        .values
        .insert("display-1".into(), false);
    backend.apply(&game, &before).await.unwrap();
    assert!(control.0.lock().unwrap().writes.is_empty());
    control.0.lock().unwrap().ignore = Some("display-1".into());
    switch(&backend, &journal, &game, &[]).await.unwrap();
    assert_eq!(
        control.0.lock().unwrap().warnings,
        [NOT_APPLIED, NOT_APPLIED]
    );
}

#[tokio::test(start_paused = true)]
async fn timeout_manual_restore_game_exit_and_restart_put_the_original_preference_back() {
    let folder = tempfile::tempdir().unwrap();
    let paths = AppPaths::in_directory(folder.path());
    let journal = Arc::new(RecoveryJournal::new(paths.recovery_path().to_owned()));
    let control = Control::default();
    control
        .0
        .lock()
        .unwrap()
        .values
        .insert("display-1".into(), false);
    let game = request("display-1", true);
    let id = game.id;
    let service = AppService::new(
        paths,
        Arc::new(control.backend(&journal)),
        BackendDescriptor::test("Fake"),
        Arc::new(NoopEventSink),
    )
    .await
    .unwrap();
    service.save_profile(game.clone()).await.unwrap();
    let check = |on| assert_eq!(control.read("display-1").unwrap(), Some(on));
    service.test_profile(id).await.unwrap();
    check(true);
    tokio::time::advance(TEST_DURATION).await;
    tokio::task::yield_now().await;
    check(false);
    service.test_profile(id).await.unwrap();
    check(true);
    service.restore_desktop().await.unwrap();
    check(false);
    let source = Arc::new(BusySource::default());
    service.start_automation(source.clone()).await.unwrap();
    for on in [true, false] {
        if on {
            source.start("game.exe")
        } else {
            source.stop("game.exe")
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
        check(on);
    }
    service.shutdown().await.unwrap();
    switch(&control.backend(&journal), &journal, &game, &[])
        .await
        .unwrap();
    check(true);
    let restarted = AppService::new(
        AppPaths::in_directory(folder.path()),
        Arc::new(control.backend(&journal)),
        BackendDescriptor::test("Fake"),
        Arc::new(NoopEventSink),
    )
    .await
    .unwrap();
    restarted.recover_at_startup().await;
    check(false);
    assert!(journal.load().unwrap().is_none());
}

#[test]
fn copying_display_settings_preserves_the_request_and_old_journals_need_no_driver() {
    let mut copy = profile(Uuid::new_v4(), "copy.exe");
    stretchedx_lib::rules::new_game::copy_settings(&mut copy, &request("side", false));
    assert_eq!(copy.display_settings.vrr, Some(false));
    let legacy = serde_json::to_value(support::snapshot("Desktop")).unwrap();
    assert!(legacy.get("vrr").is_none());
    let saved: stretchedx_lib::domain::DisplaySnapshot = serde_json::from_value(legacy).unwrap();
    assert!(saved.vrr.is_empty());
}

#[tokio::test]
async fn an_unreadable_original_prevents_a_write_even_if_the_driver_recovers() {
    let folder = tempfile::tempdir().unwrap();
    let journal = Arc::new(RecoveryJournal::new(folder.path().join("recovery.json")));
    let control = Control::default();
    let backend = control.backend(&journal);
    control.0.lock().unwrap().unreadable = true;
    let game = request("display-1", true);
    let before = backend.snapshot(&game).await.unwrap();
    assert!(before.vrr.is_empty());
    control.0.lock().unwrap().unreadable = false;
    control
        .0
        .lock()
        .unwrap()
        .values
        .insert("display-1".into(), false);
    backend.apply(&game, &before).await.unwrap();
    assert!(control.0.lock().unwrap().writes.is_empty());
    assert_eq!(control.0.lock().unwrap().warnings, [NOT_APPLIED]);
}

#[tokio::test]
async fn only_a_layout_failure_keeps_recovery_pending() {
    let folder = tempfile::tempdir().unwrap();
    let paths = AppPaths::in_directory(folder.path());
    let journal = Arc::new(RecoveryJournal::new(paths.recovery_path()));
    let control = Control::default();
    control
        .0
        .lock()
        .unwrap()
        .values
        .insert("display-1".into(), false);
    let game = request("display-1", true);
    switch(&control.backend(&journal), &journal, &game, &[])
        .await
        .unwrap();
    let screen = FakeBackend::default();
    screen.fail_restore();
    let errors = control.clone();
    let backend = VrrBackend::new(
        screen.clone(),
        Some(Arc::new(control.clone())),
        move |error| errors.0.lock().unwrap().warnings.push(error.code().into()),
    );
    let service = AppService::new(
        paths,
        Arc::new(backend),
        BackendDescriptor::test("Fake"),
        Arc::new(NoopEventSink),
    )
    .await
    .unwrap();
    service.recover_at_startup().await;
    assert!(journal.load().unwrap().is_some());
    assert_eq!(control.read("display-1").unwrap(), Some(true));
    screen.allow_restore();
    control.0.lock().unwrap().ignore = Some("display-1".into());
    service.restore_desktop().await.unwrap();
    assert!(journal.load().unwrap().is_none());
    assert!(!service.get_status().await.automation_paused);
    assert_eq!(control.0.lock().unwrap().warnings, [NOT_PUT_BACK]);
    service.save_profile(game.clone()).await.unwrap();
    service.test_profile(game.id).await.unwrap();
    service.restore_desktop().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn restore_waits_for_a_returning_monitor_and_late_readback_without_repeating_the_write() {
    let folder = tempfile::tempdir().unwrap();
    let journal = Arc::new(RecoveryJournal::new(folder.path().join("recovery.json")));
    let control = Control::default();
    control
        .0
        .lock()
        .unwrap()
        .values
        .insert("display-1".into(), false);
    let backend = control.backend(&journal);
    let saved = switch(&backend, &journal, &request("display-1", true), &[])
        .await
        .unwrap();
    control.0.lock().unwrap().readings = [None, Some(true), Some(true)].into();
    backend.restore(&saved).await.unwrap();
    let driver = control.0.lock().unwrap();
    assert!(driver.warnings.is_empty());
    assert_eq!(driver.writes.len(), 2);
    assert!(!driver.values["display-1"]);
}

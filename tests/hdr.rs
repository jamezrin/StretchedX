mod support;

use std::sync::{Arc, Mutex};
use stretchedx_lib::{
    backend::{
        DisplayBackend,
        hdr::{HdrBackend, HdrControl},
    },
    domain::GameProfile,
    error::AppError,
    storage::RecoveryJournal,
    switching::{NotSwitched, switch},
};
use support::{FakeBackend, profile};
use uuid::Uuid;

#[derive(Default)]
struct Monitor {
    enabled: Option<bool>,
    refuse: bool,
    ignore: bool,
    writes: Vec<bool>,
}

#[derive(Clone, Default)]
struct Control(Arc<Mutex<Monitor>>);

impl HdrControl for Control {
    fn read(&self, id: &str) -> Result<Option<bool>, AppError> {
        assert_eq!(id, "display-1");
        Ok(self.0.lock().unwrap().enabled)
    }

    fn set(&self, id: &str, enabled: bool) -> Result<(), AppError> {
        assert_eq!(id, "display-1");
        let mut monitor = self.0.lock().unwrap();
        monitor.writes.push(enabled);
        if monitor.refuse {
            return Err(AppError::backend("refused", "HDR unavailable", None));
        }
        if !monitor.ignore {
            monitor.enabled = Some(enabled);
        }
        Ok(())
    }
}

fn game() -> GameProfile {
    let mut game = profile(Uuid::new_v4(), "game.exe");
    game.display_settings.hdr = Some(true);
    game
}

#[tokio::test]
async fn a_restart_can_restore_hdr_even_when_the_game_only_changed_hdr() {
    let folder = tempfile::tempdir().unwrap();
    let journal = RecoveryJournal::new(folder.path().join("recovery.json"));
    let control = Control::default();
    control.0.lock().unwrap().enabled = Some(false);
    let backend = HdrBackend::new(FakeBackend::default(), control.clone());
    assert_eq!(backend.list_displays().await.unwrap()[0].hdr, Some(false));
    switch(&backend, &journal, &game(), &[]).await.unwrap();
    let saved = journal.load().unwrap().unwrap();
    assert!(!saved.hdr[0].enabled);
    assert_eq!(control.read("display-1").unwrap(), Some(true));
    let restarted = HdrBackend::new(FakeBackend::default(), control.clone());
    control.0.lock().unwrap().refuse = true;
    assert!(restarted.restore(&saved).await.is_err());
    control.0.lock().unwrap().refuse = false;
    restarted.restore(&saved).await.unwrap();
    restarted.restore(&saved).await.unwrap();
    assert_eq!(control.0.lock().unwrap().writes, [true, false, false]);
    assert_eq!(control.read("display-1").unwrap(), Some(false));
}

#[tokio::test]
async fn an_unavailable_or_unrequested_hdr_setting_is_never_written() {
    let control = Control::default();
    let backend = HdrBackend::new(FakeBackend::default(), control.clone());
    let mut game = game();
    let before = backend.snapshot(&game).await.unwrap();
    assert!(before.hdr.is_empty());
    control.0.lock().unwrap().enabled = Some(false);
    backend.apply(&game, &before).await.unwrap();
    game.display_settings.hdr = None;
    let before = backend.snapshot(&game).await.unwrap();
    assert!(before.hdr.is_empty());
    backend.apply(&game, &before).await.unwrap();
    backend.restore(&before).await.unwrap();
    assert!(control.0.lock().unwrap().writes.is_empty());
}

#[tokio::test]
async fn a_silently_refused_hdr_change_rolls_back_the_display_switch() {
    let folder = tempfile::tempdir().unwrap();
    let journal = RecoveryJournal::new(folder.path().join("recovery.json"));
    let control = Control::default();
    control.0.lock().unwrap().enabled = Some(false);
    control.0.lock().unwrap().ignore = true;
    let screen = FakeBackend::default();
    let backend = HdrBackend::new(screen.clone(), control);
    let Err(NotSwitched::Unchanged(error)) = switch(&backend, &journal, &game(), &[]).await else {
        panic!("the switch should have been undone");
    };
    assert_eq!(error.code(), "hdr_not_changed");
    assert_eq!(screen.count("restore:Desktop before Stretched X"), 1);
    assert!(journal.load().unwrap().is_none());
}

#[tokio::test]
async fn losing_hdr_support_leaves_recovery_available_without_blocking_shutdown() {
    let folder = tempfile::tempdir().unwrap();
    let journal = RecoveryJournal::new(folder.path().join("recovery.json"));
    let control = Control::default();
    control.0.lock().unwrap().enabled = Some(false);
    let backend = HdrBackend::new(FakeBackend::default(), control.clone());
    let saved = switch(&backend, &journal, &game(), &[]).await.unwrap();
    control.0.lock().unwrap().enabled = None;
    let error = backend.restore(&saved).await.unwrap_err();
    assert!(stretchedx_lib::backend::does_not_fit(&error));
    assert_eq!(journal.load().unwrap(), Some(saved));
}

#[tokio::test]
async fn recovery_for_a_remaining_game_forgets_hdr_that_was_already_restored() {
    use stretchedx_lib::{
        automation::AutomationEngine,
        process::{ExecutableCaseSensitivity, ProcessInfo, ProcessSnapshot},
    };
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("recovery.json");
    let journal = RecoveryJournal::new(&file);
    let control = Control::default();
    control.0.lock().unwrap().enabled = Some(false);
    let backend = HdrBackend::new(FakeBackend::default(), control);
    let mut engine = AutomationEngine::with_case_sensitivity(
        backend,
        RecoveryJournal::new(&file),
        vec![profile(Uuid::new_v4(), "first.exe"), game()],
        ExecutableCaseSensitivity::Sensitive,
    );
    let first = || ProcessInfo::new(1, "first.exe");
    engine.reconcile(ProcessSnapshot::new(vec![first()])).await;
    engine
        .reconcile(ProcessSnapshot::new(vec![
            first(),
            ProcessInfo::new(2, "game.exe"),
        ]))
        .await;
    assert_eq!(journal.load().unwrap().unwrap().hdr.len(), 1);
    engine.reconcile(ProcessSnapshot::new(vec![first()])).await;
    assert!(journal.load().unwrap().unwrap().hdr.is_empty());
}

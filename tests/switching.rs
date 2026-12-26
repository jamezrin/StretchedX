//! Switching the screen in a way that can always be undone, without a service or a game.

mod support;

use std::{fs, sync::atomic::Ordering};

use async_trait::async_trait;
use stretchedx_lib::{
    backend::DisplayBackend,
    domain::{BackendCapabilities, Display, DisplaySnapshot, GameProfile},
    error::AppError,
    storage::RecoveryJournal,
    switching::{DESKTOP_NOT_BACK, NotSwitched, switch},
};
use support::{FakeBackend, profile, snapshot};
use tempfile::TempDir;
use uuid::Uuid;

fn journal(folder: &TempDir) -> RecoveryJournal {
    RecoveryJournal::new(folder.path().join("recovery.json"))
}

fn game() -> GameProfile {
    profile(Uuid::from_u128(1), "game.exe")
}

fn saved(journal: &RecoveryJournal) -> Option<String> {
    journal.load().unwrap().map(|saved| saved.summary)
}

const DESKTOP: &str = "Desktop before Stretched X";
const RESTORED: &str = "restore:Desktop before Stretched X";

#[tokio::test]
async fn a_switch_leaves_behind_what_undoes_it() {
    let folder = TempDir::new().unwrap();
    let journal = journal(&folder);
    let backend = FakeBackend::default();

    let before = switch(&backend, &journal, &game(), &[]).await.unwrap();

    assert_eq!(before.summary, DESKTOP);
    assert_eq!(saved(&journal).as_deref(), Some(DESKTOP));
    assert_eq!(backend.count(RESTORED), 0);
}

#[tokio::test]
async fn a_switch_that_failed_is_undone_and_leaves_no_file() {
    let folder = TempDir::new().unwrap();
    let journal = journal(&folder);
    let backend = FakeBackend::default();
    backend.fail_apply.store(true, Ordering::Release);

    let failed = switch(&backend, &journal, &game(), &[]).await.unwrap_err();

    let NotSwitched::Unchanged(error) = failed else {
        panic!("{failed:?}");
    };
    assert_eq!(error.code(), "fake_apply_failed");
    assert_eq!(backend.count(RESTORED), 1);
    assert_eq!(saved(&journal), None);
}

#[tokio::test]
async fn a_switch_that_failed_above_another_keeps_what_undoes_that_one() {
    let folder = TempDir::new().unwrap();
    let journal = journal(&folder);
    let backend = FakeBackend::default();
    backend.fail_apply.store(true, Ordering::Release);
    let desktop = snapshot("Desktop before the first game");

    let failed = switch(&backend, &journal, &game(), &[&desktop]).await;

    assert!(matches!(failed, Err(NotSwitched::Unchanged(_))));
    assert_eq!(backend.count(RESTORED), 1);
    assert_eq!(saved(&journal), Some(desktop.summary));
}

#[tokio::test]
async fn a_desktop_that_does_not_come_back_stays_in_the_file() {
    let folder = TempDir::new().unwrap();
    let journal = journal(&folder);
    let backend = FakeBackend::default();
    backend.fail_apply.store(true, Ordering::Release);
    backend.fail_restore();

    let failed = switch(&backend, &journal, &game(), &[]).await.unwrap_err();

    let NotSwitched::StillChanged {
        saved: described,
        error,
    } = failed
    else {
        panic!("{failed:?}");
    };
    assert_eq!(error.code(), DESKTOP_NOT_BACK);
    assert!(error.message.contains("The fake apply failed."));
    assert!(error.message.contains("The fake restore failed."));
    assert_eq!(described, DESKTOP);
    assert_eq!(saved(&journal).as_deref(), Some(DESKTOP));
}

#[tokio::test]
async fn nothing_is_switched_that_could_not_be_saved_first() {
    let folder = TempDir::new().unwrap();
    // A folder is in the way of the file.
    fs::create_dir(folder.path().join("recovery.json")).unwrap();
    let backend = FakeBackend::default();

    let failed = switch(&backend, &journal(&folder), &game(), &[]).await;

    assert!(matches!(failed, Err(NotSwitched::Unchanged(_))));
    assert_eq!(backend.calls(), ["snapshot"]);
}

#[tokio::test]
async fn a_game_that_cannot_be_shown_here_does_not_reach_the_screen() {
    let folder = TempDir::new().unwrap();
    let journal = journal(&folder);
    let backend = FakeBackend::default();
    let mut game = game();
    game.target_display_id.clear();

    let failed = switch(&backend, &journal, &game, &[]).await.unwrap_err();

    let NotSwitched::Unchanged(error) = failed else {
        panic!("{failed:?}");
    };
    assert_eq!(error.code(), "invalid_target_display");
    assert_eq!(backend.calls(), [""; 0]);
    assert_eq!(saved(&journal), None);
}

/// Cannot switch, and does something of its own when it should undo that.
struct Broken<F>(F);

#[async_trait]
impl<F: Fn() -> Result<(), AppError> + Send + Sync> DisplayBackend for Broken<F> {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        Ok(BackendCapabilities::all())
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        Ok(Vec::new())
    }

    async fn snapshot(&self, _profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        Ok(snapshot(DESKTOP))
    }

    async fn apply(
        &self,
        _profile: &GameProfile,
        _before: &DisplaySnapshot,
    ) -> Result<(), AppError> {
        Err(AppError::backend("no_switch", "No switch.", Some(87)))
    }

    async fn restore(&self, _snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        (self.0)()
    }
}

#[tokio::test]
async fn what_kept_the_desktop_away_counts_more_than_what_kept_the_switch_away() {
    for (kept_away, told) in [(Some(31), Some(31)), (None, Some(87))] {
        let folder = TempDir::new().unwrap();
        let backend = Broken(|| Err(AppError::backend("no_desktop", "No desktop.", kept_away)));

        let failed = switch(&backend, &journal(&folder), &game(), &[]).await;

        let Err(NotSwitched::StillChanged { error, .. }) = failed else {
            panic!("{failed:?}");
        };
        assert_eq!(error.platform_code, told);
    }
}

#[tokio::test]
async fn a_file_that_cannot_follow_is_told_apart_from_a_desktop_that_is_not_back() {
    let folder = TempDir::new().unwrap();
    let file = folder.path().join("recovery.json");
    // The desktop comes back, and something gets in the way of the file.
    let backend = Broken(|| {
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        Ok(())
    });

    let failed = switch(&backend, &journal(&folder), &game(), &[]).await;

    let Err(NotSwitched::FileBehind(error)) = failed else {
        panic!("{failed:?}");
    };
    assert_eq!(error.code(), "rollback_recovery_update_failed");
}

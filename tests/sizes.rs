//! Sizes that a monitor does not list, on pretend graphics drivers.

mod support;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use stretchedx_lib::{
    backend::{
        DisplayBackend,
        sizes::{NOT_REMOVED, SizeDriver, SizedBackend},
    },
    domain::{DisplayMode, DisplaySnapshot, GameProfile, GpuVendor, Resolution},
    error::AppError,
    storage::RecoveryJournal,
    switching::{NotSwitched, switch, undoing_all},
};
use support::{FakeBackend, display, profile, size};
use tempfile::TempDir;
use uuid::Uuid;

/// A driver that writes down what it is asked for, among the calls of the screen.
#[derive(Clone)]
struct FakeDriver {
    monitors: Vec<String>,
    sizes: Arc<Mutex<Vec<Resolution>>>,
    signals: Arc<Mutex<Vec<DisplayMode>>>,
    calls: Arc<Mutex<Vec<String>>>,
    fail: Arc<AtomicBool>,
}

impl FakeDriver {
    fn new(screen: &FakeBackend, monitors: &[&str]) -> Self {
        Self {
            monitors: monitors.iter().map(|id| (*id).into()).collect(),
            sizes: Arc::default(),
            signals: Arc::default(),
            calls: Arc::clone(&screen.calls),
            fail: Arc::default(),
        }
    }

    fn called(&self, what: &str, size: Resolution) -> Result<(), AppError> {
        let call = format!("{what}:{}x{}", size.width, size.height);
        self.calls.lock().unwrap().push(call);
        if self.fail.load(Ordering::Acquire) {
            return Err(AppError::backend("fake", "refused", Some(-5)));
        }
        Ok(())
    }

    fn sizes(&self) -> Vec<Resolution> {
        self.sizes.lock().unwrap().clone()
    }
}

impl SizeDriver for FakeDriver {
    fn vendor(&self) -> GpuVendor {
        GpuVendor::Nvidia
    }

    fn monitors(&self) -> Result<Vec<String>, AppError> {
        Ok(self.monitors.clone())
    }

    fn has(&self, _display_id: &str, size: Resolution) -> Result<bool, AppError> {
        Ok(self.sizes().contains(&size))
    }

    fn add(
        &self,
        _display_id: &str,
        size: Resolution,
        signal: DisplayMode,
    ) -> Result<(), AppError> {
        self.called("add", size)?;
        self.sizes.lock().unwrap().push(size);
        self.signals.lock().unwrap().push(signal);
        Ok(())
    }

    fn remove(&self, _display_id: &str, size: Resolution) -> Result<(), AppError> {
        self.called("remove", size)?;
        self.sizes.lock().unwrap().retain(|own| *own != size);
        Ok(())
    }
}

struct Setup {
    screen: FakeBackend,
    driver: FakeDriver,
    backend: SizedBackend<FakeBackend>,
    problems: Arc<Mutex<Vec<AppError>>>,
}

fn setup(monitors: &[&str]) -> Setup {
    let listed = [(1920, 1080), (1440, 1080)];
    let screen = FakeBackend::with_displays(vec![display("display-1", "LG UltraGear", &listed)]);
    let driver = FakeDriver::new(&screen, monitors);
    let problems = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&problems);
    let backend = SizedBackend::new(
        screen.clone(),
        vec![Box::new(driver.clone())],
        move |error| heard.lock().unwrap().push(error),
    );
    Setup {
        screen,
        driver,
        backend,
        problems,
    }
}

fn game(width: u32) -> GameProfile {
    let mut game = profile(Uuid::new_v4(), "game.exe");
    game.target_display_id = "display-1".into();
    game.display_settings.game_resolution = size(width, 1080);
    game.display_settings.output_resolution = size(1920, 1080);
    game.display_settings.refresh_rate_millihertz = Some(144_000);
    game
}

/// The calls without the numbers of games.
fn calls(screen: &FakeBackend) -> Vec<String> {
    let calls = screen.calls().into_iter();
    calls
        .map(|call| match call.split_once(':') {
            Some(("apply" | "restore", _)) => call.split(':').next().unwrap().into(),
            _ => call,
        })
        .collect()
}

#[tokio::test]
async fn a_missing_size_is_there_for_the_switch_and_gone_after_the_restore() {
    let Setup {
        screen,
        driver,
        backend,
        ..
    } = setup(&["display-1"]);
    let game = game(1566);

    let before = backend.snapshot(&game).await.unwrap();
    assert!(
        driver.sizes().is_empty(),
        "nothing changes before it is saved"
    );
    backend.apply(&game, &before).await.unwrap();
    assert_eq!(driver.sizes(), [size(1566, 1080)]);
    // The monitor keeps getting its own signal.
    let signal = DisplayMode::new(size(1920, 1080), 144_000).unwrap();
    assert_eq!(*driver.signals.lock().unwrap(), [signal]);

    // As after a crash, only what is on the disk is left.
    let saved = serde_json::to_string(&before).unwrap();
    let saved: DisplaySnapshot = serde_json::from_str(&saved).unwrap();
    backend.restore(&saved).await.unwrap();

    assert!(driver.sizes().is_empty());
    assert_eq!(
        calls(&screen),
        [
            "snapshot",
            "add:1566x1080",
            "apply",
            "restore",
            "remove:1566x1080"
        ]
    );
}

#[tokio::test]
async fn sizes_that_need_no_help_are_left_alone() {
    let listed = setup(&["display-1"]);
    let before = listed.backend.snapshot(&game(1440)).await.unwrap();
    assert!(before.added_sizes.is_empty());

    // Someone added it in the driver, so it is not ours to remove.
    listed.driver.sizes.lock().unwrap().push(size(1566, 1080));
    let before = listed.backend.snapshot(&game(1566)).await.unwrap();
    assert!(before.added_sizes.is_empty());

    let other_card = setup(&["display-2"]);
    let before = other_card.backend.snapshot(&game(1566)).await.unwrap();
    assert!(before.added_sizes.is_empty());
}

#[tokio::test]
async fn monitors_say_whose_driver_can_add_sizes() {
    let able = setup(&["display-1"]).backend.list_displays().await.unwrap();
    assert_eq!(able[0].size_driver, Some(GpuVendor::Nvidia));
    let unable = setup(&["display-2"]).backend.list_displays().await.unwrap();
    assert_eq!(unable[0].size_driver, None);
}

#[tokio::test]
async fn a_driver_that_refuses_a_size_does_not_stop_the_switch() {
    let Setup {
        screen,
        driver,
        backend,
        ..
    } = setup(&["display-1"]);
    driver.fail.store(true, Ordering::Release);
    let game = game(1566);

    let before = backend.snapshot(&game).await.unwrap();
    backend.apply(&game, &before).await.unwrap();

    assert_eq!(calls(&screen), ["snapshot", "add:1566x1080", "apply"]);
}

#[tokio::test]
async fn a_size_that_cannot_be_removed_is_told_and_does_not_hold_back_the_desktop() {
    let Setup {
        driver,
        backend,
        problems,
        ..
    } = setup(&["display-1"]);
    let game = game(1566);
    let before = backend.snapshot(&game).await.unwrap();
    backend.apply(&game, &before).await.unwrap();
    driver.fail.store(true, Ordering::Release);

    backend.restore(&before).await.unwrap();

    let problems = problems.lock().unwrap();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].code(), NOT_REMOVED);
}

#[tokio::test]
async fn a_size_stays_while_the_desktop_is_not_back() {
    let Setup {
        screen,
        driver,
        backend,
        ..
    } = setup(&["display-1"]);
    let game = game(1566);
    let before = backend.snapshot(&game).await.unwrap();
    backend.apply(&game, &before).await.unwrap();
    screen.fail_restore();

    backend.restore(&before).await.unwrap_err();
    assert_eq!(driver.sizes(), [size(1566, 1080)]);

    screen.allow_restore();
    backend.restore(&before).await.unwrap();
    assert!(driver.sizes().is_empty());
}

#[tokio::test]
async fn a_switch_that_fails_takes_its_size_away_again() {
    let Setup {
        screen,
        driver,
        backend,
        ..
    } = setup(&["display-1"]);
    screen.fail_apply.store(true, Ordering::Release);
    let folder = TempDir::new().unwrap();
    let journal = RecoveryJournal::new(folder.path().join("recovery.json"));

    let switched = switch(&backend, &journal, &game(1566), &[]).await;

    assert!(matches!(switched, Err(NotSwitched::Unchanged(_))));
    assert!(driver.sizes().is_empty());
    assert_eq!(journal.load().unwrap(), None);
}

#[tokio::test]
async fn the_recovery_file_remembers_the_sizes_of_every_game() {
    let Setup { backend, .. } = setup(&["display-1"]);
    let first = backend.snapshot(&game(1566)).await.unwrap();
    let second = backend.snapshot(&game(1500)).await.unwrap();

    let all = undoing_all([&first, &second, &second].into_iter()).unwrap();

    let sizes: Vec<_> = all.added_sizes.iter().map(|added| added.size).collect();
    assert_eq!(sizes, [size(1566, 1080), size(1500, 1080)]);
}

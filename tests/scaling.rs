//! Full-screen scaling in the graphics driver, on pretend drivers.

mod support;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use serde_json::{Value, json};
use stretchedx_lib::{
    automation::AutomationEngine,
    backend::{
        DisplayBackend, DriverOutcome,
        scaling::{NOT_PUT_BACK, NOT_TURNED_ON, ScaledBackend, ScalingDriver},
    },
    domain::{DisplaySnapshot, DriverScaling, GameProfile, GpuVendor, ScalingMode},
    error::AppError,
    process::{ExecutableCaseSensitivity, ProcessInfo, ProcessSnapshot},
    storage::RecoveryJournal,
};
use support::{FakeBackend, profile, size};
use tempfile::TempDir;
use uuid::Uuid;

/// A driver whose monitors have a word for how they are scaled.
#[derive(Clone)]
struct FakeDriver {
    vendor: GpuVendor,
    monitors: Arc<Mutex<Vec<(String, Value)>>>,
    writes: Arc<Mutex<Vec<String>>>,
    fail_read: Arc<AtomicBool>,
    fail_write: Arc<AtomicBool>,
}

impl FakeDriver {
    fn new(vendor: GpuVendor, monitors: &[&str]) -> Self {
        let monitors = monitors.iter().map(|id| ((*id).into(), json!("aspect")));
        Self {
            vendor,
            monitors: Arc::new(Mutex::new(monitors.collect())),
            writes: Arc::default(),
            fail_read: Arc::default(),
            fail_write: Arc::default(),
        }
    }

    fn writes(&self) -> Vec<String> {
        self.writes.lock().unwrap().clone()
    }

    fn set(&self, id: &str, setting: Value) -> Result<(), AppError> {
        if self.fail_write.load(Ordering::Acquire) {
            return Err(AppError::backend("fake", "refused", Some(-5)));
        }
        let mut monitors = self.monitors.lock().unwrap();
        let monitor = monitors.iter_mut().find(|(own, _)| own == id).unwrap();
        self.writes
            .lock()
            .unwrap()
            .push(format!("{id}={}", setting.as_str().unwrap()));
        monitor.1 = setting;
        Ok(())
    }
}

impl ScalingDriver for FakeDriver {
    fn vendor(&self) -> GpuVendor {
        self.vendor
    }

    fn settings(&self) -> Result<Vec<(String, Value)>, AppError> {
        if self.fail_read.load(Ordering::Acquire) {
            return Err(AppError::backend("fake", "unreadable", Some(-6)));
        }
        Ok(self.monitors.lock().unwrap().clone())
    }

    fn fills_screen(&self, setting: &Value) -> bool {
        setting == "full" || setting == "full on the display"
    }

    fn fill_screen(&self, display_id: &str) -> Result<(), AppError> {
        self.set(display_id, json!("full"))
    }

    fn put_back(&self, display_id: &str, setting: &Value) -> Result<(), AppError> {
        self.set(display_id, setting.clone())
    }
}

type Failures = Arc<Mutex<Vec<String>>>;

fn scaled(screen: &FakeBackend, drivers: &[&FakeDriver]) -> (ScaledBackend<FakeBackend>, Failures) {
    let failures = Failures::default();
    let heard = Arc::clone(&failures);
    let drivers = drivers
        .iter()
        .map(|driver| Box::new((*driver).clone()) as _);
    let backend = ScaledBackend::new(screen.clone(), drivers.collect(), move |error| {
        heard.lock().unwrap().push(error.code().to_owned());
    });
    (backend, failures)
}

/// A game in 4:3 whose player lets Stretched X change the driver.
fn stretched(executable: &str) -> GameProfile {
    let mut game = profile(Uuid::new_v4(), executable);
    game.display_settings.game_resolution = size(1920, 1440);
    game.display_settings.output_resolution = size(2560, 1440);
    game.display_settings.scaling_mode = ScalingMode::Stretch;
    game.display_settings.use_driver_scaling = true;
    game
}

async fn play(backend: &impl DisplayBackend, game: &GameProfile) -> DisplaySnapshot {
    let before = backend.snapshot(game).await.unwrap();
    backend.apply(game, &before).await.unwrap();
    before
}

#[tokio::test]
async fn only_successful_scaling_writes_appear_in_history() {
    let driver = FakeDriver::new(GpuVendor::Nvidia, &["display-1"]);
    let (backend, _) = scaled(&FakeBackend::default(), &[&driver]);
    let (send, heard) = std::sync::mpsc::channel();
    let backend = backend.with_outcomes(move |outcome| send.send(outcome).unwrap());
    let game = stretched("game.exe");
    let before = play(&backend, &game).await;
    backend.restore(&before).await.unwrap();

    driver.fail_write.store(true, Ordering::Release);
    let before = play(&backend, &game).await;
    backend.restore(&before).await.unwrap();
    driver.fail_write.store(false, Ordering::Release);
    driver.monitors.lock().unwrap()[0].1 = json!("full");
    let before = play(&backend, &stretched("game.exe")).await;
    backend.restore(&before).await.unwrap();

    assert_eq!(
        heard.try_iter().collect::<Vec<_>>(),
        [
            DriverOutcome::ScalingEnabled,
            DriverOutcome::ScalingRestored
        ]
    );
}

#[tokio::test]
async fn the_driver_stretches_during_a_game_and_is_put_back_after_it() {
    let driver = FakeDriver::new(GpuVendor::Nvidia, &["display-1", "display-2"]);
    let screen = FakeBackend::default();
    let (backend, failures) = scaled(&screen, &[&driver]);
    let game = stretched("game.exe");

    let before = play(&backend, &game).await;
    assert_eq!(driver.writes(), ["display-1=full"]);
    backend.restore(&before).await.unwrap();

    assert_eq!(driver.writes(), ["display-1=full", "display-1=aspect"]);
    assert_eq!(screen.calls().len(), 3);
    assert!(failures.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_driver_is_only_touched_for_a_stretch_that_someone_asked_for() {
    let driver = FakeDriver::new(GpuVendor::Nvidia, &["display-1"]);
    let (backend, _) = scaled(&FakeBackend::default(), &[&driver]);
    let mut not_asked = stretched("game.exe");
    not_asked.display_settings.use_driver_scaling = false;
    let mut fitted = stretched("game.exe");
    fitted.display_settings.scaling_mode = ScalingMode::Fit;
    let mut native = stretched("game.exe");
    native.display_settings.game_resolution = native.display_settings.output_resolution;

    for game in [not_asked, fitted, native] {
        let before = play(&backend, &game).await;
        assert!(before.driver_scaling.is_empty());
        // The player changes it during the game, which is not undone.
        driver.monitors.lock().unwrap()[0].1 = json!("by hand");
        backend.restore(&before).await.unwrap();
    }

    assert!(driver.writes().is_empty());
}

#[tokio::test]
async fn a_driver_that_fills_the_screen_already_is_left_alone() {
    let driver = FakeDriver::new(GpuVendor::Nvidia, &["display-1"]);
    let (backend, failures) = scaled(&FakeBackend::default(), &[&driver]);
    assert!(!backend.list_displays().await.unwrap()[0].scaling_on);

    for setting in ["full", "full on the display"] {
        driver.monitors.lock().unwrap()[0].1 = json!(setting);
        assert!(backend.list_displays().await.unwrap()[0].scaling_on);
        let before = play(&backend, &stretched("game.exe")).await;
        assert!(before.driver_scaling.is_empty());
        backend.restore(&before).await.unwrap();
    }

    assert!(driver.writes().is_empty() && failures.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_second_game_does_not_forget_the_setting_from_before_the_first() {
    let folder = TempDir::new().unwrap();
    let journal = || RecoveryJournal::new(folder.path().join("recovery.json"));
    let driver = FakeDriver::new(GpuVendor::Nvidia, &["display-1"]);
    let (backend, _) = scaled(&FakeBackend::default(), &[&driver]);
    let mut engine = AutomationEngine::with_case_sensitivity(
        backend,
        journal(),
        vec![stretched("first.exe"), stretched("second.exe")],
        ExecutableCaseSensitivity::Insensitive,
    );
    let first = ProcessInfo::new(1, "first.exe");
    let second = ProcessInfo::new(2, "second.exe");
    engine
        .reconcile(ProcessSnapshot::new(vec![first.clone()]))
        .await;
    engine
        .reconcile(ProcessSnapshot::new(vec![first, second]))
        .await;

    // The second game finds the driver as the first one left it.
    let saved = journal().load().unwrap().unwrap();
    assert_eq!(saved.driver_scaling[0].setting, json!("aspect"));
    engine.reconcile(ProcessSnapshot::new(Vec::new())).await;

    assert_eq!(driver.writes(), ["display-1=full", "display-1=aspect"]);
    assert!(journal().load().unwrap().is_none());
}

#[tokio::test]
async fn each_monitor_goes_to_the_driver_of_its_own_card() {
    let amd = FakeDriver::new(GpuVendor::Amd, &["display-1"]);
    let nvidia = FakeDriver::new(GpuVendor::Nvidia, &["display-2"]);
    let (backend, _) = scaled(&FakeBackend::default(), &[&nvidia, &amd]);

    let displays = backend.list_displays().await.unwrap();
    assert_eq!(displays[0].scaling_driver, Some(GpuVendor::Amd));

    let before = play(&backend, &stretched("game.exe")).await;
    assert_eq!(
        before.driver_scaling,
        [DriverScaling {
            vendor: GpuVendor::Amd,
            display_id: "display-1".into(),
            setting: json!("aspect"),
        }]
    );
    assert_eq!(amd.writes(), ["display-1=full"]);
    assert!(nvidia.writes().is_empty());
}

#[tokio::test]
async fn a_driver_that_fails_is_reported_and_holds_nothing_up() {
    let driver = FakeDriver::new(GpuVendor::Nvidia, &["display-1"]);
    let (backend, failures) = scaled(&FakeBackend::default(), &[&driver]);
    let game = stretched("game.exe");

    // What cannot be read cannot be put back, so it is not changed.
    driver.fail_read.store(true, Ordering::Release);
    let before = play(&backend, &game).await;
    driver.fail_read.store(false, Ordering::Release);
    assert!(before.driver_scaling.is_empty() && driver.writes().is_empty());

    driver.fail_write.store(true, Ordering::Release);
    let before = play(&backend, &game).await;
    backend.restore(&before).await.unwrap();
    assert_eq!(
        *failures.lock().unwrap(),
        [NOT_TURNED_ON, NOT_TURNED_ON, NOT_PUT_BACK]
    );
}

#[tokio::test]
async fn the_driver_waits_for_the_desktop() {
    let driver = FakeDriver::new(GpuVendor::Nvidia, &["display-1"]);
    let screen = FakeBackend::default();
    let (backend, _) = scaled(&screen, &[&driver]);
    let before = play(&backend, &stretched("game.exe")).await;

    // The recovery file stays until this works, and then both are put back.
    screen.fail_restore();
    backend.restore(&before).await.unwrap_err();
    assert_eq!(driver.writes(), ["display-1=full"]);
    screen.allow_restore();
    backend.restore(&before).await.unwrap();
    assert_eq!(driver.writes(), ["display-1=full", "display-1=aspect"]);
}

#[tokio::test]
async fn a_crash_during_the_second_of_two_games_loses_no_setting() {
    let folder = TempDir::new().unwrap();
    let journal = || RecoveryJournal::new(folder.path().join("recovery.json"));
    let driver = FakeDriver::new(GpuVendor::Nvidia, &["display-1"]);
    let screen = FakeBackend::default();
    let (backend, _) = scaled(&screen, &[&driver]);
    let mut first = stretched("first.exe");
    first.display_settings.use_driver_scaling = false;
    let second = stretched("second.exe");
    let mut engine = AutomationEngine::with_case_sensitivity(
        backend,
        journal(),
        vec![first, second],
        ExecutableCaseSensitivity::Insensitive,
    );
    let running = |names: &[&str]| {
        let programs = names.iter().zip(1..);
        ProcessSnapshot::new(
            programs
                .map(|(name, id)| ProcessInfo::new(id, *name))
                .collect(),
        )
    };
    engine.reconcile(running(&["first.exe"])).await;
    assert!(journal().load().unwrap().unwrap().driver_scaling.is_empty());
    engine
        .reconcile(running(&["first.exe", "second.exe"]))
        .await;
    assert_eq!(driver.writes(), ["display-1=full"]);

    // The app is gone. The next start only has the file.
    drop(engine);
    let saved = journal().load().unwrap().unwrap();
    scaled(&screen, &[&driver]).0.restore(&saved).await.unwrap();

    assert_eq!(driver.writes(), ["display-1=full", "display-1=aspect"]);
}

#[test]
fn files_from_before_this_option_still_load() {
    let mut game = serde_json::to_value(stretched("game.exe")).unwrap();
    let settings = game["displaySettings"].as_object_mut().unwrap();
    settings.remove("useDriverScaling").unwrap();
    let game: GameProfile = serde_json::from_value(game).unwrap();
    assert!(!game.display_settings.use_driver_scaling);

    let desktop = serde_json::to_value(support::snapshot("Desktop")).unwrap();
    assert!(desktop.get("driverScaling").is_none());
    let desktop: DisplaySnapshot = serde_json::from_value(desktop).unwrap();
    assert!(desktop.driver_scaling.is_empty());
}

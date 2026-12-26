//! Color vibrance in the graphics driver, on pretend drivers.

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
        vibrance::{DISCOVERY_FAILED, NOT_APPLIED, NOT_PUT_BACK, VibranceBackend, VibranceDriver},
    },
    domain::{DisplaySnapshot, DriverVibrance, GameProfile, GpuVendor, ScalingMode},
    error::AppError,
    process::{ExecutableCaseSensitivity, ProcessInfo, ProcessSnapshot},
    storage::RecoveryJournal,
};
use support::{FakeBackend, profile, size, snapshot};
use tempfile::TempDir;
use uuid::Uuid;

#[derive(Clone)]
struct FakeVibranceDriver {
    vendor: GpuVendor,
    monitors: Arc<Mutex<Vec<(String, Value)>>>,
    writes: Arc<Mutex<Vec<String>>>,
    fail_read: Arc<AtomicBool>,
    fail_write: Arc<AtomicBool>,
}

impl FakeVibranceDriver {
    fn new(vendor: GpuVendor, monitors: &[&str]) -> Self {
        let monitors = monitors.iter().map(|id| ((*id).into(), json!(50)));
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

    fn set(&self, id: &str, value: Value) -> Result<(), AppError> {
        if self.fail_write.load(Ordering::Acquire) {
            return Err(AppError::backend("fake", "refused", Some(-5)));
        }
        let mut monitors = self.monitors.lock().unwrap();
        let monitor = monitors.iter_mut().find(|(own, _)| own == id).unwrap();
        self.writes
            .lock()
            .unwrap()
            .push(format!("{id}={}", value.as_i64().unwrap()));
        monitor.1 = value;
        Ok(())
    }
}

impl VibranceDriver for FakeVibranceDriver {
    fn vendor(&self) -> GpuVendor {
        self.vendor
    }

    fn settings(&self) -> Result<Vec<(String, Value)>, AppError> {
        if self.fail_read.load(Ordering::Acquire) {
            return Err(AppError::backend("fake", "unreadable", Some(-6)));
        }
        Ok(self.monitors.lock().unwrap().clone())
    }

    fn set_vibrance(&self, display_id: &str, percent: u8) -> Result<(), AppError> {
        self.set(display_id, json!(i64::from(percent)))
    }

    fn put_back(&self, display_id: &str, setting: &Value) -> Result<(), AppError> {
        self.set(display_id, setting.clone())
    }
}

type Failures = Arc<Mutex<Vec<String>>>;

fn vibrant(
    screen: &FakeBackend,
    drivers: &[&FakeVibranceDriver],
) -> (VibranceBackend<FakeBackend>, Failures) {
    let failures = Failures::default();
    let heard = Arc::clone(&failures);
    let drivers = drivers
        .iter()
        .map(|driver| Box::new((*driver).clone()) as _);
    let backend = VibranceBackend::new(screen.clone(), drivers.collect(), move |error| {
        heard.lock().unwrap().push(error.code().to_owned());
    });
    (backend, failures)
}

fn game_with_vibrance(executable: &str, vibrance: Option<u8>) -> GameProfile {
    let mut game = profile(Uuid::new_v4(), executable);
    game.display_settings.game_resolution = size(2560, 1440);
    game.display_settings.output_resolution = size(2560, 1440);
    game.display_settings.scaling_mode = ScalingMode::Native;
    game.display_settings.color_vibrance = vibrance;
    game
}

async fn play(backend: &impl DisplayBackend, game: &GameProfile) -> DisplaySnapshot {
    let before = backend.snapshot(game).await.unwrap();
    backend.apply(game, &before).await.unwrap();
    before
}

#[tokio::test]
async fn only_successful_vibrance_writes_appear_in_history() {
    let driver = FakeVibranceDriver::new(GpuVendor::Nvidia, &["display-1"]);
    let (backend, _) = vibrant(&FakeBackend::default(), &[&driver]);
    let (send, heard) = std::sync::mpsc::channel();
    let backend = backend.with_outcomes(move |outcome| send.send(outcome).unwrap());
    let game = game_with_vibrance("game.exe", Some(85));
    let before = play(&backend, &game).await;
    backend.restore(&before).await.unwrap();

    driver.fail_write.store(true, Ordering::Release);
    let before = play(&backend, &game).await;
    backend.restore(&before).await.unwrap();
    driver.fail_write.store(false, Ordering::Release);
    let before = play(&backend, &game_with_vibrance("game.exe", None)).await;
    backend.restore(&before).await.unwrap();

    assert_eq!(
        heard.try_iter().collect::<Vec<_>>(),
        [
            DriverOutcome::VibranceChanged,
            DriverOutcome::VibranceRestored
        ]
    );
}

#[tokio::test]
async fn the_driver_changes_vibrance_during_a_game_and_puts_it_back_after_it() {
    let driver = FakeVibranceDriver::new(GpuVendor::Nvidia, &["display-1", "display-2"]);
    let screen = FakeBackend::default();
    let (backend, failures) = vibrant(&screen, &[&driver]);
    let game = game_with_vibrance("game.exe", Some(85));

    let before = play(&backend, &game).await;
    assert_eq!(driver.writes(), ["display-1=85"]);
    backend.restore(&before).await.unwrap();

    assert_eq!(driver.writes(), ["display-1=85", "display-1=50"]);
    assert_eq!(screen.calls().len(), 3);
    assert!(failures.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_driver_is_left_alone_when_vibrance_is_unchanged() {
    let driver = FakeVibranceDriver::new(GpuVendor::Nvidia, &["display-1"]);
    let (backend, _) = vibrant(&FakeBackend::default(), &[&driver]);
    let game = game_with_vibrance("game.exe", None);

    let before = play(&backend, &game).await;
    assert!(before.driver_vibrance.is_empty());
    driver.monitors.lock().unwrap()[0].1 = json!(70);
    backend.restore(&before).await.unwrap();

    assert!(driver.writes().is_empty());
}

#[tokio::test]
async fn each_monitor_uses_the_vibrance_driver_of_its_own_card() {
    let amd = FakeVibranceDriver::new(GpuVendor::Amd, &["display-1"]);
    let nvidia = FakeVibranceDriver::new(GpuVendor::Nvidia, &["display-2"]);
    let (backend, _) = vibrant(&FakeBackend::default(), &[&nvidia, &amd]);

    let displays = backend.list_displays().await.unwrap();
    assert_eq!(displays[0].vibrance_driver, Some(GpuVendor::Amd));

    let before = play(&backend, &game_with_vibrance("game.exe", Some(75))).await;
    assert_eq!(
        before.driver_vibrance,
        [DriverVibrance {
            vendor: GpuVendor::Amd,
            display_id: "display-1".into(),
            setting: json!(50),
        }]
    );
    assert_eq!(amd.writes(), ["display-1=75"]);
    assert!(nvidia.writes().is_empty());
}

#[tokio::test]
async fn a_vibrance_driver_that_fails_is_reported_and_holds_nothing_up() {
    let driver = FakeVibranceDriver::new(GpuVendor::Nvidia, &["display-1"]);
    let (backend, failures) = vibrant(&FakeBackend::default(), &[&driver]);
    let game = game_with_vibrance("game.exe", Some(90));

    driver.fail_read.store(true, Ordering::Release);
    let displays = backend.list_displays().await.unwrap();
    assert_eq!(displays[0].vibrance_driver, None);
    let before = play(&backend, &game).await;
    driver.fail_read.store(false, Ordering::Release);
    assert!(before.driver_vibrance.is_empty() && driver.writes().is_empty());

    driver.fail_write.store(true, Ordering::Release);
    let before = play(&backend, &game).await;
    backend.restore(&before).await.unwrap();
    assert_eq!(
        *failures.lock().unwrap(),
        [DISCOVERY_FAILED, NOT_APPLIED, NOT_APPLIED, NOT_PUT_BACK]
    );
}

#[tokio::test]
async fn the_vibrance_driver_waits_for_the_desktop() {
    let driver = FakeVibranceDriver::new(GpuVendor::Nvidia, &["display-1"]);
    let screen = FakeBackend::default();
    let (backend, _) = vibrant(&screen, &[&driver]);
    let before = play(&backend, &game_with_vibrance("game.exe", Some(100))).await;

    screen.fail_restore();
    backend.restore(&before).await.unwrap_err();
    assert_eq!(driver.writes(), ["display-1=100"]);
    screen.allow_restore();
    backend.restore(&before).await.unwrap();
    assert_eq!(driver.writes(), ["display-1=100", "display-1=50"]);
}

#[tokio::test]
async fn a_crash_during_the_second_of_two_games_loses_no_vibrance_setting() {
    let folder = TempDir::new().unwrap();
    let journal = || RecoveryJournal::new(folder.path().join("recovery.json"));
    let driver = FakeVibranceDriver::new(GpuVendor::Nvidia, &["display-1"]);
    let screen = FakeBackend::default();
    let (backend, _) = vibrant(&screen, &[&driver]);
    let first = game_with_vibrance("first.exe", None);
    let second = game_with_vibrance("second.exe", Some(80));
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
    assert!(
        journal()
            .load()
            .unwrap()
            .unwrap()
            .driver_vibrance
            .is_empty()
    );
    engine
        .reconcile(running(&["first.exe", "second.exe"]))
        .await;
    assert_eq!(driver.writes(), ["display-1=80"]);

    drop(engine);
    let saved = journal().load().unwrap().unwrap();
    vibrant(&screen, &[&driver])
        .0
        .restore(&saved)
        .await
        .unwrap();
    assert_eq!(driver.writes(), ["display-1=80", "display-1=50"]);
}

#[test]
fn saved_profiles_and_snapshots_without_vibrance_still_load() {
    let mut json = serde_json::to_value(game_with_vibrance("game.exe", Some(75))).unwrap();
    let settings = json["displaySettings"].as_object_mut().unwrap();
    settings.remove("colorVibrance").unwrap();
    let game: GameProfile = serde_json::from_value(json).unwrap();
    assert_eq!(game.display_settings.color_vibrance, None);

    let desktop = serde_json::to_value(snapshot("before")).unwrap();
    assert!(desktop.get("driverVibrance").is_none());
    let desktop: DisplaySnapshot = serde_json::from_value(desktop).unwrap();
    assert!(desktop.driver_vibrance.is_empty());
}

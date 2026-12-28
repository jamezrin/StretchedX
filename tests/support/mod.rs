//! A display that only remembers what it was asked to do, and what tests need around it.
#![allow(dead_code, reason = "each test file uses a part of this")]

pub mod screen;

use std::{
    collections::BTreeSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use chrono::Utc;
use futures::{StreamExt as _, channel::mpsc};
use gpui::{AppContext as _, Entity, TestAppContext};
use serde_json::json;
use stretchedx_lib::{
    app::{AppPaths, AppService, BackendDescriptor, EventSink},
    backend::{
        DisplayBackend,
        choice::{Choice, SAVED_BY_ANOTHER, Way},
        gamescope::GamescopeBackend,
    },
    domain::{
        AutomationRules, BackendCapabilities, Display, DisplayMode, DisplaySettings,
        DisplaySnapshot, ExecutableMatcher, Game, GameProfile, Resolution, SCHEMA_VERSION,
        ScalingMode,
    },
    error::AppError,
    process::{InFront, ProcessInfo, ProcessSnapshot, ProcessSource},
    storage::{AppConfigV1, ProfileStore},
    ui::model::{Command, CommandSink, Model, System},
};
use tempfile::TempDir;
use uuid::Uuid;

#[derive(Clone, Default)]
pub struct FakeBackend {
    pub calls: Arc<Mutex<Vec<String>>>,
    pub applied: Arc<Mutex<Vec<DisplaySettings>>>,
    pub required_journal: Option<std::path::PathBuf>,
    pub fail_apply: Arc<AtomicBool>,
    pub fail_restore: Arc<AtomicBool>,
    /// The saved desktop belongs to monitors that are not connected.
    pub other_monitors: Arc<AtomicBool>,
    pub capabilities: Option<BackendCapabilities>,
    /// What Linux has instead of a display that can be switched.
    pub gamescope: Option<GamescopeBackend>,
    /// What the app was told this is, or none to be a test.
    pub descriptor: Option<BackendDescriptor>,
    /// What someone can choose instead of this.
    pub alternative: Option<Box<FakeBackend>>,
    /// What this calls the desktops it saves, or none to be like every other.
    pub saves_as: Option<&'static str>,
    /// Why this computer cannot be used at all.
    pub unavailable: Option<AppError>,
    /// The monitors that are connected, or none to get a plain one.
    pub displays: Arc<Mutex<Option<Vec<Display>>>>,
    pub looks: Arc<AtomicUsize>,
}

impl FakeBackend {
    pub fn with_displays(displays: Vec<Display>) -> Self {
        let backend = Self::default();
        backend.connect(displays);
        backend
    }

    pub fn connect(&self, displays: Vec<Display>) {
        *self.displays.lock().unwrap() = Some(displays);
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    pub fn count(&self, call: &str) -> usize {
        self.calls().iter().filter(|made| *made == call).count()
    }

    pub fn fail_restore(&self) {
        self.fail_restore.store(true, Ordering::Release);
    }

    pub fn change_monitors(&self, changed: bool) {
        self.other_monitors.store(changed, Ordering::Release);
    }

    pub fn allow_restore(&self) {
        self.fail_restore.store(false, Ordering::Release);
    }
}

#[async_trait]
impl DisplayBackend for FakeBackend {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        if let Some(gamescope) = &self.gamescope {
            return DisplayBackend::capabilities(gamescope).await;
        }
        Ok(self
            .capabilities
            .clone()
            .unwrap_or_else(BackendCapabilities::all))
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        let connected = self.displays.lock().unwrap().clone();
        self.looks.fetch_add(1, Ordering::AcqRel);
        if let Some(error) = &self.unavailable {
            return Err(error.clone());
        }
        if let Some(displays) = connected {
            if displays.is_empty() && self.gamescope.is_some() {
                return Err(AppError::unsupported(
                    "unsupported_display_enumeration",
                    "Your monitors could not be detected.",
                ));
            }
            return Ok(displays);
        }
        Ok(vec![Display {
            id: "display-1".into(),
            name: "Test Display".into(),
            native_resolution: Resolution::new(2560, 1440)?,
            current_mode: DisplayMode::new(Resolution::new(2560, 1440)?, 240_000)?,
            available_modes: vec![DisplayMode::new(Resolution::new(2560, 1440)?, 240_000)?],
            primary: true,
            position: None,
            scaling_driver: None,
            scaling_on: false,
            vibrance_driver: None,
            size_driver: None,
            hdr: None,
            vrr: None,
        }])
    }

    async fn snapshot(&self, _profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        self.calls.lock().unwrap().push("snapshot".into());
        let mut saved = snapshot("Desktop before Stretched X");
        if let Some(name) = self.saves_as {
            saved.backend_id = name.into();
        }
        Ok(saved)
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
        if let Some(path) = &self.required_journal {
            let saved = stretchedx_lib::storage::RecoveryJournal::new(path)
                .load()
                .unwrap()
                .unwrap();
            assert_eq!(saved.summary, _before.summary);
        }
        if self.fail_apply.load(Ordering::Acquire) {
            return Err(AppError::backend(
                "fake_apply_failed",
                "The fake apply failed.",
                None,
            ));
        }
        self.applied
            .lock()
            .unwrap()
            .push(profile.display_settings.clone());
        Ok(())
    }

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        if self.saves_as.unwrap_or("fake") != snapshot.backend_id {
            return Err(AppError::validation(SAVED_BY_ANOTHER, "It is not mine."));
        }
        self.calls
            .lock()
            .unwrap()
            .push(format!("restore:{}", snapshot.summary));
        if self.other_monitors.load(Ordering::Acquire) {
            return Err(AppError::validation(
                "unsafe_windows_restore_topology",
                "The saved Windows topology cannot be safely restored: the set of monitors changed",
            ));
        }
        if self.fail_restore.load(Ordering::Acquire) {
            return Err(AppError::backend(
                "fake_restore_failed",
                "The fake restore failed.",
                None,
            ));
        }
        Ok(())
    }

    fn launch_options(&self, settings: &DisplaySettings) -> Result<String, AppError> {
        match &self.gamescope {
            Some(gamescope) => DisplayBackend::launch_options(gamescope, settings),
            None => panic!("only Gamescope has launch options"),
        }
    }
}

/// The real service on a pretend display, and on the other one if there is a choice.
pub async fn service_on(
    paths: AppPaths,
    mut backend: FakeBackend,
    events: Arc<dyn EventSink>,
) -> Result<AppService, AppError> {
    let alternative = match backend.alternative.take() {
        Some(other) => Some(way(*other).await?),
        None => None,
    };
    let choice = Choice::new(way(backend).await?, alternative);
    AppService::with_choice(paths, choice, events).await
}

async fn way(backend: FakeBackend) -> Result<Way, AppError> {
    let descriptor = backend.descriptor.clone();
    let descriptor = descriptor.unwrap_or_else(|| BackendDescriptor::test("Fake display backend"));
    Way::new(Arc::new(backend), descriptor).await
}

/// What `gamescope --help` says about the options that matter here.
pub const GAMESCOPE_HELP: &str = "
  -W, --output-width             output width
  -H, --output-height            output height
  -w, --nested-width             game width
  -h, --nested-height            game height
  -r, --nested-refresh           game refresh rate (frames per second)
  -S, --scaler                   upscaler type (auto, integer, fit, fill, stretch)
  -f, --fullscreen               make the window fullscreen
";

/// Linux with these monitors. Without any, they could not be detected.
pub fn gamescope(displays: Vec<Display>) -> FakeBackend {
    FakeBackend {
        gamescope: Some(GamescopeBackend::from_help(GAMESCOPE_HELP)),
        ..FakeBackend::with_displays(displays)
    }
}

/// A busy machine: unrelated processes start and stop on every single poll.
#[derive(Default)]
pub struct BusySource {
    pub running: Mutex<BTreeSet<&'static str>>,
    /// The program in front, or none where that is not told.
    pub in_front: Mutex<Option<&'static str>>,
    pub polls: AtomicUsize,
    pub failing: AtomicBool,
}

impl BusySource {
    pub fn start(&self, executable: &'static str) {
        self.running.lock().unwrap().insert(executable);
    }

    /// Goes to this program's window. One that does not run stands for the rest of the desktop.
    pub fn go_to(&self, executable: &'static str) {
        *self.in_front.lock().unwrap() = Some(executable);
    }

    pub fn stop(&self, executable: &'static str) {
        self.running.lock().unwrap().remove(executable);
    }
}

#[async_trait]
impl ProcessSource for BusySource {
    async fn snapshot(&self) -> Result<ProcessSnapshot, AppError> {
        let poll = self.polls.fetch_add(1, Ordering::AcqRel) as u32;
        if self.failing.load(Ordering::Acquire) {
            return Err(AppError::backend(
                "process_list_failed",
                "The fake process list failed.",
                None,
            ));
        }
        let mut processes = vec![ProcessInfo::new(10_000 + poll, "unrelated.exe")];
        for (index, executable) in self.running.lock().unwrap().iter().enumerate() {
            processes.push(ProcessInfo::new(index as u32 + 1, *executable));
        }
        let in_front = match *self.in_front.lock().unwrap() {
            None => InFront::NotTold,
            Some(name) => {
                let mut processes = processes.iter();
                let front = processes.find(|process| process.executable == name);
                front.map_or(InFront::Process(9_999), |process| {
                    InFront::Process(process.pid)
                })
            }
        };
        Ok(ProcessSnapshot::new(processes).with_in_front(in_front))
    }
}

pub fn snapshot(summary: &str) -> DisplaySnapshot {
    DisplaySnapshot {
        schema_version: SCHEMA_VERSION,
        backend_id: "fake".into(),
        captured_at: Utc::now(),
        payload: json!({ "mode": "desktop" }),
        summary: summary.into(),
        driver_scaling: Vec::new(),
        driver_vibrance: Vec::new(),
        hdr: Vec::new(),
        vrr: Vec::new(),
        added_sizes: Vec::new(),
    }
}

pub fn profile(id: Uuid, executable: &str) -> GameProfile {
    GameProfile {
        preset_id: None,
        preset_name: "Default".into(),
        presets: Vec::new(),
        schema_version: SCHEMA_VERSION,
        id,
        game: Game {
            id,
            name: "Example Game".into(),
            steam_app_id: Some(252_490),
            executable_matchers: vec![ExecutableMatcher {
                executable_name: executable.into(),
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

pub fn size(width: u32, height: u32) -> Resolution {
    Resolution::new(width, height).unwrap()
}

/// A monitor that runs all of `sizes` at 144 Hz. The first one is its own.
pub fn display(id: &str, name: &str, sizes: &[(u32, u32)]) -> Display {
    let modes: Vec<DisplayMode> = sizes
        .iter()
        .map(|(width, height)| DisplayMode::new(size(*width, *height), 144_000).unwrap())
        .collect();
    Display {
        id: id.into(),
        name: name.into(),
        native_resolution: modes[0].resolution,
        current_mode: modes[0],
        available_modes: modes,
        primary: id == "display-1",
        position: None,
        scaling_driver: None,
        scaling_on: false,
        vibrance_driver: None,
        size_driver: None,
        hdr: None,
        vrr: None,
    }
}

/// The app without its window: the real service on a pretend display, in a folder of its own.
pub struct TestApp {
    pub model: Entity<Model>,
    pub service: AppService,
    pub programs: Arc<BusySource>,
    pub folder: TempDir,
    pub runtime: tokio::runtime::Runtime,
}

/// A system that starts the app whenever it is asked to.
pub fn system() -> System {
    System {
        set_autostart: |_| Ok(()),
        ..System::default()
    }
}

pub fn app(backend: FakeBackend, profiles: Vec<GameProfile>, cx: &mut TestAppContext) -> TestApp {
    app_in(TempDir::new().unwrap(), backend, profiles, system(), cx)
}

pub fn app_in(
    folder: TempDir,
    backend: FakeBackend,
    profiles: Vec<GameProfile>,
    system: System,
    cx: &mut TestAppContext,
) -> TestApp {
    let (app, mut commands) = start(folder, backend, profiles, system, cx);
    // The window's loop, without a window.
    let model = app.model.downgrade();
    cx.spawn(async move |mut cx| {
        while let Some(command) = commands.next().await {
            if let Command::Event(event) = command
                && model
                    .update(&mut cx, |model, cx| model.handle(event, cx))
                    .is_err()
            {
                break;
            }
        }
    })
    .detach();
    app
}

fn start(
    folder: TempDir,
    backend: FakeBackend,
    profiles: Vec<GameProfile>,
    system: System,
    cx: &mut TestAppContext,
) -> (TestApp, mpsc::UnboundedReceiver<Command>) {
    cx.executor().allow_parking();
    let paths = AppPaths::in_directory(folder.path());
    ProfileStore::new(paths.profiles_path())
        .save(&AppConfigV1 {
            profiles,
            ..AppConfigV1::default()
        })
        .unwrap();
    if !paths.settings_path().exists() {
        // As fast as it goes, so tests that wait for a game are quick.
        std::fs::write(paths.settings_path(), r#"{"watcherPollIntervalMs": 100}"#).unwrap();
    }

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let (sender, commands) = mpsc::unbounded();
    let service = runtime
        .block_on(service_on(
            paths,
            backend,
            Arc::new(CommandSink(sender.clone())),
        ))
        .unwrap();
    let model = cx.new(|cx| {
        Model::new(
            service.clone(),
            runtime.handle().clone(),
            sender,
            system,
            cx,
        )
    });
    let app = TestApp {
        model,
        service,
        programs: Arc::default(),
        folder,
        runtime,
    };
    (app, commands)
}

impl TestApp {
    /// Waits until this is so and nothing is changing the screen any more, because until then the
    /// app takes no other request to change it.
    pub async fn until(&self, cx: &mut TestAppContext, what: impl Fn(&Model) -> bool) {
        let model = self.model.clone();
        self.wait(cx, |cx| {
            model.read_with(cx, |model, _| !model.busy() && what(model))
        })
        .await;
    }

    /// Waits for real work on the other threads.
    pub async fn wait(
        &self,
        cx: &mut TestAppContext,
        mut what: impl FnMut(&mut TestAppContext) -> bool,
    ) {
        let begin = Instant::now();
        while begin.elapsed() < Duration::from_secs(5) {
            if what(cx) {
                return;
            }
            let pause = self
                .runtime
                .spawn(async { tokio::time::sleep(Duration::from_millis(1)).await });
            pause.await.unwrap();
        }
        panic!("waited 5 seconds in vain");
    }

    pub async fn ready(&self, cx: &mut TestAppContext) {
        self.until(cx, |model| model.ready()).await;
    }

    /// Starts watching for games. `programs` are the ones that run.
    pub fn watch(&self) {
        self.runtime
            .block_on(self.service.start_automation(self.programs.clone()))
            .unwrap();
    }

    pub fn on_disk(&self) -> Vec<GameProfile> {
        let paths = AppPaths::in_directory(self.folder.path());
        ProfileStore::new(paths.profiles_path())
            .load()
            .unwrap()
            .profiles
    }
}

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use tokio::{
    sync::{Mutex, Notify, RwLock, watch},
    task::JoinHandle,
    time,
};
use uuid::Uuid;

#[cfg(target_os = "windows")]
use crate::backend::{scaling::ScaledBackend, sizes::SizedBackend, vibrance::VibranceBackend};
use crate::{
    automation::{AutomationEngine, AutomationEvent},
    backend::{
        DisplayBackend,
        choice::{Choice, RecoveryIssue, Way, deferred},
        does_not_fit,
    },
    domain::{BackendCapabilities, Display, DisplaySettings, DisplaySnapshot, GameProfile},
    error::AppError,
    integrations::{
        steam::{SteamDiscovery, SteamGame},
        steam_icon::find_icon,
    },
    observability,
    process::{ProcessSnapshot, ProcessSource, ProcessWatcher},
    programs::{self, Program},
    settings::{AppSettings, Pause, SettingsStore},
    storage::{AppConfigV1, PictureStore, ProfileStore, RecoveryJournal, load_or_reset},
    switching::{NotSwitched, switch},
};
#[cfg(not(target_os = "windows"))]
use {crate::backend::choice::SAVED_BY_ANOTHER, async_trait::async_trait};

pub const TEST_DURATION: Duration = Duration::from_secs(15);
/// The process list can fail for a moment. Only a lasting failure is worth telling the user about.
const FAILED_POLLS_TO_REPORT: u32 = 5;

#[derive(Clone, Debug)]
pub struct AppPaths {
    profiles: PathBuf,
    recovery: PathBuf,
    settings: PathBuf,
    pictures: PathBuf,
    logs: PathBuf,
}

impl AppPaths {
    /// The folder with all of this app's data. It is named after the app's identifier, which must
    /// never change: people's games are in there.
    pub fn standard() -> Result<PathBuf, AppError> {
        dirs::config_dir()
            .map(|directory| directory.join("com.jamezrin.stretchedx"))
            .ok_or_else(|| {
                AppError::storage(
                    "data_folder_not_found",
                    "Your user profile has no folder for app settings.",
                )
            })
    }

    pub fn in_directory(directory: impl AsRef<Path>) -> Self {
        let directory = directory.as_ref();
        Self {
            profiles: directory.join("profiles.json"),
            recovery: directory.join("recovery.json"),
            settings: directory.join("settings.json"),
            pictures: directory.join("pictures"),
            logs: observability::log_directory(directory),
        }
    }

    pub fn profiles_path(&self) -> &Path {
        &self.profiles
    }

    pub fn recovery_path(&self) -> &Path {
        &self.recovery
    }

    pub fn settings_path(&self) -> &Path {
        &self.settings
    }

    pub fn pictures_path(&self) -> &Path {
        &self.pictures
    }

    pub fn logs_path(&self) -> &Path {
        &self.logs
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendKind {
    WindowsNative,
    Gnome,
    Plasma,
    Gamescope,
    Unsupported,
    Test,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendDescriptor {
    pub kind: BackendKind,
    pub name: String,
}

impl BackendDescriptor {
    pub fn test(name: impl Into<String>) -> Self {
        Self {
            kind: BackendKind::Test,
            name: name.into(),
        }
    }
}

#[cfg(not(target_os = "windows"))]
#[derive(Clone)]
struct UnavailableBackend {
    error: AppError,
}

#[cfg(not(target_os = "windows"))]
#[async_trait]
impl DisplayBackend for UnavailableBackend {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        Ok(BackendCapabilities::none())
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        Err(self.error.clone())
    }

    async fn snapshot(&self, _profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        Err(self.error.clone())
    }

    async fn apply(
        &self,
        _profile: &GameProfile,
        _before: &DisplaySnapshot,
    ) -> Result<(), AppError> {
        Err(self.error.clone())
    }

    async fn restore(&self, _snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        Err(AppError::validation(
            SAVED_BY_ANOTHER,
            "The backend that saved this desktop is not available.",
        ))
    }
}

/// Launch options are the standard on Linux, because they work on every desktop and leave it alone.
#[cfg(target_os = "linux")]
fn launch_options() -> (Arc<dyn DisplayBackend>, BackendDescriptor) {
    use crate::backend::gamescope::GamescopeBackend;

    match GamescopeBackend::probe() {
        Ok(backend) => (
            Arc::new(backend),
            BackendDescriptor {
                kind: BackendKind::Gamescope,
                name: "Gamescope launch wrapping".into(),
            },
        ),
        Err(error) => {
            let name = format!("Gamescope unavailable: {}", error.message);
            (
                Arc::new(UnavailableBackend { error }),
                BackendDescriptor {
                    kind: BackendKind::Unsupported,
                    name,
                },
            )
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum RecoveryState {
    None,
    Pending { summary: String },
    Active { summary: String },
    Failed { error: AppError },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppStatus {
    pub backend: BackendDescriptor,
    pub capabilities: BackendCapabilities,
    pub switching: Option<crate::settings::Switching>,
    pub recovery_issue: Option<RecoveryIssue>,
    /// Automation is waiting, because the desktop has to be restored first.
    pub automation_paused: bool,
    /// Separate from recovery and tests. Resuming must never clear either safety stop.
    pub user_pause: Option<Pause>,
    pub running_profile_ids: BTreeSet<Uuid>,
    pub pending_launch: Option<Uuid>,
    pub active_profile_ids: BTreeSet<Uuid>,
    pub recovery: RecoveryState,
    /// Putting the desktop back was tried and did not work, so the screen may still be changed.
    pub restore_failed: bool,
    /// Restoring failed because other monitors are connected than when the desktop was saved.
    pub does_not_fit: bool,
    pub startup_errors: Vec<AppError>,
    pub test_seconds_remaining: Option<u8>,
    pub shutting_down: bool,
}

impl AppStatus {
    pub fn switch_before_launching(&self, game: &GameProfile) -> bool {
        self.capabilities.physical_switching
            && self.capabilities.snapshot_restoration
            && game.enabled
            && !game.paused()
            && self.user_pause.is_none()
            && game.automation_rules.switch_before_launching
    }

    /// Whether games only get launch options, because the screen itself is never switched.
    pub fn launch_only(&self) -> bool {
        self.capabilities.launch_only()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Activity {
    Detected(Uuid),
    Driver(crate::backend::DriverOutcome),
    TestStarted(Uuid),
    TestFailed(Uuid, AppError),
    DesktopRestored,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AppEvent {
    Activity(Activity),
    Status(AppStatus),
    Automation(AutomationEvent),
    TestCountdown {
        profile_id: Uuid,
        seconds_remaining: u8,
    },
    Critical(AppError),
    /// The graphics driver's own scaling could not be changed. The screen is switched or put back
    /// all the same.
    DriverScaling(AppError),
    /// The graphics driver's color vibrance could not be changed. The screen is switched or put
    /// back all the same.
    DriverVibrance(AppError),
    Vrr(AppError),
    /// A size could not be taken out of the graphics driver again. The screen is back all the same.
    DriverSize(AppError),
    /// A display change left behind by an unclean exit was undone while starting.
    DesktopRecovered,
}

pub trait EventSink: Send + Sync {
    fn emit(&self, event: AppEvent);
}

#[derive(Default)]
pub struct NoopEventSink;

impl EventSink for NoopEventSink {
    fn emit(&self, _event: AppEvent) {}
}

/// The games that can be added, and what went wrong while looking for them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoundGames {
    pub running: Vec<Program>,
    pub steam: Vec<SteamGame>,
    pub installed: Vec<crate::integrations::launchers::InstalledGame>,
    /// The icons that Steam has of its games, as JPEG files, by their numbers.
    pub steam_icons: BTreeMap<u32, Vec<u8>>,
    pub errors: Vec<AppError>,
}

impl FoundGames {
    /// Looks for programs that are running now, and for installed games.
    pub fn look() -> Self {
        let roots = SteamDiscovery::standard_roots();
        let mut found = Self::from_sources(SteamDiscovery::scan(&roots), programs::running);
        let installed = crate::integrations::launchers::standard();
        if installed.ambiguous {
            found.errors.push(AppError::validation(
                "ambiguous_launcher_id",
                "More than one installation has the same launcher ID.",
            ));
        }
        let app_ids = found.steam.iter().map(|game| game.app_id);
        let steam_icons = app_ids.filter_map(|id| Some((id, find_icon(&roots, id)?)));
        Self {
            installed: installed.games,
            steam_icons: steam_icons.collect(),
            ..found
        }
    }

    /// Keeps whatever was found when one of the sources fails.
    pub fn from_sources(
        steam: Result<Vec<SteamGame>, AppError>,
        running: impl FnOnce(&[SteamGame]) -> Result<Vec<Program>, AppError>,
    ) -> Self {
        let mut errors = Vec::new();
        let steam = steam.unwrap_or_else(|error| {
            errors.push(error);
            Vec::new()
        });
        let running = running(&steam).unwrap_or_else(|error| {
            errors.push(error);
            Vec::new()
        });
        Self {
            running,
            steam,
            errors,
            ..Self::default()
        }
    }
}

struct RuntimeStatus {
    automation_paused: bool,
    running_profile_ids: BTreeSet<Uuid>,
    pending_launch: Option<Uuid>,
    active_profile_ids: BTreeSet<Uuid>,
    recovery: RecoveryState,
    restore_failed: bool,
    does_not_fit: bool,
    recovery_issue: Option<RecoveryIssue>,
    startup_errors: Vec<AppError>,
    test_seconds_remaining: Option<u8>,
}

enum ActiveChangeKind {
    /// A test that was kept, so that it does not end by itself any more.
    Kept,
    Test {
        token: Uuid,
        deadline: time::Instant,
    },
}

struct ActiveChange {
    profile_id: Uuid,
    baseline: DisplaySnapshot,
    kind: ActiveChangeKind,
    cancel: Option<watch::Sender<bool>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RestoreReason {
    /// A crash left the desktop changed. A game that is still running is switched again.
    Startup,
    /// The user wants their desktop now, so running games are left alone until they start again.
    User,
    Confirmed,
    LaunchEnded,
    TestEnded,
    Pause,
    Shutdown,
}

struct AutomationTask {
    cancel: watch::Sender<bool>,
    handle: JoinHandle<()>,
    source: Arc<dyn ProcessSource>,
}

struct TestSession {
    profile_id: Uuid,
    token: Uuid,
    cancelled: watch::Receiver<bool>,
}

struct ShutdownState {
    next_generation: u64,
    running_generation: Option<u64>,
    results: std::collections::BTreeMap<u64, Result<(), AppError>>,
}

struct AppServiceInner {
    paths: AppPaths,
    backend: Choice,
    events: Arc<dyn EventSink>,
    profile_gate: Mutex<()>,
    display_gate: Mutex<()>,
    settings: RwLock<AppSettings>,
    status: RwLock<RuntimeStatus>,
    active_change: Mutex<Option<ActiveChange>>,
    engine: Mutex<Option<AutomationEngine<Choice>>>,
    /// Bumped whenever profiles or the engine change, so the watcher re-reports running games.
    automation_epoch: AtomicU64,
    automation_task: Mutex<Option<AutomationTask>>,
    /// Waits here while there is nothing to watch for.
    idle_source: Mutex<Option<Arc<dyn ProcessSource>>>,
    test_task: Mutex<Option<JoinHandle<()>>>,
    close_to_tray: AtomicBool,
    shutting_down: AtomicBool,
    shutdown_complete: AtomicBool,
    shutdown_source: Mutex<Option<Arc<dyn ProcessSource>>>,
    shutdown_state: StdMutex<ShutdownState>,
    shutdown_notify: Notify,
}

#[derive(Clone)]
pub struct AppService {
    inner: Arc<AppServiceInner>,
}

impl AppService {
    pub async fn from_platform(
        paths: AppPaths,
        events: Arc<dyn EventSink>,
    ) -> Result<Self, AppError> {
        #[cfg(target_os = "windows")]
        {
            let drivers = crate::backend::windows::drivers();
            let outcomes = Arc::clone(&events);
            let record =
                move |outcome| outcomes.emit(AppEvent::Activity(Activity::Driver(outcome)));
            let size_failures = Arc::clone(&events);
            let sized = SizedBackend::new(
                crate::backend::windows::WindowsDisplayBackend::new(),
                drivers.sizes,
                move |error| size_failures.emit(AppEvent::DriverSize(error)),
            );
            let scaling_failures = Arc::clone(&events);
            let scaled = ScaledBackend::new(sized, drivers.scaling, move |error| {
                scaling_failures.emit(AppEvent::DriverScaling(error))
            })
            .with_outcomes(record.clone());
            let vibrance_failures = Arc::clone(&events);
            let backend = VibranceBackend::new(scaled, drivers.vibrance, move |error| {
                vibrance_failures.emit(AppEvent::DriverVibrance(error));
            })
            .with_outcomes(record);
            let backend =
                crate::backend::hdr::HdrBackend::new(backend, crate::backend::windows::WindowsHdr);
            let warnings = events.clone();
            let backend =
                crate::backend::vrr::VrrBackend::new(backend, drivers.vrr, move |error| {
                    warnings.emit(AppEvent::Vrr(error))
                });
            Self::new(
                paths,
                Arc::new(backend),
                BackendDescriptor {
                    kind: BackendKind::WindowsNative,
                    name: "Windows DisplayConfig".into(),
                },
                events,
            )
            .await
        }
        #[cfg(target_os = "linux")]
        {
            let (backend, descriptor) = launch_options();
            let standard = Way::new(backend, descriptor).await?;
            let warnings = events.clone();
            let choice =
                Choice::linux(standard, move |error| warnings.emit(AppEvent::Vrr(error))).await?;
            Self::with_choice(paths, choice, events).await
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        {
            let error = AppError::unsupported(
                "unsupported_platform",
                "Stretched X v0.1 supports Windows display switching and Linux Gamescope launch wrapping.",
            );
            Self::new(
                paths,
                Arc::new(UnavailableBackend {
                    error: error.clone(),
                }),
                BackendDescriptor {
                    kind: BackendKind::Unsupported,
                    name: "Unsupported platform".into(),
                },
                events,
            )
            .await
        }
    }

    pub async fn new(
        paths: AppPaths,
        backend: Arc<dyn DisplayBackend>,
        descriptor: BackendDescriptor,
        events: Arc<dyn EventSink>,
    ) -> Result<Self, AppError> {
        let only = Way::new(backend, descriptor).await?;
        Self::with_choice(paths, Choice::new(only, None), events).await
    }

    /// Starts in the way that the settings ask for.
    pub async fn with_choice(
        paths: AppPaths,
        backend: Choice,
        events: Arc<dyn EventSink>,
    ) -> Result<Self, AppError> {
        // Recovery is safety-critical and must remain available even when an
        // unrelated configuration document is malformed.
        let (recovery_state, automation_paused, recovery_error) =
            match RecoveryJournal::new(paths.recovery_path()).load() {
                Ok(Some(snapshot)) => (
                    RecoveryState::Pending {
                        summary: snapshot.summary,
                    },
                    true,
                    None,
                ),
                Ok(None) => (RecoveryState::None, false, None),
                Err(error) => (
                    RecoveryState::Failed {
                        error: error.clone(),
                    },
                    true,
                    Some(error),
                ),
            };
        let mut startup_errors = recovery_error.into_iter().collect::<Vec<_>>();
        let store = ProfileStore::new(paths.profiles_path());
        let (config, errors): (AppConfigV1, _) =
            load_or_reset(|| store.load(), |empty| store.save(empty)).await;
        startup_errors.extend(errors);
        let store = SettingsStore::new(paths.settings_path());
        let (mut settings, errors): (AppSettings, _) =
            load_or_reset(|| store.load(), |standard| store.save(standard)).await;
        startup_errors.extend(errors);
        settings.user_pause = settings.user_pause.filter(|pause| pause.active());
        let close_to_tray = settings.close_to_tray;
        backend.select(&settings, paths.settings_path(), automation_paused);
        let engine = AutomationEngine::new(
            backend.clone(),
            RecoveryJournal::new(paths.recovery_path()),
            config.profiles,
        );
        let service = Self {
            inner: Arc::new(AppServiceInner {
                paths,
                backend,
                events,
                profile_gate: Mutex::new(()),
                display_gate: Mutex::new(()),
                settings: RwLock::new(settings),
                status: RwLock::new(RuntimeStatus {
                    automation_paused,
                    running_profile_ids: BTreeSet::new(),
                    pending_launch: None,
                    active_profile_ids: BTreeSet::new(),
                    recovery: recovery_state,
                    restore_failed: false,
                    does_not_fit: false,
                    recovery_issue: None,
                    startup_errors: startup_errors.clone(),
                    test_seconds_remaining: None,
                }),
                active_change: Mutex::new(None),
                engine: Mutex::new(Some(engine)),
                automation_epoch: AtomicU64::new(0),
                automation_task: Mutex::new(None),
                idle_source: Mutex::new(None),
                test_task: Mutex::new(None),
                close_to_tray: AtomicBool::new(close_to_tray),
                shutting_down: AtomicBool::new(false),
                shutdown_complete: AtomicBool::new(false),
                shutdown_source: Mutex::new(None),
                shutdown_state: StdMutex::new(ShutdownState {
                    next_generation: 1,
                    running_generation: None,
                    results: std::collections::BTreeMap::new(),
                }),
                shutdown_notify: Notify::new(),
            }),
        };
        for error in startup_errors {
            service.inner.events.emit(AppEvent::Critical(error));
        }
        service.emit_status().await;
        Ok(service)
    }

    pub async fn get_status(&self) -> AppStatus {
        let user_pause = self.inner.settings.read().await.user_pause;
        let status = self.inner.status.read().await;
        AppStatus {
            user_pause,
            backend: self.inner.backend.descriptor().clone(),
            capabilities: self.inner.backend.can().clone(),
            switching: self.inner.backend.switching(),
            recovery_issue: status.recovery_issue,
            automation_paused: status.automation_paused,
            running_profile_ids: status.running_profile_ids.clone(),
            pending_launch: status.pending_launch,
            active_profile_ids: status.active_profile_ids.clone(),
            recovery: status.recovery.clone(),
            restore_failed: status.restore_failed,
            does_not_fit: status.does_not_fit,
            startup_errors: status.startup_errors.clone(),
            test_seconds_remaining: status.test_seconds_remaining,
            shutting_down: self.inner.shutting_down.load(Ordering::Acquire),
        }
    }

    pub async fn list_profiles(&self) -> Result<Vec<GameProfile>, AppError> {
        Ok(ProfileStore::new(self.inner.paths.profiles_path())
            .load()?
            .profiles)
    }

    pub async fn save_profile(&self, profile: GameProfile) -> Result<(), AppError> {
        self.ensure_running()?;
        // Whether it can be shown here is only asked when that is about to happen.
        profile.validate_for_saving()?;
        let _display_gate = self.inner.display_gate.lock().await;
        self.ensure_running()?;
        self.ensure_profile_not_in_use(profile.id).await?;
        let _gate = self.inner.profile_gate.lock().await;
        let store = ProfileStore::new(self.inner.paths.profiles_path());
        let mut config = store.load()?;
        if let Some(existing) = config
            .profiles
            .iter_mut()
            .find(|existing| existing.id == profile.id)
        {
            *existing = profile;
        } else {
            config.profiles.push(profile);
        }
        store.save(&config)?;
        drop(_gate);
        self.refresh_engine_profiles().await
    }

    pub async fn delete_profile(&self, profile_id: Uuid) -> Result<(), AppError> {
        self.ensure_running()?;
        let _display_gate = self.inner.display_gate.lock().await;
        self.ensure_running()?;
        self.ensure_profile_not_in_use(profile_id).await?;
        let _gate = self.inner.profile_gate.lock().await;
        let store = ProfileStore::new(self.inner.paths.profiles_path());
        let mut config = store.load()?;
        config.profiles.retain(|profile| profile.id != profile_id);
        store.save(&config)?;
        let programs = config.profiles.iter();
        let programs = programs.flat_map(|profile| &profile.game.executable_matchers);
        self.pictures()
            .keep_only(programs.map(|program| program.executable_name.as_str()));
        drop(_gate);
        self.refresh_engine_profiles().await
    }

    pub async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        self.ensure_running()?;
        let _display_gate = self.inner.display_gate.lock().await;
        self.ensure_running()?;
        // A foreground refresh after reconnecting can make switching available again.
        let idle = {
            let status = self.inner.status.read().await;
            !status.automation_paused && status.recovery == RecoveryState::None
        };
        if idle && self.inner.backend.retry_probe().await {
            self.restart_automation(RestoreReason::User).await?;
        }
        self.inner.backend.list_displays().await
    }

    /// Puts a game's settings on for [`TEST_DURATION`]. Only its program does so for longer.
    pub async fn test_profile(&self, profile_id: Uuid) -> Result<(), AppError> {
        self.ensure_running()?;
        let _display_gate = self.inner.display_gate.lock().await;
        self.ensure_running()?;
        if self.inner.active_change.lock().await.is_some()
            || RecoveryJournal::new(self.inner.paths.recovery_path())
                .load()?
                .is_some()
        {
            return Err(AppError::validation(
                "display_change_active",
                "Restore the active display change before testing a profile.",
            ));
        }
        // Resolve the profile only after display admission so a concurrent
        // save/delete cannot leave this operation using a stale clone.
        let profile = self.profile(profile_id).await?;

        let was_paused = self.inner.status.read().await.automation_paused;
        self.set_paused(true).await;
        let journal = RecoveryJournal::new(self.inner.paths.recovery_path());
        let baseline = match switch(&self.inner.backend, &journal, &profile, &[]).await {
            Ok(before) => before,
            Err(NotSwitched::Unchanged(error)) => {
                self.inner
                    .events
                    .emit(AppEvent::Activity(Activity::TestFailed(
                        profile_id,
                        error.clone(),
                    )));
                self.set_paused(was_paused).await;
                self.emit_status().await;
                return Err(error);
            }
            Err(NotSwitched::FileBehind(error)) => {
                self.set_recovery_failure(error.clone()).await;
                self.inner.events.emit(AppEvent::Critical(error.clone()));
                self.emit_status().await;
                return Err(error);
            }
            Err(NotSwitched::StillChanged { saved, error }) => {
                self.note_failed_restore(&error).await;
                {
                    let mut status = self.inner.status.write().await;
                    status.automation_paused = true;
                    status.recovery = RecoveryState::Active { summary: saved };
                }
                self.inner.events.emit(AppEvent::Critical(error.clone()));
                self.emit_status().await;
                return Err(error);
            }
        };

        let token = Uuid::new_v4();
        let deadline = time::Instant::now() + TEST_DURATION;
        let (cancel, cancelled) = watch::channel(false);
        *self.inner.active_change.lock().await = Some(ActiveChange {
            profile_id,
            baseline: baseline.clone(),
            kind: ActiveChangeKind::Test { token, deadline },
            cancel: Some(cancel),
        });
        {
            let mut status = self.inner.status.write().await;
            status.active_profile_ids = BTreeSet::from([profile_id]);
            status.recovery = RecoveryState::Active {
                summary: baseline.summary,
            };
            status.test_seconds_remaining = Some(15);
        }
        self.emit_status().await;
        self.inner
            .events
            .emit(AppEvent::Activity(Activity::TestStarted(profile_id)));
        self.register_test_timeout(TestSession {
            profile_id,
            token,
            cancelled,
        })
        .await
    }

    async fn register_test_timeout(&self, session: TestSession) -> Result<(), AppError> {
        let TestSession {
            profile_id,
            token,
            mut cancelled,
        } = session;
        let mut task_slot = self.inner.test_task.lock().await;
        if self.inner.shutting_down.load(Ordering::Acquire) {
            return self.ensure_running();
        }
        if *cancelled.borrow() {
            return Err(AppError::validation(
                "test_session_cancelled",
                "The display test ended before its safety timer could start.",
            ));
        }
        let deadline = {
            let active = self.inner.active_change.lock().await;
            match active.as_ref().map(|change| &change.kind) {
                Some(ActiveChangeKind::Test {
                    token: active_token,
                    deadline,
                }) if *active_token == token => *deadline,
                _ => {
                    return Err(AppError::validation(
                        "test_session_cancelled",
                        "The display test ended before its safety timer could start.",
                    ));
                }
            }
        };
        if let Some(previous) = task_slot.take() {
            previous.abort();
            let _ = previous.await;
        }
        if self.inner.shutting_down.load(Ordering::Acquire) {
            return self.ensure_running();
        }
        if *cancelled.borrow() {
            return Err(AppError::validation(
                "test_session_cancelled",
                "The display test ended before its safety timer could start.",
            ));
        }
        let weak = Arc::downgrade(&self.inner);
        let handle = tokio::spawn(async move {
            let deadline_sleep = time::sleep_until(deadline);
            tokio::pin!(deadline_sleep);
            let mut countdown = time::interval_at(
                time::Instant::now() + Duration::from_secs(1),
                Duration::from_secs(1),
            );
            loop {
                tokio::select! {
                    _ = &mut deadline_sleep => {
                        let Some(inner) = weak.upgrade() else {
                            return;
                        };
                        if inner.shutting_down.load(Ordering::Acquire) {
                            return;
                        }
                        let service = AppService { inner };
                        {
                            let mut status = service.inner.status.write().await;
                            status.test_seconds_remaining = Some(0);
                        }
                        service.inner.events.emit(AppEvent::TestCountdown {
                                profile_id,
                                seconds_remaining: 0,
                            });
                        if let Err(error) = service.revert_test_token(token, false).await {
                            service.inner.events.emit(AppEvent::Critical(error));
                        }
                        return;
                    }
                    _ = countdown.tick() => {}
                    changed = cancelled.changed() => {
                        if changed.is_err() || *cancelled.borrow() {
                            return;
                        }
                        continue;
                    }
                }
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                if inner.shutting_down.load(Ordering::Acquire) {
                    return;
                }
                let service = AppService { inner };
                let remaining = deadline.saturating_duration_since(time::Instant::now());
                let seconds_remaining = remaining.as_secs().saturating_add(1).min(15) as u8;
                {
                    let mut status = service.inner.status.write().await;
                    status.test_seconds_remaining = Some(seconds_remaining);
                }
                service.inner.events.emit(AppEvent::TestCountdown {
                    profile_id,
                    seconds_remaining,
                });
            }
        });
        *task_slot = Some(handle);
        self.inner.events.emit(AppEvent::TestCountdown {
            profile_id,
            seconds_remaining: 15,
        });
        Ok(())
    }

    pub async fn keep_test(&self) -> Result<(), AppError> {
        self.ensure_running()?;
        let cancel = {
            let _display_gate = self.inner.display_gate.lock().await;
            self.ensure_running()?;
            let mut active = self.inner.active_change.lock().await;
            let change = active.as_mut().ok_or_else(|| {
                AppError::validation("no_active_test", "There is no active display test to keep.")
            })?;
            match change.kind {
                ActiveChangeKind::Test { .. } => {
                    change.kind = ActiveChangeKind::Kept;
                    change.cancel.take()
                }
                ActiveChangeKind::Kept => {
                    return Err(AppError::validation(
                        "no_active_test",
                        "The active display change is already committed.",
                    ));
                }
            }
        };
        if let Some(cancel) = cancel {
            let _ = cancel.send(true);
        }
        let test_handle = self.inner.test_task.lock().await.take();
        if let Some(handle) = test_handle {
            let _ = handle.await;
        }
        self.inner.status.write().await.test_seconds_remaining = None;
        self.emit_status().await;
        Ok(())
    }

    pub async fn revert_test(&self) -> Result<(), AppError> {
        self.ensure_running()?;
        let token = {
            let active = self.inner.active_change.lock().await;
            match active.as_ref().map(|change| &change.kind) {
                Some(ActiveChangeKind::Test { token, .. }) => *token,
                _ => {
                    return Err(AppError::validation(
                        "no_active_test",
                        "There is no active display test to revert.",
                    ));
                }
            }
        };
        self.revert_test_token(token, true).await
    }

    async fn revert_test_token(
        &self,
        token: Uuid,
        reject_during_shutdown: bool,
    ) -> Result<(), AppError> {
        let _display_gate = self.inner.display_gate.lock().await;
        if self.inner.shutting_down.load(Ordering::Acquire) {
            return if reject_during_shutdown {
                self.ensure_running()
            } else {
                Ok(())
            };
        }
        let change = {
            let mut active = self.inner.active_change.lock().await;
            let change = active.take();
            match change {
                Some(change) if matches!(change.kind, ActiveChangeKind::Test { token: active, .. } if active == token) => {
                    change
                }
                other => {
                    *active = other;
                    return Ok(());
                }
            }
        };
        if let Some(cancel) = &change.cancel {
            let _ = cancel.send(true);
        }
        self.restore_change(change, RestoreReason::TestEnded).await
    }

    /// Undoes a display change left behind by a crash or power loss, before automation starts.
    ///
    /// A failure is reported as critical and leaves the recovery journal pending, so the user can
    /// retry once the display that is missing or busy is available again.
    pub async fn recover_at_startup(&self) {
        let pending = {
            let status = self.inner.status.read().await;
            !status.restore_failed && matches!(status.recovery, RecoveryState::Pending { .. })
        };
        if pending
            && self
                .restore_desktop_internal(RestoreReason::Startup)
                .await
                .is_ok()
        {
            self.inner.events.emit(AppEvent::DesktopRecovered);
        }
    }

    pub async fn restore_desktop(&self) -> Result<(), AppError> {
        self.ensure_running()?;
        self.restore_desktop_internal(RestoreReason::User).await
    }

    pub async fn replace_repaired_desktop(&self) -> Result<(), AppError> {
        let _gate = self.inner.display_gate.lock().await;
        self.ensure_running()?;
        if self.inner.status.read().await.recovery_issue != Some(RecoveryIssue::Repaired) {
            return Err(AppError::validation(
                "nothing_to_replace",
                "Check the desktop again.",
            ));
        }
        self.restore_locked(RestoreReason::Confirmed).await
    }

    /// Gives up on a saved desktop that cannot be read or that belongs to other monitors, and
    /// watches for games again. The file is kept under another name: a damaged one was copied when
    /// it was found. A desktop that can still be restored is never forgotten.
    pub async fn forget_saved_desktop(&self) -> Result<(), AppError> {
        self.ensure_running()?;
        let _display_gate = self.inner.display_gate.lock().await;
        self.ensure_running()?;
        let (unreadable, does_not_fit) = {
            let status = self.inner.status.read().await;
            let unreadable = matches!(
                &status.recovery,
                RecoveryState::Failed { error } if RecoveryJournal::is_unreadable(error)
            );
            (
                unreadable,
                status.does_not_fit || status.recovery_issue == Some(RecoveryIssue::Repaired),
            )
        };
        if does_not_fit {
            RecoveryJournal::new(self.inner.paths.recovery_path()).set_aside()?;
            self.inner.active_change.lock().await.take();
        } else if !unreadable {
            return Err(AppError::validation(
                "nothing_to_forget",
                "Your saved desktop can still be restored.",
            ));
        }
        self.clear_journal_and_restart(RestoreReason::User).await
    }

    async fn restore_desktop_internal(&self, reason: RestoreReason) -> Result<(), AppError> {
        let _display_gate = self.inner.display_gate.lock().await;
        if reason != RestoreReason::Shutdown {
            self.ensure_running()?;
        }
        self.restore_locked(reason).await
    }

    /// The caller holds the display gate.
    async fn restore_locked(&self, reason: RestoreReason) -> Result<(), AppError> {
        if let Some(engine) = self.inner.engine.lock().await.as_mut() {
            engine.end_launch();
        }
        {
            let mut status = self.inner.status.write().await;
            if status.pending_launch.take().is_some() {
                // A failed rollback must block the watcher even after its token is gone.
                status.automation_paused = true;
            }
        }
        let active = self.inner.active_change.lock().await.take();
        if let Some(change) = active {
            if let Some(cancel) = &change.cancel {
                let _ = cancel.send(true);
            }
            return self.restore_change(change, reason).await;
        }

        let journal = RecoveryJournal::new(self.inner.paths.recovery_path());
        let saved = match journal.load() {
            Ok(saved) => saved,
            // Nothing can be put back, now or later. The file stays, so the next start says so again.
            Err(error)
                if reason == RestoreReason::Shutdown && RecoveryJournal::is_unreadable(&error) =>
            {
                return Ok(());
            }
            Err(error) => {
                self.set_recovery_failure(error.clone()).await;
                self.emit_status().await;
                return Err(error);
            }
        };
        if let Some(snapshot) = saved {
            if let Err(error) = self.put_back(&snapshot, reason).await {
                return self.failed_restore(error, reason).await;
            }
            if !matches!(reason, RestoreReason::Startup | RestoreReason::Shutdown) {
                self.inner
                    .events
                    .emit(AppEvent::Activity(Activity::DesktopRestored));
            }
        } else if reason == RestoreReason::Shutdown
            || !self.inner.status.read().await.automation_paused
        {
            return Ok(());
        }
        self.clear_journal_and_restart(reason).await
    }

    async fn put_back(
        &self,
        snapshot: &DisplaySnapshot,
        reason: RestoreReason,
    ) -> Result<(), AppError> {
        if reason == RestoreReason::Confirmed {
            return self.inner.backend.restore_confirmed(snapshot).await;
        }
        let mut result = self.inner.backend.restore(snapshot).await;
        if reason == RestoreReason::Startup {
            for _ in 0..2 {
                if !result
                    .as_ref()
                    .is_err_and(|e| deferred(e) == Some(RecoveryIssue::Unavailable))
                {
                    break;
                }
                time::sleep(Duration::from_millis(350)).await;
                result = self.inner.backend.restore(snapshot).await;
            }
        }
        result
    }

    /// A desktop that does not fit cannot keep anyone from quitting: staying open would not help.
    /// Its file stays, so the next start tries again.
    async fn failed_restore(&self, error: AppError, reason: RestoreReason) -> Result<(), AppError> {
        if reason == RestoreReason::Shutdown && (does_not_fit(&error) || deferred(&error).is_some())
        {
            tracing::warn!(code = error.code(), message = %error.message, "left the screen as it is");
            return Ok(());
        }
        self.report_failed_restore(&error).await;
        Err(error)
    }

    async fn restore_change(
        &self,
        change: ActiveChange,
        reason: RestoreReason,
    ) -> Result<(), AppError> {
        if let Err(error) = self.put_back(&change.baseline, reason).await {
            *self.inner.active_change.lock().await = Some(change);
            return self.failed_restore(error, reason).await;
        }
        if reason != RestoreReason::Shutdown {
            self.inner
                .events
                .emit(AppEvent::Activity(Activity::DesktopRestored));
        }
        self.clear_journal_and_restart(reason).await
    }

    async fn clear_journal_and_restart(&self, reason: RestoreReason) -> Result<(), AppError> {
        if let Err(error) = RecoveryJournal::new(self.inner.paths.recovery_path()).clear() {
            self.set_recovery_failure(error.clone()).await;
            self.inner.events.emit(AppEvent::Critical(error.clone()));
            self.emit_status().await;
            return Err(error);
        }
        self.restart_automation(reason).await
    }

    /// Goes back to watching for games, now that nothing is left to restore.
    async fn restart_automation(&self, reason: RestoreReason) -> Result<(), AppError> {
        {
            let mut status = self.inner.status.write().await;
            status.running_profile_ids.clear();
            status.active_profile_ids.clear();
            status.recovery = RecoveryState::None;
            status.restore_failed = false;
            status.does_not_fit = false;
            status.recovery_issue = None;
            status.test_seconds_remaining = None;
            status.automation_paused = false;
        }
        if reason != RestoreReason::Shutdown {
            self.inner.backend.retry_probe().await;
            let settings = self.get_settings().await;
            self.inner
                .backend
                .select(&settings, self.inner.paths.settings_path(), false);
        }
        self.emit_status().await;
        let running = match reason {
            RestoreReason::User | RestoreReason::Confirmed => self.running_programs().await,
            _ => None,
        };
        if let Err(error) = self.reset_engine(running).await {
            self.set_paused(true).await;
            self.inner.events.emit(AppEvent::Critical(error.clone()));
            self.emit_status().await;
            if reason != RestoreReason::Shutdown {
                return Err(error);
            }
        }
        if reason != RestoreReason::Shutdown && self.runs_in_background() {
            let idle = self.inner.idle_source.lock().await.take();
            if let Some(source) = idle {
                self.start_automation(source).await?;
            }
        }
        Ok(())
    }

    async fn note_failed_restore(&self, error: &AppError) {
        if deferred(error).is_some() {
            self.inner.backend.select(
                &self.get_settings().await,
                self.inner.paths.settings_path(),
                true,
            );
        }
        let mut status = self.inner.status.write().await;
        status.restore_failed = true;
        status.does_not_fit = does_not_fit(error);
        status.recovery_issue = deferred(error);
    }

    async fn report_failed_restore(&self, error: &AppError) {
        self.note_failed_restore(error).await;
        self.inner.events.emit(AppEvent::Critical(error.clone()));
        self.emit_status().await;
    }

    async fn set_paused(&self, paused: bool) {
        self.inner.status.write().await.automation_paused = paused;
    }

    async fn set_recovery_failure(&self, error: AppError) {
        let mut status = self.inner.status.write().await;
        status.running_profile_ids.clear();
        status.active_profile_ids.clear();
        status.test_seconds_remaining = None;
        status.automation_paused = true;
        status.recovery = RecoveryState::Failed { error };
    }

    /// Resolve the saved game under the same gate as edits, tests and watcher switches.
    pub async fn prepare_launch(
        &self,
        id: Uuid,
        token: crate::launch::LaunchToken,
    ) -> Result<crate::launch::Prepared, AppError> {
        self.prepare_launch_inner(id, token, None, None).await
    }

    pub(crate) async fn prepare_saved_launch(
        &self,
        profile: GameProfile,
        token: crate::launch::LaunchToken,
        shortcut: Option<crate::system::single_instance::LaunchPreset>,
    ) -> Result<crate::launch::Prepared, AppError> {
        self.prepare_launch_inner(profile.id, token, Some(profile), shortcut)
            .await
    }

    async fn prepare_launch_inner(
        &self,
        id: Uuid,
        token: crate::launch::LaunchToken,
        expected: Option<GameProfile>,
        shortcut: Option<crate::system::single_instance::LaunchPreset>,
    ) -> Result<crate::launch::Prepared, AppError> {
        use crate::launch::{Prepared, Request};
        let _gate = self.inner.display_gate.lock().await;
        self.ensure_running()?;
        let game = self.profile(id).await?;
        let status = self.get_status().await;
        if expected.as_ref().is_some_and(|saved| saved != &game) {
            return Err(crate::launch::changed());
        }
        if shortcut.is_some_and(|request| !request.fresh()) {
            return Err(AppError::validation(
                "shortcut_expired",
                "Shortcut expired.",
            ));
        }
        let request = Request::for_game(&game, &status)
            .ok_or_else(|| AppError::validation("launch_failed", "Missing launch target."))?;
        let switched = status.switch_before_launching(&game);
        let prepared = Prepared {
            request,
            token: token.clone(),
            switched,
        };
        if !switched || token.ended() {
            return Ok(prepared);
        }
        let journal = RecoveryJournal::new(self.inner.paths.recovery_path()).load()?;
        let idle = status.active_profile_ids.is_empty()
            && matches!(status.recovery, RecoveryState::None)
            && journal.is_none();
        let retained = status.active_profile_ids.len() == 1
            && status.active_profile_ids.contains(&id)
            && status.running_profile_ids.is_empty()
            && status.pending_launch.is_none()
            && !game.automation_rules.restore_on_final_process_exit
            && matches!(status.recovery, RecoveryState::Active { .. })
            && journal.is_some();
        if status.automation_paused
            || status.restore_failed
            || self.inner.active_change.lock().await.is_some()
            || !(idle || retained)
        {
            return Err(AppError::validation(
                "display_change_active",
                "A display change is active.",
            ));
        }
        if game.game.executable_matchers.is_empty()
            || self
                .inner
                .automation_task
                .lock()
                .await
                .as_ref()
                .is_none_or(|task| task.handle.is_finished())
        {
            return Err(AppError::validation(
                "launch_unwatched",
                "Game monitoring unavailable.",
            ));
        }
        let running = self.running_programs().await.ok_or_else(|| {
            AppError::validation("launch_unwatched", "Game monitoring unavailable.")
        })?;
        let programs = game
            .game
            .executable_matchers
            .iter()
            .map(|m| &m.executable_name);
        if !running
            .matching_process_ids(
                programs,
                crate::process::ExecutableCaseSensitivity::platform_default(),
            )
            .is_empty()
        {
            return Err(AppError::validation(
                "launch_running",
                "Game already running.",
            ));
        }
        self.ensure_running()?;
        if token.ended() {
            return Ok(prepared);
        }
        let mut slot = self.inner.engine.lock().await;
        let engine = slot.as_mut().expect("display gate protects engine");
        let event = engine
            .prepare_launch(game, token.clone(), status.capabilities.follows_front)
            .await;
        match &event {
            // Only adoption reports a running game to the window and Discord.
            AutomationEvent::Applied { .. } => self.publish_engine(engine, vec![]).await,
            AutomationEvent::ApplyFailed { error, .. } => return Err(error.clone()),
            AutomationEvent::Critical { error, .. } => {
                let error = error.clone();
                self.publish_engine(engine, vec![event]).await;
                return Err(error);
            }
            AutomationEvent::Restored { .. } => unreachable!(),
        }
        drop(slot);
        self.watch_launch(token.clone());
        if let RecoveryState::Failed { error } = &self.inner.status.read().await.recovery {
            token.cancel();
            return Err(error.clone());
        }
        self.inner.automation_epoch.fetch_add(1, Ordering::AcqRel);
        self.ensure_running()?;
        Ok(prepared)
    }

    fn watch_launch(&self, token: crate::launch::LaunchToken) {
        let weak = Arc::downgrade(&self.inner);
        let deadline = time::Instant::now() + Duration::from_secs(60);
        tokio::spawn(async move {
            tokio::select! {
                () = time::sleep_until(deadline) => token.cancel(),
                () = token.wait() => {}
            }
            if let Some(inner) = weak.upgrade() {
                let service = AppService { inner };
                let _gate = service.inner.display_gate.lock().await;
                let mut slot = service.inner.engine.lock().await;
                let engine = slot.as_mut().expect("display gate protects engine");
                if engine
                    .pending()
                    .is_some_and(|pending| pending.token.same(&token))
                {
                    drop(slot);
                    let _ = service.restore_locked(RestoreReason::LaunchEnded).await;
                }
            }
        });
    }

    async fn publish_engine(
        &self,
        engine: &AutomationEngine<Choice>,
        events: Vec<AutomationEvent>,
    ) {
        let active_ids = engine
            .active_layers()
            .iter()
            .map(|layer| layer.profile_id)
            .collect::<BTreeSet<_>>();

        for event in events {
            if let AutomationEvent::Critical { error, .. } = &event {
                self.set_paused(true).await;
                self.note_failed_restore(error).await;
                self.inner.events.emit(AppEvent::Critical(error.clone()));
            }
            self.inner.events.emit(AppEvent::Automation(event));
        }
        let mut recovery_error = None;
        {
            let mut status = self.inner.status.write().await;
            status.pending_launch = engine.pending().map(|pending| pending.id);
            status.running_profile_ids = engine
                .active_layers()
                .iter()
                .filter(|layer| {
                    !layer.matching_process_ids.is_empty()
                        && Some(layer.profile_id) != status.pending_launch
                })
                .map(|layer| layer.profile_id)
                .collect();
            status.active_profile_ids = active_ids;
            match RecoveryJournal::new(self.inner.paths.recovery_path()).load() {
                Ok(Some(snapshot)) => {
                    status.recovery = RecoveryState::Active {
                        summary: snapshot.summary,
                    };
                }
                Ok(None) => status.recovery = RecoveryState::None,
                Err(error) => {
                    status.automation_paused = true;
                    status.recovery = RecoveryState::Failed {
                        error: error.clone(),
                    };
                    recovery_error = Some(error);
                }
            }
        }
        if let Some(error) = recovery_error {
            self.inner.events.emit(AppEvent::Critical(error));
        }
        self.emit_status().await;
    }

    pub async fn start_automation(&self, source: Arc<dyn ProcessSource>) -> Result<(), AppError> {
        self.ensure_running()?;
        let mut task_slot = self.inner.automation_task.lock().await;
        self.ensure_running()?;
        if task_slot.is_some() {
            return Ok(());
        }
        if !self.runs_in_background() {
            *self.inner.idle_source.lock().await = Some(source);
            return Ok(());
        }
        let poll_interval =
            Duration::from_millis(self.inner.settings.read().await.watcher_poll_interval_ms);
        let (cancel, mut cancelled) = watch::channel(false);
        let weak = Arc::downgrade(&self.inner);
        let task_source = source.clone();
        let handle = tokio::spawn(async move {
            let mut next_look = Duration::ZERO;
            let mut watcher = ProcessWatcher::default();
            let mut watched_epoch = None;
            let mut failed_polls = 0_u32;
            loop {
                tokio::select! {
                    () = time::sleep(next_look) => {}
                    changed = cancelled.changed() => {
                        if changed.is_err() || *cancelled.borrow() {
                            return;
                        }
                        continue;
                    }
                }
                next_look = poll_interval;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                if inner.shutting_down.load(Ordering::Acquire) {
                    return;
                }
                let service = AppService { inner };
                if service.skip_poll().await {
                    continue;
                }
                let before = service.inner.automation_epoch.load(Ordering::Acquire);
                drop(service);
                let processes = match source.snapshot().await {
                    Ok(processes) => {
                        failed_polls = 0;
                        processes
                    }
                    Err(error) => {
                        failed_polls = failed_polls.saturating_add(1);
                        if failed_polls == FAILED_POLLS_TO_REPORT
                            && let Some(inner) = weak.upgrade()
                        {
                            inner.events.emit(AppEvent::Critical(error));
                        }
                        continue;
                    }
                };
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let service = AppService { inner };
                let _display_gate = service.inner.display_gate.lock().await;
                if service.inner.shutting_down.load(Ordering::Acquire)
                    || service.inner.status.read().await.automation_paused
                    || service.inner.settings.read().await.user_pause.is_some()
                    || service.inner.automation_epoch.load(Ordering::Acquire) != before
                {
                    continue;
                }
                if watched_epoch.replace(before) != Some(before) {
                    watcher = ProcessWatcher::default();
                }
                let change = {
                    let slot = service.inner.engine.lock().await;
                    let engine = slot
                        .as_ref()
                        .expect("automation engine is not concurrently owned");
                    let settings = service.inner.settings.read().await;
                    let watched = engine.watched_processes(processes, &settings.ignored_programs);
                    drop(settings);
                    let wait_is_over = engine.wait_is_over(watched.in_front);
                    let change = watcher.observe(watched.clone());
                    // Someone who seems to be going back just now keeps the screen as it is.
                    change.or_else(|| (wait_is_over && watcher.is_settled()).then_some(watched))
                };
                next_look = watcher.next_look(poll_interval);
                let Some(snapshot) = change else {
                    continue;
                };
                let mut engine = {
                    let mut slot = service.inner.engine.lock().await;
                    slot.take()
                        .expect("automation engine is not concurrently owned")
                };
                let events = engine
                    .reconcile_with_detection(snapshot, |id| {
                        service
                            .inner
                            .events
                            .emit(AppEvent::Activity(Activity::Detected(id)));
                    })
                    .await;
                service.publish_engine(&engine, events).await;
                *service.inner.engine.lock().await = Some(engine);
            }
        });
        *task_slot = Some(AutomationTask {
            cancel,
            handle,
            source: task_source,
        });
        Ok(())
    }

    /// Pause and any restoration are one operation as far as the watcher is concerned.
    pub async fn set_pause(&self, pause: Option<Pause>) -> Result<(), AppError> {
        let _display_gate = self.inner.display_gate.lock().await;
        self.ensure_running()?;
        let pause = pause.filter(|p| p.active());
        {
            let mut current = self.inner.settings.write().await;
            if current.user_pause == pause {
                return Ok(());
            }
            let mut settings = current.clone();
            settings.user_pause = pause;
            SettingsStore::new(self.inner.paths.settings_path()).save(&settings)?;
            *current = settings;
        }
        if pause.is_none() {
            self.resume_watching().await;
        } else if matches!(
            self.inner.status.read().await.recovery,
            RecoveryState::Active { .. }
        ) {
            // A failed restore needs a separate stop that outlives even a timed pause.
            self.set_paused(true).await;
            return self.restore_locked(RestoreReason::Pause).await;
        }
        self.emit_status().await;
        Ok(())
    }

    /// On resume the next process list counts as a fresh start, including games already open.
    async fn resume_watching(&self) {
        if let Some(engine) = self.inner.engine.lock().await.as_mut() {
            engine.resume_watching();
        }
        self.inner.automation_epoch.fetch_add(1, Ordering::AcqRel);
    }

    async fn skip_poll(&self) -> bool {
        let pause = self.inner.settings.read().await.user_pause;
        if let Some(pause) = pause {
            if pause.active() {
                return true;
            }
            let _display_gate = self.inner.display_gate.lock().await;
            let mut settings = self.inner.settings.write().await;
            if settings.user_pause != Some(pause) {
                return true;
            }
            // The saved deadline already expires on its own, even across a restart.
            settings.user_pause = None;
            drop(settings);
            self.resume_watching().await;
            self.emit_status().await;
        }
        self.inner.status.read().await.automation_paused
    }

    pub async fn get_settings(&self) -> AppSettings {
        self.inner.settings.read().await.clone()
    }

    pub async fn save_settings(&self, settings: AppSettings) -> Result<(), AppError> {
        self.ensure_running()?;
        settings.validate()?;
        let now = self.get_settings().await;
        let other_way = self.inner.backend.wanted(&now) != self.inner.backend.wanted(&settings);
        if !other_way && now.watcher_poll_interval_ms == settings.watcher_poll_interval_ms {
            return self.store_settings(settings).await;
        }
        // The watcher waits for the display, so it has to stop before anyone else holds that.
        let source = self.stop_automation().await;
        let saved = if other_way {
            self.change_way(settings, source.as_deref()).await
        } else {
            self.store_settings(settings).await
        };
        if let Some(source) = source {
            self.start_automation(source).await?;
        }
        saved
    }

    async fn store_settings(&self, mut settings: AppSettings) -> Result<(), AppError> {
        // A settings form may have been opened before the tray changed the pause.
        let mut current = self.inner.settings.write().await;
        settings.user_pause = current.user_pause;
        SettingsStore::new(self.inner.paths.settings_path()).save(&settings)?;
        self.inner
            .close_to_tray
            .store(settings.close_to_tray, Ordering::Release);
        *current = settings;
        Ok(())
    }

    /// Goes from launch options to switching the monitor, or back. A game that is running already
    /// is left alone until it starts again.
    async fn change_way(
        &self,
        settings: AppSettings,
        source: Option<&dyn ProcessSource>,
    ) -> Result<(), AppError> {
        let _display_gate = self.inner.display_gate.lock().await;
        self.ensure_running()?;
        let changed = {
            let status = self.inner.status.read().await;
            status.automation_paused || status.recovery != RecoveryState::None
        };
        if changed || self.inner.active_change.lock().await.is_some() {
            return Err(AppError::validation(
                "display_change_active",
                "Restore the active display change before changing how games are shown.",
            ));
        }
        self.store_settings(settings.clone()).await?;
        self.inner
            .backend
            .select(&settings, self.inner.paths.settings_path(), false);
        let running = match source {
            Some(source) => source.snapshot().await.ok(),
            None => None,
        };
        let reset = self.reset_engine(running).await;
        self.emit_status().await;
        reset
    }

    async fn stop_automation(&self) -> Option<Arc<dyn ProcessSource>> {
        let Some(task) = self.inner.automation_task.lock().await.take() else {
            return self.inner.idle_source.lock().await.take();
        };
        let _ = task.cancel.send(true);
        let _ = task.handle.await;
        Some(task.source)
    }

    /// The pictures of people's games.
    pub fn pictures(&self) -> PictureStore {
        PictureStore::new(self.inner.paths.pictures_path())
    }

    /// The folder with the log files.
    pub fn logs_path(&self) -> &Path {
        self.inner.paths.logs_path()
    }

    /// Whether Stretched X does anything useful without its window. Launch wrapping does not: the
    /// game carries its own settings, so there is nothing to watch or restore.
    pub fn runs_in_background(&self) -> bool {
        let can = self.inner.backend.can();
        can.physical_switching && can.snapshot_restoration
    }

    /// Whether a start at sign-in can end right away: games only get launch options now, and nothing
    /// is left to put back. A window that nobody asked for would only be in the way.
    pub async fn is_not_needed_unseen(&self) -> bool {
        if self.runs_in_background() {
            return false;
        }
        self.recover_at_startup().await;
        // A successful restore can re-enable the watcher that was blocked at sign-in.
        !self.runs_in_background()
            && !self.inner.backend.wanted(&self.get_settings().await)
            && self.inner.status.read().await.recovery == RecoveryState::None
    }

    /// Whether to begin without a window. `asked` is set for a start at sign-in.
    pub async fn starts_minimised(&self, asked: bool) -> bool {
        self.runs_in_background() && (asked || self.inner.settings.read().await.start_minimised)
    }

    pub fn close_to_tray(&self) -> bool {
        self.runs_in_background() && self.inner.close_to_tray.load(Ordering::Acquire)
    }

    /// What to paste into Steam, where the screen itself is never switched.
    pub fn launch_options(&self, settings: &DisplaySettings) -> Result<String, AppError> {
        self.inner.backend.launch_options(settings)
    }

    pub async fn shutdown(&self) -> Result<(), AppError> {
        if self.shutdown_complete() {
            return Ok(());
        }
        let (generation, owns_attempt) = {
            let mut state = self.inner.shutdown_state.lock().unwrap();
            if let Some(generation) = state.running_generation {
                (generation, false)
            } else {
                let generation = state.next_generation;
                state.next_generation += 1;
                state.running_generation = Some(generation);
                self.inner.shutting_down.store(true, Ordering::Release);
                (generation, true)
            }
        };
        if !owns_attempt {
            return self.wait_for_shutdown(generation).await;
        }
        self.emit_status().await;
        let result = self.perform_shutdown().await;
        if result.is_ok() {
            self.inner.shutdown_complete.store(true, Ordering::Release);
        }
        if result.is_err() {
            // The failed attempt has completed. Admit a later explicit retry
            // while leaving automation paused and the recovery journal intact.
            self.inner.shutting_down.store(false, Ordering::Release);
            if let Some(source) = self.inner.shutdown_source.lock().await.take() {
                let _ = self.start_automation(source).await;
            }
        }
        {
            let mut state = self.inner.shutdown_state.lock().unwrap();
            state.results.insert(generation, result.clone());
            state.running_generation = None;
        }
        self.inner.shutdown_notify.notify_waiters();
        result
    }

    async fn perform_shutdown(&self) -> Result<(), AppError> {
        self.set_paused(true).await;
        let stopped_source = self.stop_automation().await;
        *self.inner.shutdown_source.lock().await = stopped_source;
        let test_cancel = self
            .inner
            .active_change
            .lock()
            .await
            .as_ref()
            .and_then(|active| active.cancel.clone());
        if let Some(cancel) = test_cancel {
            let _ = cancel.send(true);
        }
        let test_handle = self.inner.test_task.lock().await.take();
        if let Some(handle) = test_handle {
            let _ = handle.await;
        }
        self.restore_desktop_internal(RestoreReason::Shutdown).await
    }

    async fn wait_for_shutdown(&self, generation: u64) -> Result<(), AppError> {
        loop {
            let notified = self.inner.shutdown_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(result) = self
                .inner
                .shutdown_state
                .lock()
                .unwrap()
                .results
                .get(&generation)
                .cloned()
            {
                return result;
            }
            notified.await;
        }
    }

    pub fn shutdown_complete(&self) -> bool {
        self.inner.shutdown_complete.load(Ordering::Acquire)
    }

    fn ensure_running(&self) -> Result<(), AppError> {
        if self.inner.shutting_down.load(Ordering::Acquire) {
            Err(AppError::validation(
                "app_shutting_down",
                "Stretched X is shutting down and cannot start another display operation.",
            ))
        } else {
            Ok(())
        }
    }

    async fn profile(&self, profile_id: Uuid) -> Result<GameProfile, AppError> {
        self.list_profiles()
            .await?
            .into_iter()
            .find(|profile| profile.id == profile_id)
            .ok_or_else(|| {
                AppError::validation(
                    "profile_not_found",
                    format!("No profile exists with ID {profile_id}."),
                )
            })
    }

    /// Launch-only backends keep the source idle until a launch needs it.
    pub(crate) async fn launch_processes(&self) -> Option<ProcessSnapshot> {
        let idle = self.inner.idle_source.lock().await.clone();
        match idle {
            Some(source) => source.snapshot().await.ok(),
            None => self.running_programs().await,
        }
    }

    /// Lists the programs that run now, or nothing when that is unknown.
    async fn running_programs(&self) -> Option<ProcessSnapshot> {
        let source = {
            let task = self.inner.automation_task.lock().await;
            task.as_ref().map(|task| Arc::clone(&task.source))
        };
        let source = match source {
            Some(source) => source,
            None => self.inner.idle_source.lock().await.clone()?,
        };
        source.snapshot().await.ok()
    }

    /// Starts over with the saved games. Those that are `running` are left alone until they start
    /// again.
    async fn reset_engine(&self, running: Option<ProcessSnapshot>) -> Result<(), AppError> {
        let profiles = self.list_profiles().await?;
        if let Some(engine) = self.inner.engine.lock().await.as_mut() {
            engine.reset(profiles);
            if let Some(running) = &running {
                engine.leave_running(running);
            }
        }
        self.inner.automation_epoch.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }

    /// Hands saved profiles to the engine without disturbing the games it is already handling.
    async fn refresh_engine_profiles(&self) -> Result<(), AppError> {
        let profiles = self.list_profiles().await?;
        if let Some(engine) = self.inner.engine.lock().await.as_mut() {
            engine.update_profiles(profiles);
        }
        self.inner.automation_epoch.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }

    async fn ensure_profile_not_in_use(&self, profile_id: Uuid) -> Result<(), AppError> {
        let applied_by_automation = self
            .inner
            .status
            .read()
            .await
            .active_profile_ids
            .contains(&profile_id);
        let applied_by_hand = self
            .inner
            .active_change
            .lock()
            .await
            .as_ref()
            .is_some_and(|change| change.profile_id == profile_id);
        if applied_by_automation || applied_by_hand {
            return Err(AppError::validation(
                "profile_in_use",
                "This profile is in use. Close the game or restore the desktop before changing it.",
            ));
        }
        Ok(())
    }

    async fn emit_status(&self) {
        self.inner
            .events
            .emit(AppEvent::Status(self.get_status().await));
    }
}

impl Drop for AppServiceInner {
    fn drop(&mut self) {
        if let Some(task) = self.automation_task.get_mut().take() {
            let _ = task.cancel.send(true);
            task.handle.abort();
        }
        if let Some(task) = self.test_task.get_mut().take() {
            task.abort();
        }
    }
}

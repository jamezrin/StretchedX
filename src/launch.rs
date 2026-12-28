//! Steam supplies the complete game command. Keep it as OS arguments throughout.
use crate::{backend::gamescope::GamescopeBackend, domain::GameProfile, error::AppError};
use std::{
    path::Path,
    process::{Child, Command},
};

/// Shared by the launch button, the display layer and its deadline. Each attempt
/// gets a new channel so a late cancellation can never affect another launch.
#[derive(Clone)]
pub struct LaunchToken(tokio::sync::watch::Sender<LaunchState>);

#[derive(Clone, Copy, PartialEq)]
enum LaunchState {
    Ready,
    Dispatched,
    Ended,
}

impl Default for LaunchToken {
    fn default() -> Self {
        Self(tokio::sync::watch::channel(LaunchState::Ready).0)
    }
}

impl LaunchToken {
    pub fn cancel(&self) {
        self.finish();
    }

    pub(crate) fn finish(&self) -> bool {
        self.0.send_replace(LaunchState::Ended) != LaunchState::Ended
    }

    pub(crate) fn same(&self, other: &Self) -> bool {
        self.0.same_channel(&other.0)
    }

    pub(crate) fn ended(&self) -> bool {
        *self.0.borrow() == LaunchState::Ended
    }

    pub(crate) async fn wait(&self) {
        let _ = self
            .0
            .subscribe()
            .wait_for(|state| *state == LaunchState::Ended)
            .await;
    }

    fn claim(&self) -> bool {
        self.0.send_if_modified(|state| {
            if *state != LaunchState::Ready {
                return false;
            }
            *state = LaunchState::Dispatched;
            true
        })
    }
}

pub struct Prepared {
    pub(crate) request: Request,
    pub(crate) token: LaunchToken,
    pub(crate) switched: bool,
}

impl Prepared {
    pub fn cancel(&self) {
        self.token.cancel();
    }

    pub fn dispatch<T>(
        self,
        launch: impl FnOnce(Request) -> Result<T, AppError>,
    ) -> Result<Option<T>, AppError> {
        if !self.token.claim() {
            return Ok(None);
        }
        launch(self.request)
            .map(Some)
            .inspect_err(|_| self.token.cancel())
    }
}

pub enum Request {
    Steam(String),
    Launcher(crate::integrations::launchers::Target),
    Standalone {
        profile: Box<GameProfile>,
        wrapped: bool,
    },
}

impl Request {
    pub fn for_game(profile: &GameProfile, status: &crate::app::AppStatus) -> Option<Self> {
        if let Some(id) = profile.game.steam_app_id {
            return crate::integrations::steam::launch_url(id).map(Self::Steam);
        }
        if profile.game.launch.is_none() {
            return profile
                .game
                .launcher
                .as_deref()
                .cloned()
                .map(Self::Launcher);
        }
        let path = &profile.game.launch.as_ref()?.path;
        if !path.is_absolute() || !path.is_file() {
            return None;
        }
        Some(Self::Standalone {
            profile: Box::new(profile.clone()),
            wrapped: status.launch_only(),
        })
    }
}

/// Quote the executable only. Steam expands the final placeholder into its own argument list.
pub fn steam_options(path: &Path, id: u32) -> Option<String> {
    let path_text = path.to_str()?;
    if !path.is_absolute()
        || id == 0
        || path_text.contains('%')
        || path_text.chars().any(char::is_control)
    {
        return None;
    }
    let quoted = path_text.replace('\'', "'\\''");
    Some(format!(
        "'{quoted}' launch --steam-app-id {id} -- %command%"
    ))
}

pub fn start(profile: &GameProfile, wrapped: bool) -> Result<Child, AppError> {
    let failed = || AppError::validation("launch_failed", "Could not start the program.");
    let game = &profile.game;
    let target = game
        .launch
        .as_ref()
        .filter(|target| game.steam_app_id.is_none() && target.path.is_absolute())
        .ok_or_else(failed)?;
    if !target.path.is_file() {
        return Err(failed());
    }
    let mut command = if wrapped {
        let mut command = Command::new("gamescope");
        command
            .args(GamescopeBackend::probe()?.arguments(&profile.display_settings)?)
            .arg(&target.path);
        command
    } else {
        Command::new(&target.path)
    };
    command
        .current_dir(target.path.parent().ok_or_else(failed)?)
        .args(&target.arguments)
        .spawn()
        .map_err(|_| failed())
}

#[cfg(target_os = "linux")]
fn saved_arguments(id: u32) -> Option<Vec<String>> {
    use crate::{app::AppPaths, settings::AppSettings, storage::AppConfigV1};
    let paths = AppPaths::in_directory(AppPaths::standard().ok()?);
    let settings: AppSettings = match std::fs::read(paths.settings_path()) {
        Ok(data) => serde_json::from_slice(&data).ok()?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => AppSettings::default(),
        Err(_) => return None,
    };
    settings.validate().ok()?;
    use crate::settings::Switching;
    let switching = if crate::backend::plasma::on_kde() {
        Switching::Persistent
    } else {
        Switching::Temporary
    };
    if switching.enabled(&settings)
        && std::fs::File::open(switching.lock_path(paths.settings_path()))
            .is_ok_and(|file| matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
    {
        return Some(vec![]);
    }
    let config: AppConfigV1 =
        serde_json::from_slice(&std::fs::read(paths.profiles_path()).ok()?).ok()?;
    let mut matches = config
        .profiles
        .iter()
        .filter(|p| p.game.steam_app_id == Some(id));
    let profile = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    profile.validate_for_saving().ok()?;
    GamescopeBackend::probe()
        .ok()?
        .arguments(&profile.display_settings)
        .ok()
}

#[cfg(target_os = "linux")]
pub fn wrap(args: Vec<std::ffi::OsString>) -> std::process::ExitCode {
    use std::{os::unix::process::CommandExt, process::ExitCode};
    let [flag, number, separator, program, rest @ ..] = args.as_slice() else {
        return ExitCode::FAILURE;
    };
    let Some(id) = number
        .to_str()
        .and_then(|n| n.parse::<u32>().ok())
        .filter(|id| *id > 0)
    else {
        return ExitCode::FAILURE;
    };
    if flag != "--steam-app-id" || separator != "--" || program.is_empty() {
        return ExitCode::FAILURE;
    }
    match saved_arguments(id) {
        Some(options) if options.is_empty() => {}
        options => {
            if let Some(options) = options {
                let _ = Command::new("gamescope")
                    .args(options)
                    .arg(program)
                    .args(rest)
                    .exec();
            }
            eprintln!("Stretched X couldn’t apply the saved shape. Starting the game normally.");
        }
    }
    let _ = Command::new(program).args(rest).exec();
    eprintln!("Stretched X couldn’t start the game.");
    ExitCode::FAILURE
}

pub(crate) fn unavailable() -> AppError {
    AppError::validation(
        "shortcut_missing",
        "The saved game or preset is unavailable.",
    )
}

/// The wrapper can only identify a Steam game by its app number. Refuse an ambiguous
/// mapping before changing either profile.
pub(crate) fn unique(profiles: &[GameProfile], id: uuid::Uuid) -> Result<&GameProfile, AppError> {
    let mut matches = profiles.iter().filter(|p| p.id == id);
    let game = matches.next().ok_or_else(unavailable)?;
    if matches.next().is_some()
        || game.game.steam_app_id.is_some_and(|app| {
            profiles
                .iter()
                .any(|other| other.id != id && other.game.steam_app_id == Some(app))
        })
    {
        return Err(AppError::validation(
            "launch_ambiguous",
            "More than one game matches.",
        ));
    }
    Ok(game)
}

pub(crate) fn changed() -> AppError {
    AppError::validation("launch_changed", "Settings changed during launch.")
}

/// Re-read the same file the Steam wrapper reads. A refused or superseded save must
/// never dispatch the previous setup, even if it is still visible in the window.
pub(crate) async fn verify(
    service: &crate::app::AppService,
    expected: GameProfile,
) -> Result<(), AppError> {
    use crate::{app::RecoveryState, process::ExecutableCaseSensitivity};
    if let Some(snapshot) = service.launch_processes().await {
        let names = expected
            .game
            .executable_matchers
            .iter()
            .map(|m| m.executable_name.as_str());
        if !snapshot
            .matching_process_ids(names, ExecutableCaseSensitivity::platform_default())
            .is_empty()
        {
            return Err(AppError::validation(
                "launch_running",
                "This game is running.",
            ));
        }
    }
    let status = service.get_status().await;
    // A deferred Plasma restore blocks monitor changes, but Gamescope leaves the desktop alone.
    let deferred = status.launch_only() && status.recovery_issue.is_some();
    let recovery_blocks_launch = status.restore_failed
        || status.automation_paused
        || matches!(
            status.recovery,
            RecoveryState::Pending { .. } | RecoveryState::Failed { .. }
        );
    if status.shutting_down || (!deferred && recovery_blocks_launch) {
        return Err(AppError::validation(
            "display_change_active",
            "Restore the desktop first.",
        ));
    }
    if (status.active_profile_ids.contains(&expected.id)
        && expected.automation_rules.restore_on_final_process_exit)
        || status.test_seconds_remaining.is_some()
    {
        return Err(AppError::validation(
            "profile_in_use",
            "The settings are in use.",
        ));
    }
    let profiles = service.list_profiles().await?;
    if unique(&profiles, expected.id)? != &expected {
        return Err(changed());
    }
    expected.validate_for_saving()?;
    Ok(())
}

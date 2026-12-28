use std::{
    fs, io,
    path::{Path, PathBuf},
};

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    domain::{SCHEMA_VERSION, validate_schema_version},
    error::AppError,
    storage::{atomic_write, preserve_invalid},
};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Pause {
    Until(DateTime<Utc>),
    Indefinite,
}

impl Pause {
    pub fn active(self) -> bool {
        match self {
            Self::Indefinite => true,
            Self::Until(end) => end > Utc::now(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseChoice {
    QuarterHour,
    Hour,
    Indefinite,
}

impl PauseChoice {
    pub fn starting_now(self) -> Pause {
        match self {
            Self::QuarterHour => Pause::Until(Utc::now() + TimeDelta::minutes(15)),
            Self::Hour => Pause::Until(Utc::now() + TimeDelta::hours(1)),
            Self::Indefinite => Pause::Indefinite,
        }
    }
}

pub const MIN_WATCHER_POLL_INTERVAL_MS: u64 = 100;
pub const MAX_WATCHER_POLL_INTERVAL_MS: u64 = 60_000;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RestoreShortcut {
    CtrlAltR,
    CtrlShiftF11,
    CtrlAltHome,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub start_with_os: bool,
    /// Also begin without a window when started by hand. A start at sign-in always does.
    #[serde(default)]
    pub start_minimised: bool,
    #[serde(default = "default_close_to_tray")]
    pub close_to_tray: bool,
    #[serde(default = "default_watcher_poll_interval_ms")]
    pub watcher_poll_interval_ms: u64,
    /// Switch the monitor where launch options would do too.
    #[serde(default)]
    pub switch_desktop: bool,
    /// Separate permission for changes that Plasma saves across sessions.
    #[serde(default)]
    pub switch_plasma: bool,
    /// Go on without a window where no icon would show that. [`Self::close_to_tray`] is for the rest.
    #[serde(default)]
    pub run_unseen: bool,
    /// Ask GitHub for a new version once a day. Without this the app only does so when told to.
    #[serde(default)]
    pub look_for_updates: bool,
    /// Offer pre-releases too, whenever the app looks for a new version.
    #[serde(default)]
    pub prereleases: bool,
    /// Let Discord show which game is played with Stretched X. Others see that, so it is only for
    /// someone who asked.
    #[serde(default)]
    pub show_on_discord: bool,
    /// Programs that someone only looks into for a moment, so going there is not leaving a game.
    /// Well-known screenshot tools count without being named here.
    #[serde(default)]
    pub ignored_programs: Vec<String>,
    #[serde(default)]
    pub restore_shortcut: Option<RestoreShortcut>,
    #[serde(default)]
    pub user_pause: Option<Pause>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switching {
    Temporary,
    Persistent,
}

impl Switching {
    pub fn enabled(self, settings: &AppSettings) -> bool {
        match self {
            Self::Temporary => settings.switch_desktop,
            Self::Persistent => settings.switch_plasma,
        }
    }
    pub fn set(self, settings: &mut AppSettings, value: bool) {
        match self {
            Self::Temporary => settings.switch_desktop = value,
            Self::Persistent => settings.switch_plasma = value,
        }
    }

    #[cfg(target_os = "linux")]
    pub fn lock_path(self, settings: &Path) -> PathBuf {
        settings.with_file_name(match self {
            Self::Temporary => "temporary.lock",
            Self::Persistent => "persistent.lock",
        })
    }
}

impl AppSettings {
    pub fn validate(&self) -> Result<(), AppError> {
        validate_schema_version(self.schema_version)?;
        if !(MIN_WATCHER_POLL_INTERVAL_MS..=MAX_WATCHER_POLL_INTERVAL_MS)
            .contains(&self.watcher_poll_interval_ms)
        {
            return Err(AppError::validation(
                "invalid_watcher_poll_interval",
                format!(
                    "Watcher polling must be between {MIN_WATCHER_POLL_INTERVAL_MS} and {MAX_WATCHER_POLL_INTERVAL_MS} milliseconds."
                ),
            ));
        }
        Ok(())
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            start_with_os: false,
            start_minimised: false,
            close_to_tray: true,
            watcher_poll_interval_ms: default_watcher_poll_interval_ms(),
            switch_desktop: false,
            switch_plasma: false,
            run_unseen: false,
            look_for_updates: false,
            prereleases: false,
            show_on_discord: false,
            ignored_programs: Vec::new(),
            restore_shortcut: None,
            user_pause: None,
        }
    }
}

const fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}

const fn default_close_to_tray() -> bool {
    true
}

const fn default_watcher_poll_interval_ms() -> u64 {
    500
}

pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn load(&self) -> Result<AppSettings, AppError> {
        let contents = match fs::read(&self.path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(AppSettings::default());
            }
            Err(error) => return Err(settings_io_error("read_settings_failed", &self.path, error)),
        };
        let settings = match serde_json::from_slice::<AppSettings>(&contents) {
            Ok(settings) => settings,
            Err(error) => {
                return Err(invalid_settings_document(
                    &self.path,
                    &contents,
                    error.to_string(),
                ));
            }
        };
        settings
            .validate()
            .map_err(|error| invalid_settings_document(&self.path, &contents, error.to_string()))?;
        Ok(settings)
    }

    pub fn save(&self, settings: &AppSettings) -> Result<(), AppError> {
        settings.validate()?;
        let contents = serde_json::to_vec_pretty(settings).map_err(|error| {
            AppError::storage(
                "serialize_settings_failed",
                format!("Could not serialize settings: {error}"),
            )
        })?;
        atomic_write(&self.path, &contents)
            .map_err(|error| settings_io_error("write_settings_failed", &self.path, error))
    }
}

fn invalid_settings_document(path: &Path, contents: &[u8], detail: String) -> AppError {
    match preserve_invalid(path, contents) {
        Ok(copy_path) => AppError::storage(
            "invalid_settings_document",
            format!(
                "The settings document is invalid and was preserved at {}: {detail}",
                copy_path.display()
            ),
        ),
        Err(copy_error) => AppError::storage(
            "invalid_settings_document_preservation_failed",
            format!(
                "The settings document is invalid ({detail}) and could not be preserved: {copy_error}"
            ),
        ),
    }
}

fn settings_io_error(code: &str, path: &Path, error: io::Error) -> AppError {
    AppError::storage(
        code,
        format!("Could not access {}: {error}", path.display()),
    )
}

#[cfg(test)]
mod tests {
    use super::AppSettings;
    use crate::domain::SCHEMA_VERSION;

    #[test]
    fn settings_document_is_schema_versioned_and_camel_case() {
        let json = serde_json::to_value(AppSettings::default()).unwrap();

        assert_eq!(json["schemaVersion"], SCHEMA_VERSION);
        assert_eq!(json["watcherPollIntervalMs"], 500);
    }
}

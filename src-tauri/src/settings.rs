use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    domain::{SCHEMA_VERSION, validate_schema_version},
    error::AppError,
};

pub const MIN_WATCHER_POLL_INTERVAL_MS: u64 = 100;
pub const MAX_WATCHER_POLL_INTERVAL_MS: u64 = 60_000;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub start_with_os: bool,
    #[serde(default = "default_close_to_tray")]
    pub close_to_tray: bool,
    #[serde(default = "default_watcher_poll_interval_ms")]
    pub watcher_poll_interval_ms: u64,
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
            close_to_tray: true,
            watcher_poll_interval_ms: default_watcher_poll_interval_ms(),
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
        let settings = serde_json::from_slice::<AppSettings>(&contents).map_err(|error| {
            AppError::storage(
                "invalid_settings_document",
                format!("Could not parse {}: {error}", self.path.display()),
            )
        })?;
        settings.validate()?;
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
        let parent = self
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)
            .map_err(|error| settings_io_error("write_settings_failed", parent, error))?;

        let temporary = self.path.with_extension("json.tmp");
        fs::write(&temporary, &contents)
            .map_err(|error| settings_io_error("write_settings_failed", &temporary, error))?;
        fs::rename(&temporary, &self.path)
            .map_err(|error| settings_io_error("write_settings_failed", &self.path, error))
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

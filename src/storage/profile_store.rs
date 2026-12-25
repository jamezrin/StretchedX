use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    domain::{GameProfile, SCHEMA_VERSION, validate_schema_version},
    error::AppError,
    storage::{atomic_write, preserve_invalid},
};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfigV1 {
    pub schema_version: u32,
    pub profiles: Vec<GameProfile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppConfigV1Data {
    schema_version: u32,
    #[serde(default)]
    profiles: Vec<GameProfile>,
}

impl<'de> Deserialize<'de> for AppConfigV1 {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let data = AppConfigV1Data::deserialize(deserializer)?;
        validate_schema_version(data.schema_version).map_err(serde::de::Error::custom)?;

        Ok(Self {
            schema_version: SCHEMA_VERSION,
            profiles: data.profiles,
        })
    }
}

impl AppConfigV1 {
    pub fn new(profiles: Vec<GameProfile>) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            profiles,
        }
    }

    fn validate(&self) -> Result<(), AppError> {
        validate_schema_version(self.schema_version)?;

        for profile in &self.profiles {
            validate_schema_version(profile.schema_version)?;
        }

        Ok(())
    }
}

impl Default for AppConfigV1 {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

pub struct ProfileStore {
    path: PathBuf,
}

impl ProfileStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn load(&self) -> Result<AppConfigV1, AppError> {
        let contents = match fs::read(&self.path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(AppConfigV1::default());
            }
            Err(error) => {
                return Err(storage_io_error(
                    "read_profile_document_failed",
                    &self.path,
                    error,
                ));
            }
        };

        let value = match serde_json::from_slice::<Value>(&contents) {
            Ok(value) => value,
            Err(error) => return Err(invalid_profile_document(&self.path, &contents, error)),
        };

        migrate_config(value)
            .map_err(|error| invalid_profile_document(&self.path, &contents, error))
    }

    pub fn save(&self, config: &AppConfigV1) -> Result<(), AppError> {
        config.validate()?;
        let contents = serde_json::to_vec_pretty(config).map_err(|error| {
            AppError::storage(
                "serialize_profile_document_failed",
                format!("Could not serialize the profile document: {error}"),
            )
        })?;

        atomic_write(&self.path, &contents)
            .map_err(|error| storage_io_error("write_profile_document_failed", &self.path, error))
    }
}

fn migrate_config(value: Value) -> Result<AppConfigV1, serde_json::Error> {
    serde_json::from_value(value)
}

fn invalid_profile_document(path: &Path, contents: &[u8], error: serde_json::Error) -> AppError {
    match preserve_invalid(path, contents) {
        Ok(copy_path) => AppError::storage(
            "invalid_profile_document",
            format!(
                "The profile document is invalid and was preserved at {}: {error}",
                copy_path.display()
            ),
        ),
        Err(copy_error) => AppError::storage(
            "invalid_profile_document_preservation_failed",
            format!(
                "The profile document is invalid ({error}) and could not be preserved: {copy_error}"
            ),
        ),
    }
}

fn storage_io_error(code: &str, path: &Path, error: io::Error) -> AppError {
    AppError::storage(
        code,
        format!("Could not access {}: {error}", path.display()),
    )
}

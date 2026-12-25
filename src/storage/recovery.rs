use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    domain::DisplaySnapshot,
    error::AppError,
    storage::{atomic_write, preserve_invalid, sibling_path, sync_parent_directory},
};

pub struct RecoveryJournal {
    path: PathBuf,
}

impl RecoveryJournal {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn load(&self) -> Result<Option<DisplaySnapshot>, AppError> {
        let contents = match fs::read(&self.path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(recovery_io_error(
                    "read_recovery_journal_failed",
                    &self.path,
                    error,
                ));
            }
        };

        serde_json::from_slice(&contents)
            .map(Some)
            .map_err(|error| invalid_recovery_journal(&self.path, &contents, error))
    }

    /// Whether loading failed because the saved desktop itself is damaged, so that trying again
    /// cannot help.
    pub fn is_unreadable(error: &AppError) -> bool {
        matches!(
            error.code(),
            "invalid_recovery_journal" | "invalid_recovery_journal_preservation_failed"
        )
    }

    pub fn write(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        snapshot.validate()?;
        let contents = serde_json::to_vec_pretty(snapshot).map_err(|error| {
            AppError::recovery(
                "serialize_recovery_journal_failed",
                format!("Could not serialize the recovery journal: {error}"),
            )
        })?;

        atomic_write(&self.path, &contents)
            .map_err(|error| recovery_io_error("write_recovery_journal_failed", &self.path, error))
    }

    /// Keeps the saved desktop under another name, where nothing looks for it.
    pub fn set_aside(&self) -> Result<(), AppError> {
        fs::rename(&self.path, sibling_path(&self.path, "old")).map_err(|error| {
            recovery_io_error("set_recovery_journal_aside_failed", &self.path, error)
        })
    }

    pub fn clear(&self) -> Result<(), AppError> {
        match fs::remove_file(&self.path) {
            Ok(()) => {
                let parent = self
                    .path
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."));
                sync_parent_directory(parent).map_err(|error| {
                    recovery_io_error("sync_recovery_journal_parent_failed", parent, error)
                })?;
                Ok(())
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(recovery_io_error(
                "clear_recovery_journal_failed",
                &self.path,
                error,
            )),
        }
    }
}

fn invalid_recovery_journal(path: &Path, contents: &[u8], error: serde_json::Error) -> AppError {
    match preserve_invalid(path, contents) {
        Ok(copy_path) => AppError::recovery(
            "invalid_recovery_journal",
            format!(
                "The recovery journal is invalid and was preserved at {}: {error}",
                copy_path.display()
            ),
        ),
        Err(copy_error) => AppError::recovery(
            "invalid_recovery_journal_preservation_failed",
            format!(
                "The recovery journal is invalid ({error}) and could not be preserved: {copy_error}"
            ),
        ),
    }
}

fn recovery_io_error(code: &str, path: &Path, error: io::Error) -> AppError {
    AppError::recovery(
        code,
        format!("Could not access {}: {error}", path.display()),
    )
}

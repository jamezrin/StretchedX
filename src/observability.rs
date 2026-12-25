use std::{
    fs,
    path::{Path, PathBuf},
};

use tracing_appender::{
    non_blocking::{NonBlocking, WorkerGuard},
    rolling::{RollingFileAppender, Rotation},
};
use tracing_subscriber::util::SubscriberInitExt;

use crate::error::AppError;

/// Two weeks of daily logs is enough to diagnose a report without growing forever.
pub const MAX_LOG_FILES: usize = 14;

pub struct LogGuard {
    _worker: WorkerGuard,
}

pub fn log_directory(app_config_directory: &Path) -> PathBuf {
    app_config_directory.join("logs")
}

pub fn initialize(app_config_directory: &Path) -> Result<LogGuard, AppError> {
    let log_directory = log_directory(app_config_directory);
    fs::create_dir_all(&log_directory).map_err(|error| {
        AppError::storage(
            "create_log_directory_failed",
            format!(
                "Could not create the local log directory {}: {error}",
                log_directory.display()
            ),
        )
    })?;

    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("stretchedx.log")
        .max_log_files(MAX_LOG_FILES)
        .build(&log_directory)
        .map_err(|error| {
            AppError::storage(
                "create_log_file_failed",
                format!(
                    "Could not create a log file in {}: {error}",
                    log_directory.display()
                ),
            )
        })?;
    let (writer, worker) = tracing_appender::non_blocking(appender);
    install_subscriber(writer)?;

    Ok(LogGuard { _worker: worker })
}

fn install_subscriber(writer: NonBlocking) -> Result<(), AppError> {
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(writer)
        .finish()
        .try_init()
        .map_err(|error| {
            AppError::storage(
                "initialize_logging_failed",
                format!("Could not initialize local tracing: {error}"),
            )
        })
}

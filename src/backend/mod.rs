use async_trait::async_trait;

use crate::{
    domain::{BackendCapabilities, Display, DisplaySettings, DisplaySnapshot, GameProfile},
    error::AppError,
};

pub mod gamescope;
#[cfg(target_os = "linux")]
mod linux_displays;
pub mod windows;

/// Whether a saved desktop cannot be put back for as long as the same monitors are connected as now.
pub fn does_not_fit(error: &AppError) -> bool {
    matches!(
        error.code(),
        "unsafe_windows_restore_topology" | "invalid_windows_snapshot" | "wrong_snapshot_backend"
    )
}

/// Platform-neutral boundary for display discovery and reversible changes.
#[async_trait]
pub trait DisplayBackend: Send + Sync {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError>;

    async fn list_displays(&self) -> Result<Vec<Display>, AppError>;

    async fn snapshot(&self) -> Result<DisplaySnapshot, AppError>;

    async fn apply(&self, profile: &GameProfile) -> Result<(), AppError>;

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError>;

    /// What starts a game with these settings, where the screen itself is never switched.
    fn launch_options(&self, settings: &DisplaySettings) -> Result<String, AppError> {
        let _ = settings;
        Err(AppError::unsupported(
            "unsupported_launch_options",
            "Launch options are only available on Linux.",
        ))
    }
}

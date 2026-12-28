use async_trait::async_trait;

use crate::{
    domain::{BackendCapabilities, Display, DisplaySettings, DisplaySnapshot, GameProfile},
    error::AppError,
};

pub mod choice;
pub mod gamescope;
pub mod gnome;
pub mod hdr;
#[cfg(target_os = "linux")]
mod linux_displays;
#[cfg(target_os = "linux")]
pub mod plasma;
pub mod scaling;
pub mod sizes;
pub mod vibrance;
pub mod vrr;
pub mod windows;

/// A successful driver write, without the device path or vendor-specific setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverOutcome {
    ScalingEnabled,
    ScalingRestored,
    VibranceChanged,
    VibranceRestored,
}

/// Whether a saved desktop cannot be put back for as long as the same monitors are connected as now.
pub fn does_not_fit(error: &AppError) -> bool {
    matches!(
        error.code(),
        "unsafe_windows_restore_topology"
            | "hdr_unavailable"
            | "invalid_windows_snapshot"
            | "unsafe_gnome_restore_layout"
            | "invalid_gnome_snapshot"
            | choice::SAVED_BY_ANOTHER
    )
}

/// Platform-neutral boundary for display discovery and reversible changes.
#[async_trait]
pub trait DisplayBackend: Send + Sync {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError>;

    async fn list_displays(&self) -> Result<Vec<Display>, AppError>;

    /// What `profile` is about to change, for putting it back later.
    async fn snapshot(&self, profile: &GameProfile) -> Result<DisplaySnapshot, AppError>;

    /// Switches for `profile`. `before` was taken for it just now and is already on disk. When it
    /// could not put the screen back from how that is now, nothing may be changed.
    ///
    /// A failure may leave the screen changed. Whoever called this puts `before` back then, so the
    /// error says why the switch failed, even if a backend tried to undo that itself.
    async fn apply(&self, profile: &GameProfile, before: &DisplaySnapshot) -> Result<(), AppError>;

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError>;

    /// Only after the player agreed to replace a manually changed mode.
    async fn restore_confirmed(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        self.restore(snapshot).await
    }

    /// What starts a game with these settings, where the screen itself is never switched.
    fn launch_options(&self, settings: &DisplaySettings) -> Result<String, AppError> {
        let _ = settings;
        Err(AppError::unsupported(
            "unsupported_launch_options",
            "Launch options are only available on Linux.",
        ))
    }
}

//! Switching the monitor on GNOME, through the same door as its own display settings.
//!
//! Every change is a temporary one: GNOME never writes it down, so signing in again always brings
//! back the desktop from its settings. GNOME decides nothing about how a picture smaller than the
//! monitor fills it, and has no way to ask. That is up to the graphics driver and the monitor.

use async_trait::async_trait;
use chrono::Utc;

use crate::{
    backend::{DisplayBackend, choice::SAVED_BY_ANOTHER, vrr},
    domain::{BackendCapabilities, Display, DisplaySnapshot, GameProfile, SCHEMA_VERSION},
    error::AppError,
};

#[cfg(target_os = "linux")]
mod bus;
pub mod layout;

#[cfg(target_os = "linux")]
pub use bus::SessionBus;
use layout::{Desktop, Layout};

pub const BACKEND_ID: &str = "gnome-display-config";
/// How often to plan again when the monitors change between looking and switching.
const ATTEMPTS: u32 = 3;

/// GNOME's display settings.
#[async_trait]
pub trait DisplayConfig: Send + Sync {
    async fn desktop(&self) -> Result<Desktop, AppError>;

    /// Changes the monitors until the end of the session at most. `planned_for` is the desktop that
    /// `layout` was made from.
    async fn apply(&self, planned_for: &Desktop, layout: &Layout) -> Result<(), AppError>;
}

pub struct GnomeBackend<C> {
    config: C,
    report: Box<dyn Fn(AppError) + Send + Sync>,
}

impl<C: DisplayConfig> GnomeBackend<C> {
    pub fn new(config: C) -> Self {
        Self {
            config,
            report: Box::new(|error| tracing::warn!(%error)),
        }
    }

    pub fn with_report(mut self, report: impl Fn(AppError) + Send + Sync + 'static) -> Self {
        self.report = Box::new(report);
        self
    }

    fn warn(&self, code: &str) {
        (self.report)(AppError::backend(
            code,
            "GNOME could not use the requested refresh variant.",
            None,
        ));
    }

    fn capabilities_value() -> BackendCapabilities {
        BackendCapabilities {
            game_resolution: true,
            output_resolution: true,
            refresh_rate: true,
            scaling_stretch: true,
            scaling_native: true,
            physical_switching: true,
            snapshot_restoration: true,
            signal_follows_game: true,
            desktop_scale: true,
            other_monitors_off: true,
            // On Wayland, GNOME does not tell other programs which window is in front.
            follows_front: false,
            ..BackendCapabilities::none()
        }
    }

    /// Changes the monitors to what `plan` makes of them, and checks that it came out that way.
    async fn change(
        &self,
        warning: &str,
        retry_policy: bool,
        plan: impl Fn(&Desktop) -> Result<(Layout, bool), AppError> + Send + Sync,
    ) -> Result<(), AppError> {
        let mut desktop = self.config.desktop().await?;
        let mut attempt = 1;
        let (layout, mismatch) = loop {
            let (layout, mismatch) = plan(&desktop)?;
            if layout.same_as(&desktop.layout) {
                if mismatch {
                    self.warn(warning);
                }
                return Ok(());
            }
            let Err(error) = self.config.apply(&desktop, &layout).await else {
                break (layout, mismatch);
            };
            let newer = self.config.desktop().await?;
            // A stale serial rejects the whole plan before Mutter tries the variant.
            if newer.serial != desktop.serial && attempt < ATTEMPTS {
                tracing::info!(%error, "the monitors changed meanwhile, so planning again");
                desktop = newer;
                attempt += 1;
                continue;
            }
            if newer.layout.same_except_vrr(&layout) && !newer.layout.same_as(&layout) {
                self.warn(warning);
                return Ok(());
            }
            if newer.serial == desktop.serial && retry_policy {
                let fallback = newer.retaining_policy(layout.clone());
                if !fallback.same_as(&layout) {
                    self.config.apply(&newer, &fallback).await?;
                    break (fallback, true);
                }
            }
            return Err(error);
        };
        let actual = self.config.desktop().await?.layout;
        if actual.same_except_vrr(&layout) {
            if mismatch || !actual.same_as(&layout) {
                self.warn(warning);
            }

            return Ok(());
        }
        Err(AppError::backend(
            "display_topology_verification_failed",
            "GNOME changed the monitors, but not as asked.",
            None,
        ))
    }
}

/// The saved desktop on the monitors that are connected now.
fn refit(desktop: &Desktop, saved: &Layout) -> Result<(Layout, bool), AppError> {
    desktop.refitted(saved).map_err(|reason| {
        AppError::validation(
            "unsafe_gnome_restore_layout",
            format!("The saved desktop does not fit the monitors: {reason}."),
        )
    })
}

fn saved_layout(snapshot: &DisplaySnapshot) -> Result<Layout, AppError> {
    snapshot.validate()?;
    if snapshot.backend_id != BACKEND_ID {
        return Err(AppError::validation(
            SAVED_BY_ANOTHER,
            format!(
                "Expected a {BACKEND_ID} snapshot, but received {}.",
                snapshot.backend_id
            ),
        ));
    }
    serde_json::from_value(snapshot.payload.clone()).map_err(|error| {
        AppError::validation(
            "invalid_gnome_snapshot",
            format!("The saved GNOME desktop is invalid: {error}"),
        )
    })
}

#[async_trait]
impl<C: DisplayConfig> DisplayBackend for GnomeBackend<C> {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        Ok(Self::capabilities_value())
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        self.config.desktop().await?.displays()
    }

    async fn snapshot(&self, _profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        let layout = self.config.desktop().await?.layout;
        let count = layout.areas.len();
        let payload = serde_json::to_value(layout).map_err(|error| {
            AppError::backend(
                "gnome_snapshot_serialization_failed",
                format!("Could not serialize the GNOME desktop: {error}"),
                None,
            )
        })?;
        Ok(DisplaySnapshot {
            schema_version: SCHEMA_VERSION,
            backend_id: BACKEND_ID.into(),
            captured_at: Utc::now(),
            payload,
            summary: format!("GNOME desktop with {count} active area(s)"),
            driver_scaling: Vec::new(),
            driver_vibrance: Vec::new(),
            hdr: Vec::new(),
            vrr: Vec::new(),
            added_sizes: Vec::new(),
        })
    }

    async fn apply(&self, profile: &GameProfile, before: &DisplaySnapshot) -> Result<(), AppError> {
        profile.validate(&Self::capabilities_value())?;
        let before = saved_layout(before)?;
        self.change(
            vrr::NOT_APPLIED,
            profile.display_settings.vrr.is_some(),
            |desktop| {
                // A monitor that was plugged in since could not be put back.
                refit(desktop, &before)?;
                desktop.switched(&profile.target_display_id, &profile.display_settings)
            },
        )
        .await
    }

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        let saved = saved_layout(snapshot)?;
        self.change(vrr::NOT_PUT_BACK, true, |desktop| refit(desktop, &saved))
            .await
    }
}

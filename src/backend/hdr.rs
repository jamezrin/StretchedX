//! HDR belongs to a monitor. Keep its desktop preference with the mode recovery data.

use async_trait::async_trait;

use super::DisplayBackend;
use crate::{
    domain::{BackendCapabilities, Display, DisplaySnapshot, GameProfile, HdrState},
    error::AppError,
};

pub trait HdrControl: Send + Sync {
    /// None means this monitor does not offer a reversible HDR setting.
    fn read(&self, display_id: &str) -> Result<Option<bool>, AppError>;
    fn set(&self, display_id: &str, enabled: bool) -> Result<(), AppError>;
}

pub struct HdrBackend<B, H> {
    screen: B,
    control: H,
}

impl<B, H: HdrControl> HdrBackend<B, H> {
    pub fn new(screen: B, control: H) -> Self {
        Self { screen, control }
    }

    fn ensure(&self, id: &str, enabled: bool) -> Result<(), AppError> {
        match self.control.read(id)? {
            Some(current) if current == enabled => return Ok(()),
            Some(_) => {
                self.control.set(id, enabled)?;
                if self.control.read(id)? == Some(enabled) {
                    return Ok(());
                }
            }
            None => {
                return Err(AppError::validation(
                    "hdr_unavailable",
                    "This monitor no longer offers HDR.",
                ));
            }
        }
        Err(AppError::backend(
            "hdr_not_changed",
            "The monitor did not accept the HDR setting.",
            None,
        ))
    }
}

#[async_trait]
impl<B: DisplayBackend, H: HdrControl> DisplayBackend for HdrBackend<B, H> {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        self.screen.capabilities().await
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        let mut displays = self.screen.list_displays().await?;
        for display in &mut displays {
            display.hdr = self.control.read(&display.id).unwrap_or_default();
        }
        Ok(displays)
    }

    async fn snapshot(&self, profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        let mut before = self.screen.snapshot(profile).await?;
        let id = &profile.target_display_id;
        if profile.display_settings.hdr.is_some()
            && let Some(enabled) = self.control.read(id)?
        {
            before.hdr.push(HdrState {
                display_id: id.clone(),
                enabled,
            });
        }
        Ok(before)
    }

    async fn apply(&self, profile: &GameProfile, before: &DisplaySnapshot) -> Result<(), AppError> {
        self.screen.apply(profile, before).await?;
        let id = &profile.target_display_id;
        if let Some(enabled) = profile.display_settings.hdr
            && before.hdr.iter().any(|state| state.display_id == *id)
        {
            self.ensure(id, enabled)?;
        }
        Ok(())
    }

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        // Check the saved topology before touching any monitor's HDR preference.
        self.screen.restore(snapshot).await?;
        let mut result = Ok(());
        for state in &snapshot.hdr {
            // A failed monitor keeps the journal for a retry without holding up the others.
            result = result.and(self.ensure(&state.display_id, state.enabled));
        }
        result
    }
}

//! Reversible driver preferences. The driver reports a setting, not frame delivery.
use super::DisplayBackend;
use crate::{
    domain::{BackendCapabilities, Display, DisplaySnapshot, GameProfile, Vrr, VrrState},
    error::AppError,
};
use async_trait::async_trait;
use std::{sync::Arc, time::Duration};

const RESTORE_RETRIES: usize = 2;

pub const NOT_APPLIED: &str = "vrr_not_applied";
pub const NOT_PUT_BACK: &str = "vrr_not_put_back";

pub trait VrrControl: Send + Sync {
    /// None means that support or the exact monitor could not be established.
    fn read(&self, id: &str) -> Result<Option<bool>, AppError>;
    fn set(&self, id: &str, enabled: bool) -> Result<(), AppError>;
}

pub struct VrrBackend<B> {
    screen: B,
    control: Option<Arc<dyn VrrControl>>,
    report: Box<dyn Fn(AppError) + Send + Sync>,
}

impl<B> VrrBackend<B> {
    pub fn new(
        screen: B,
        control: Option<Arc<dyn VrrControl>>,
        report: impl Fn(AppError) + Send + Sync + 'static,
    ) -> Self {
        Self {
            screen,
            control,
            report: Box::new(report),
        }
    }

    fn read(&self, id: &str) -> Result<bool, AppError> {
        if let Some(control) = &self.control
            && let Some(enabled) = control.read(id)?
        {
            return Ok(enabled);
        }
        Err(AppError::unsupported(
            "vrr_unavailable",
            "Variable refresh rate is unavailable.",
        ))
    }

    // A monitor can reappear in the driver shortly after the desktop is back.
    // Retry reads only. A late acknowledgement must never cause a second write.
    async fn read_after_change(
        &self,
        id: &str,
        expected: Option<bool>,
        retries: usize,
    ) -> Result<bool, AppError> {
        let mut reading = self.read(id);
        for _ in 0..retries {
            if reading
                .as_ref()
                .is_ok_and(|value| expected.is_none_or(|wanted| wanted == *value))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            reading = self.read(id);
        }
        reading
    }

    async fn ensure(&self, id: &str, enabled: bool, retries: usize) -> Result<(), AppError> {
        if self.read_after_change(id, None, retries).await? == enabled {
            return Ok(());
        }
        if let Some(control) = &self.control {
            control.set(id, enabled)?;
            if self.read_after_change(id, Some(enabled), retries).await? == enabled {
                return Ok(());
            }
        }
        Err(AppError::backend(
            "vrr_mismatch",
            "The driver did not confirm the requested preference.",
            None,
        ))
    }

    fn warn(&self, code: &str, error: AppError) {
        (self.report)(AppError::backend(
            code,
            error.to_string(),
            error.platform_code,
        ));
    }
}

#[async_trait]
impl<B: DisplayBackend> DisplayBackend for VrrBackend<B> {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        self.screen.capabilities().await
    }
    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        let mut displays = self.screen.list_displays().await?;
        for display in &mut displays {
            display.vrr = self.read(&display.id).ok().map(Vrr::DriverPreference);
        }
        Ok(displays)
    }
    async fn snapshot(&self, profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        let mut before = self.screen.snapshot(profile).await?;
        let id = &profile.target_display_id;
        if profile.display_settings.vrr.is_some() {
            match self.read(id) {
                Ok(enabled) => before.vrr.push(VrrState {
                    display_id: id.clone(),
                    enabled,
                }),
                Err(error) => self.warn(NOT_APPLIED, error),
            }
        }
        Ok(before)
    }
    async fn apply(&self, profile: &GameProfile, before: &DisplaySnapshot) -> Result<(), AppError> {
        self.screen.apply(profile, before).await?;
        let id = &profile.target_display_id;
        if let Some(enabled) = profile.display_settings.vrr
            && before.vrr.iter().any(|entry| entry.display_id == *id)
            && let Err(error) = self.ensure(id, enabled, 0).await
        {
            self.warn(NOT_APPLIED, error);
        }
        Ok(())
    }
    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        self.screen.restore(snapshot).await?;
        for entry in &snapshot.vrr {
            if let Err(error) = self
                .ensure(&entry.display_id, entry.enabled, RESTORE_RETRIES)
                .await
            {
                self.warn(NOT_PUT_BACK, error);
            }
        }
        Ok(())
    }
}

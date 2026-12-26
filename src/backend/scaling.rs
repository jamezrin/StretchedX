//! Full-screen scaling in the graphics driver.
//!
//! Windows treats a request to stretch as a wish, and the driver's own setting wins. This is where
//! that setting is changed for as long as a game's settings are on, if its profile asks for it.
//! [`ScalingDriver`] is the seam: one adapter for each vendor, and nothing else knows them.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use super::{DisplayBackend, DriverOutcome};
use crate::{
    domain::{
        BackendCapabilities, Display, DisplaySettings, DisplaySnapshot, DriverScaling, GameProfile,
        GpuVendor,
    },
    error::AppError,
};

/// One vendor's graphics driver. Monitors are named by [`Display::id`].
pub trait ScalingDriver: Send + Sync {
    fn vendor(&self) -> GpuVendor;

    /// The monitors whose scaling this driver can change, with how each is set now. Monitors on
    /// another vendor's card are left out, because a computer can have both.
    fn settings(&self) -> Result<Vec<(String, Value)>, AppError>;

    /// Whether a monitor with this setting, from [`Self::settings`], already gets every picture
    /// stretched over all of it. Then there is nothing to change, and a change could make the
    /// monitor go dark for a moment.
    fn fills_screen(&self, setting: &Value) -> bool;

    /// Makes the graphics card stretch every picture over the whole monitor.
    fn fill_screen(&self, display_id: &str) -> Result<(), AppError>;

    /// Goes back to what [`Self::settings`] once said.
    fn put_back(&self, display_id: &str, setting: &Value) -> Result<(), AppError>;
}

impl<T: ScalingDriver + ?Sized> ScalingDriver for Arc<T> {
    fn vendor(&self) -> GpuVendor {
        (**self).vendor()
    }

    fn settings(&self) -> Result<Vec<(String, Value)>, AppError> {
        (**self).settings()
    }

    fn fills_screen(&self, setting: &Value) -> bool {
        (**self).fills_screen(setting)
    }

    fn fill_screen(&self, display_id: &str) -> Result<(), AppError> {
        (**self).fill_screen(display_id)
    }

    fn put_back(&self, display_id: &str, setting: &Value) -> Result<(), AppError> {
        (**self).put_back(display_id, setting)
    }
}

/// Switches the screen with `screen`, and the driver's scaling along with it.
///
/// Scaling is an extra. A driver that fails never keeps a game from being switched for, or the
/// desktop from coming back; the failure is only reported.
pub struct ScaledBackend<B> {
    screen: B,
    drivers: Vec<Box<dyn ScalingDriver>>,
    report: Box<dyn Fn(AppError) + Send + Sync>,
    outcome: Box<dyn Fn(DriverOutcome) + Send + Sync>,
}

impl<B: DisplayBackend> ScaledBackend<B> {
    pub fn new(
        screen: B,
        drivers: Vec<Box<dyn ScalingDriver>>,
        report: impl Fn(AppError) + Send + Sync + 'static,
    ) -> Self {
        Self {
            screen,
            drivers,
            report: Box::new(report),
            outcome: Box::new(|_| {}),
        }
    }

    pub fn with_outcomes(
        mut self,
        outcome: impl Fn(DriverOutcome) + Send + Sync + 'static,
    ) -> Self {
        self.outcome = Box::new(outcome);
        self
    }

    /// What has to change for a monitor to be filled: its driver and how it is set. `None` when no
    /// driver has that monitor, or when it is filled already.
    fn scaling_to_change(&self, display_id: &str) -> Result<Option<DriverScaling>, AppError> {
        let mut failure = None;
        for driver in &self.drivers {
            match driver.settings() {
                Ok(settings) => {
                    let found = settings
                        .into_iter()
                        .find(|(id, _)| id.eq_ignore_ascii_case(display_id));
                    if let Some((display_id, setting)) = found {
                        return Ok((!driver.fills_screen(&setting)).then(|| DriverScaling {
                            vendor: driver.vendor(),
                            display_id,
                            setting,
                        }));
                    }
                }
                Err(error) => failure = Some(error),
            }
        }
        failure.map_or(Ok(None), Err)
    }

    fn driver(&self, vendor: GpuVendor) -> Result<&dyn ScalingDriver, AppError> {
        let mut drivers = self.drivers.iter();
        drivers
            .find(|driver| driver.vendor() == vendor)
            .map(|driver| &**driver)
            .ok_or_else(|| {
                AppError::unsupported(
                    "scaling_driver_missing",
                    format!("The {vendor:?} driver is not available."),
                )
            })
    }

    fn put_back(&self, scaling: &DriverScaling) -> Result<(), AppError> {
        self.driver(scaling.vendor)?
            .put_back(&scaling.display_id, &scaling.setting)
    }

    fn failed(&self, code: &str, error: &AppError) {
        (self.report)(AppError::backend(
            code,
            error.to_string(),
            error.platform_code,
        ));
    }
}

fn wants_scaling(settings: &DisplaySettings) -> bool {
    settings.use_driver_scaling && settings.stretches()
}

pub const NOT_TURNED_ON: &str = "driver_scaling_not_turned_on";
pub const NOT_PUT_BACK: &str = "driver_scaling_not_put_back";

#[async_trait]
impl<B: DisplayBackend> DisplayBackend for ScaledBackend<B> {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        self.screen.capabilities().await
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        let mut displays = self.screen.list_displays().await?;
        for driver in &self.drivers {
            let settings = driver.settings().unwrap_or_else(|error| {
                tracing::warn!(vendor = ?driver.vendor(), %error, "could not read the driver's scaling");
                Vec::new()
            });
            for display in &mut displays {
                if let Some((_, setting)) = settings.iter().find(|(id, _)| *id == display.id) {
                    display.scaling_driver = Some(driver.vendor());
                    display.scaling_on = driver.fills_screen(setting);
                }
            }
        }
        Ok(displays)
    }

    async fn snapshot(&self, profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        let mut snapshot = self.screen.snapshot(profile).await?;
        if wants_scaling(&profile.display_settings) {
            match self.scaling_to_change(&profile.target_display_id) {
                Ok(scaling) => snapshot.driver_scaling.extend(scaling),
                // Without the old setting it is not changed either.
                Err(error) => self.failed(NOT_TURNED_ON, &error),
            }
        }
        Ok(snapshot)
    }

    async fn apply(&self, profile: &GameProfile, before: &DisplaySnapshot) -> Result<(), AppError> {
        // The driver goes second: Windows' switch does not touch its setting, and this way both
        // report the stretch.
        self.screen.apply(profile, before).await?;
        for scaling in &before.driver_scaling {
            let filled = self
                .driver(scaling.vendor)
                .and_then(|driver| driver.fill_screen(&scaling.display_id));
            match filled {
                Ok(()) => (self.outcome)(DriverOutcome::ScalingEnabled),
                Err(error) => self.failed(NOT_TURNED_ON, &error),
            }
        }
        Ok(())
    }

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        self.screen.restore(snapshot).await?;
        for scaling in &snapshot.driver_scaling {
            // A lasting failure would otherwise hold back every game after this one.
            match self.put_back(scaling) {
                Ok(()) => (self.outcome)(DriverOutcome::ScalingRestored),
                Err(error) => self.failed(NOT_PUT_BACK, &error),
            }
        }
        Ok(())
    }

    fn launch_options(&self, settings: &DisplaySettings) -> Result<String, AppError> {
        self.screen.launch_options(settings)
    }
}

//! Color vibrance and saturation in the graphics driver.
//!
//! Players often boost color vibrance during a game and want their normal desktop colors back as
//! soon as they leave it. [`VibranceDriver`] is the vendor seam: each adapter translates a neutral
//! `0..=100` percentage (`50` is neutral, `0` is grayscale, `100` is maximum boost) into its own
//! driver range and remembers the raw setting so [`DisplaySnapshot`] can put it back without
//! rounding drift.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use super::{DisplayBackend, DriverOutcome};
use crate::{
    domain::{
        BackendCapabilities, Display, DisplaySettings, DisplaySnapshot, DriverVibrance,
        GameProfile, GpuVendor,
    },
    error::AppError,
};

/// One vendor's graphics driver color vibrance control. Monitors are named by [`Display::id`].
pub trait VibranceDriver: Send + Sync {
    fn vendor(&self) -> GpuVendor;

    /// The monitors whose color vibrance this driver can change, with how each is set now.
    /// Monitors on another vendor's card are left out, because a computer can have both.
    fn settings(&self) -> Result<Vec<(String, Value)>, AppError>;

    /// Sets color vibrance on a `0..=100` scale (`50` is neutral, `100` is maximum boost).
    fn set_vibrance(&self, display_id: &str, percent: u8) -> Result<(), AppError>;

    /// Goes back to what [`Self::settings`] once said.
    fn put_back(&self, display_id: &str, setting: &Value) -> Result<(), AppError>;
}

impl<T: VibranceDriver + ?Sized> VibranceDriver for Arc<T> {
    fn vendor(&self) -> GpuVendor {
        (**self).vendor()
    }

    fn settings(&self) -> Result<Vec<(String, Value)>, AppError> {
        (**self).settings()
    }

    fn set_vibrance(&self, display_id: &str, percent: u8) -> Result<(), AppError> {
        (**self).set_vibrance(display_id, percent)
    }

    fn put_back(&self, display_id: &str, setting: &Value) -> Result<(), AppError> {
        (**self).put_back(display_id, setting)
    }
}

/// Switches the screen with `screen`, and the driver's color vibrance along with it.
///
/// Vibrance is an extra. A driver that fails never keeps a game from being switched for, or the
/// desktop from coming back; the failure is only reported.
pub struct VibranceBackend<B> {
    screen: B,
    drivers: Vec<Box<dyn VibranceDriver>>,
    report: Box<dyn Fn(AppError) + Send + Sync>,
    outcome: Box<dyn Fn(DriverOutcome) + Send + Sync>,
}

impl<B: DisplayBackend> VibranceBackend<B> {
    pub fn new(
        screen: B,
        drivers: Vec<Box<dyn VibranceDriver>>,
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

    /// The driver of a monitor and how its vibrance is set, or `None` when no driver has it.
    fn vibrance_of(&self, display_id: &str) -> Result<Option<DriverVibrance>, AppError> {
        let mut failure = None;
        for driver in &self.drivers {
            match driver.settings() {
                Ok(settings) => {
                    let found = settings
                        .into_iter()
                        .find(|(id, _)| id.eq_ignore_ascii_case(display_id));
                    if let Some((display_id, setting)) = found {
                        return Ok(Some(DriverVibrance {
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

    fn driver(&self, vendor: GpuVendor) -> Result<&dyn VibranceDriver, AppError> {
        let mut drivers = self.drivers.iter();
        drivers
            .find(|driver| driver.vendor() == vendor)
            .map(|driver| &**driver)
            .ok_or_else(|| {
                AppError::unsupported(
                    "vibrance_driver_missing",
                    format!("The {vendor:?} driver is not available."),
                )
            })
    }

    fn put_back(&self, vibrance: &DriverVibrance) -> Result<(), AppError> {
        self.driver(vibrance.vendor)?
            .put_back(&vibrance.display_id, &vibrance.setting)
    }

    fn failed(&self, code: &str, error: &AppError) {
        (self.report)(AppError::backend(
            code,
            error.to_string(),
            error.platform_code,
        ));
    }
}

pub const DISCOVERY_FAILED: &str = "driver_vibrance_discovery_failed";
pub const NOT_APPLIED: &str = "driver_vibrance_not_applied";
pub const NOT_PUT_BACK: &str = "driver_vibrance_not_put_back";

#[async_trait]
impl<B: DisplayBackend> DisplayBackend for VibranceBackend<B> {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        self.screen.capabilities().await
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        let mut displays = self.screen.list_displays().await?;
        for driver in &self.drivers {
            let settings = driver.settings().unwrap_or_else(|error| {
                tracing::warn!(
                    vendor = ?driver.vendor(),
                    %error,
                    "could not read the driver's color vibrance"
                );
                self.failed(DISCOVERY_FAILED, &error);
                Vec::new()
            });
            for display in &mut displays {
                if settings.iter().any(|(id, _)| *id == display.id) {
                    display.vibrance_driver = Some(driver.vendor());
                }
            }
        }
        Ok(displays)
    }

    async fn snapshot(&self, profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        let mut snapshot = self.screen.snapshot(profile).await?;
        if profile.display_settings.color_vibrance.is_some() {
            match self.vibrance_of(&profile.target_display_id) {
                Ok(vibrance) => snapshot.driver_vibrance.extend(vibrance),
                // Without the old setting it is not changed either.
                Err(error) => self.failed(NOT_APPLIED, &error),
            }
        }
        Ok(snapshot)
    }

    async fn apply(&self, profile: &GameProfile, before: &DisplaySnapshot) -> Result<(), AppError> {
        self.screen.apply(profile, before).await?;
        if let Some(percent) = profile.display_settings.color_vibrance {
            for vibrance in &before.driver_vibrance {
                let applied = self
                    .driver(vibrance.vendor)
                    .and_then(|driver| driver.set_vibrance(&vibrance.display_id, percent));
                match applied {
                    Ok(()) => (self.outcome)(DriverOutcome::VibranceChanged),
                    Err(error) => self.failed(NOT_APPLIED, &error),
                }
            }
        }
        Ok(())
    }

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        self.screen.restore(snapshot).await?;
        for vibrance in &snapshot.driver_vibrance {
            // A lasting failure would otherwise hold back every game after this one.
            match self.put_back(vibrance) {
                Ok(()) => (self.outcome)(DriverOutcome::VibranceRestored),
                Err(error) => self.failed(NOT_PUT_BACK, &error),
            }
        }
        Ok(())
    }

    fn launch_options(&self, settings: &DisplaySettings) -> Result<String, AppError> {
        self.screen.launch_options(settings)
    }
}

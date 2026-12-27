//! Game sizes that a monitor does not list.
//!
//! Windows only switches to sizes that the graphics driver lists for a monitor. This is where one is
//! added for as long as a game's settings are on. [`SizeDriver`] is the seam: one adapter for each
//! vendor, and nothing else knows them.

use std::sync::Arc;

use async_trait::async_trait;

use super::DisplayBackend;
use crate::{
    domain::{
        AddedSize, BackendCapabilities, Display, DisplayMode, DisplaySettings, DisplaySnapshot,
        GameProfile, GpuVendor, Resolution,
    },
    error::AppError,
};

/// One vendor's graphics driver. Monitors are named by [`Display::id`].
pub trait SizeDriver: Send + Sync {
    fn vendor(&self) -> GpuVendor;

    /// The monitors that this driver can add sizes for.
    fn monitors(&self) -> Result<Vec<String>, AppError>;

    /// Whether someone already added this size in the driver. It is theirs then, and stays.
    fn has(&self, display_id: &str, size: Resolution) -> Result<bool, AppError>;

    /// Adds a size. The monitor itself keeps getting `signal`, so it never has to understand the
    /// new size.
    fn add(&self, display_id: &str, size: Resolution, signal: DisplayMode) -> Result<(), AppError>;

    /// Takes a size away again. One that is not there is no failure: a crash can come between
    /// writing down that a size will be added and adding it.
    fn remove(&self, display_id: &str, size: Resolution) -> Result<(), AppError>;
}

impl<T: SizeDriver + ?Sized> SizeDriver for Arc<T> {
    fn vendor(&self) -> GpuVendor {
        (**self).vendor()
    }

    fn monitors(&self) -> Result<Vec<String>, AppError> {
        (**self).monitors()
    }

    fn has(&self, display_id: &str, size: Resolution) -> Result<bool, AppError> {
        (**self).has(display_id, size)
    }

    fn add(&self, display_id: &str, size: Resolution, signal: DisplayMode) -> Result<(), AppError> {
        (**self).add(display_id, size, signal)
    }

    fn remove(&self, display_id: &str, size: Resolution) -> Result<(), AppError> {
        (**self).remove(display_id, size)
    }
}

/// Switches the screen with `screen`, after adding the game's size where the monitor lacks it.
///
/// A driver that fails is not the end: the screen is asked for the size all the same, and says
/// itself when it cannot show it.
pub struct SizedBackend<B> {
    screen: B,
    drivers: Vec<Box<dyn SizeDriver>>,
    report: Box<dyn Fn(AppError) + Send + Sync>,
}

pub const NOT_REMOVED: &str = "driver_size_not_removed";

impl<B: DisplayBackend> SizedBackend<B> {
    /// `report` hears about sizes that could not be taken away again.
    pub fn new(
        screen: B,
        drivers: Vec<Box<dyn SizeDriver>>,
        report: impl Fn(AppError) + Send + Sync + 'static,
    ) -> Self {
        Self {
            screen,
            drivers,
            report: Box::new(report),
        }
    }

    fn driver(&self, vendor: GpuVendor) -> Result<&dyn SizeDriver, AppError> {
        let mut drivers = self.drivers.iter();
        drivers
            .find(|driver| driver.vendor() == vendor)
            .map(|driver| &**driver)
            .ok_or_else(|| {
                AppError::unsupported(
                    "size_driver_missing",
                    format!("The {vendor:?} driver is not available."),
                )
            })
    }

    /// The driver that has this monitor. Those that cannot say are passed over.
    fn driver_of(&self, display_id: &str) -> Option<&dyn SizeDriver> {
        let mut drivers = self.drivers.iter();
        drivers
            .find(|driver| monitors_of(&***driver).iter().any(|id| id == display_id))
            .map(|driver| &**driver)
    }

    /// What has to be added for a game, or `None` when its monitor has the size or no driver can.
    async fn size_to_add(&self, profile: &GameProfile) -> Result<Option<AddedSize>, AppError> {
        let settings = &profile.display_settings;
        if self.drivers.is_empty() || settings.game_resolution == settings.output_resolution {
            return Ok(None);
        }
        let displays = self.screen.list_displays().await?;
        let display = displays
            .iter()
            .find(|display| display.id.eq_ignore_ascii_case(&profile.target_display_id));
        let Some(display) = display.filter(|display| !display.lists(settings.game_resolution))
        else {
            return Ok(None);
        };
        let Some(driver) = self.driver_of(&display.id) else {
            return Ok(None);
        };
        if driver.has(&display.id, settings.game_resolution)? {
            return Ok(None);
        }
        let rate = settings.refresh_rate_millihertz;
        Ok(Some(AddedSize {
            vendor: driver.vendor(),
            display_id: display.id.clone(),
            size: settings.game_resolution,
            signal: DisplayMode {
                resolution: settings.output_resolution,
                refresh_rate_millihertz: rate
                    .unwrap_or(display.current_mode.refresh_rate_millihertz),
            },
        }))
    }
}

fn monitors_of(driver: &dyn SizeDriver) -> Vec<String> {
    driver.monitors().unwrap_or_else(|error| {
        tracing::warn!(vendor = ?driver.vendor(), %error, "could not ask the driver about sizes");
        Vec::new()
    })
}

#[async_trait]
impl<B: DisplayBackend> DisplayBackend for SizedBackend<B> {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        self.screen.capabilities().await
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        let mut displays = self.screen.list_displays().await?;
        for driver in &self.drivers {
            let monitors = monitors_of(&**driver);
            for display in &mut displays {
                if monitors.contains(&display.id) {
                    display.size_driver = Some(driver.vendor());
                }
            }
        }
        Ok(displays)
    }

    async fn snapshot(&self, profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        let mut snapshot = self.screen.snapshot(profile).await?;
        match self.size_to_add(profile).await {
            Ok(size) => snapshot.added_sizes.extend(size),
            // What is not written down is not added either.
            Err(error) => tracing::warn!(%error, "could not find out whether to add the size"),
        }
        Ok(snapshot)
    }

    async fn apply(&self, profile: &GameProfile, before: &DisplaySnapshot) -> Result<(), AppError> {
        for added in &before.added_sizes {
            let done = self
                .driver(added.vendor)
                .and_then(|driver| driver.add(&added.display_id, added.size, added.signal));
            match done {
                Ok(()) => tracing::info!(size = ?added.size, "added a size to the driver"),
                Err(error) => tracing::warn!(%error, "could not add a size to the driver"),
            }
        }
        self.screen.apply(profile, before).await
    }

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        // The size is in use until the desktop is back.
        self.screen.restore(snapshot).await?;
        for added in &snapshot.added_sizes {
            let removed = self
                .driver(added.vendor)
                .and_then(|driver| driver.remove(&added.display_id, added.size));
            // A lasting failure would otherwise hold back every game after this one.
            if let Err(error) = removed {
                (self.report)(AppError::backend(
                    NOT_REMOVED,
                    error.to_string(),
                    error.platform_code,
                ));
            }
        }
        Ok(())
    }

    fn launch_options(&self, settings: &DisplaySettings) -> Result<String, AppError> {
        self.screen.launch_options(settings)
    }
}

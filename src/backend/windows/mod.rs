#[cfg(windows)]
use std::sync::Arc;

#[cfg(windows)]
use windows::{
    Win32::{
        Foundation::HMODULE,
        System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::PCWSTR,
};

#[cfg(windows)]
use super::{scaling::ScalingDriver, sizes::SizeDriver, vibrance::VibranceDriver};

pub mod conversion;

pub use conversion::WindowsDisplaySnapshot;

#[cfg(windows)]
mod amd;
#[cfg(windows)]
mod display_config;
#[cfg(windows)]
mod hdr;
#[cfg(windows)]
mod nvidia;

#[cfg(windows)]
pub use display_config::WindowsDisplayBackend;
#[cfg(windows)]
pub use hdr::WindowsHdr;

/// The graphics drivers on this computer, by what can be changed in them.
#[cfg(windows)]
pub struct GraphicsDrivers {
    pub vrr: Option<Arc<dyn super::vrr::VrrControl>>,
    pub scaling: Vec<Box<dyn ScalingDriver>>,
    pub vibrance: Vec<Box<dyn VibranceDriver>>,
    pub sizes: Vec<Box<dyn SizeDriver>>,
}

/// Loads each vendor's graphics driver once, and shares it between everything it is used for.
#[cfg(windows)]
pub fn drivers() -> GraphicsDrivers {
    let nvidia = nvidia::NvidiaDriver::load().map(Arc::new);
    let amd = amd::AmdDriver::load().map(Arc::new);
    let scaling = nvidia
        .clone()
        .map(|driver| Box::new(driver) as Box<dyn ScalingDriver>)
        .into_iter()
        .chain(
            amd.clone()
                .map(|driver| Box::new(driver) as Box<dyn ScalingDriver>),
        )
        .collect();
    let sizes = nvidia
        .clone()
        .map(|driver| Box::new(driver) as Box<dyn SizeDriver>)
        .into_iter()
        .chain(
            amd.clone()
                .map(|driver| Box::new(driver) as Box<dyn SizeDriver>),
        )
        .collect();
    let vrr = amd
        .clone()
        .map(|driver| driver as Arc<dyn super::vrr::VrrControl>);
    let vibrance = nvidia
        .map(|driver| Box::new(driver) as Box<dyn VibranceDriver>)
        .into_iter()
        .chain(amd.map(|driver| Box::new(driver) as Box<dyn VibranceDriver>))
        .collect();
    GraphicsDrivers {
        vrr,
        scaling,
        vibrance,
        sizes,
    }
}

/// The [`crate::domain::Display::id`] of each monitor that shows this part of the desktop, which
/// Windows calls something like `\\.\DISPLAY1`.
#[cfg(windows)]
pub fn displays_showing(
    source_device_name: &str,
) -> Result<std::collections::BTreeSet<String>, crate::error::AppError> {
    let monitors = display_config::connected_monitors()?.into_iter();
    Ok(monitors
        .filter(|monitor| monitor.source_device_name == source_device_name)
        .map(|monitor| monitor.id)
        .collect())
}

/// The graphics drivers on this computer whose scaling can be changed.
#[cfg(windows)]
pub fn scaling_drivers() -> Vec<Box<dyn ScalingDriver>> {
    drivers().scaling
}

/// The graphics drivers on this computer whose color vibrance can be changed.
#[cfg(windows)]
pub fn vibrance_drivers() -> Vec<Box<dyn VibranceDriver>> {
    drivers().vibrance
}

/// The graphics drivers on this computer that sizes can be added to.
#[cfg(windows)]
pub fn size_drivers() -> Vec<Box<dyn SizeDriver>> {
    drivers().sizes
}

/// Loads a driver's library for good. Only Windows' own folder is looked in, so that no file next to
/// the program can pose as a driver.
#[cfg(windows)]
fn load_system_library(name: PCWSTR) -> Option<HMODULE> {
    // SAFETY: the name is a literal that ends with a zero.
    unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()
}

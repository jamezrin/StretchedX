#[cfg(windows)]
use windows::{
    Win32::{
        Foundation::HMODULE,
        System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::PCWSTR,
};

#[cfg(windows)]
use super::scaling::ScalingDriver;

pub mod conversion;

pub use conversion::WindowsDisplaySnapshot;

#[cfg(windows)]
mod amd;
#[cfg(windows)]
mod display_config;
#[cfg(windows)]
mod nvidia;

#[cfg(windows)]
pub use display_config::WindowsDisplayBackend;

/// The graphics drivers on this computer whose scaling can be changed.
#[cfg(windows)]
pub fn scaling_drivers() -> Vec<Box<dyn ScalingDriver>> {
    let nvidia = nvidia::NvidiaDriver::load().map(|driver| Box::new(driver) as Box<_>);
    let amd = amd::AmdDriver::load().map(|driver| Box::new(driver) as Box<_>);
    nvidia.into_iter().chain(amd).collect()
}

/// Loads a driver's library for good. Only Windows' own folder is looked in, so that no file next to
/// the program can pose as a driver.
#[cfg(windows)]
fn load_system_library(name: PCWSTR) -> Option<HMODULE> {
    // SAFETY: the name is a literal that ends with a zero.
    unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()
}

pub mod conversion;

pub use conversion::WindowsDisplaySnapshot;

#[cfg(windows)]
mod display_config;

#[cfg(windows)]
pub use display_config::WindowsDisplayBackend;

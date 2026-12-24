//! What ties the app to the system it runs on: one running copy, starting at sign-in, the tray.

pub mod autostart;
pub mod single_instance;
#[cfg(windows)]
pub mod tray;

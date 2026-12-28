//! What ties the app to the system it runs on: one running copy, starting at sign-in, the tray,
//! what the installer left.

pub mod autostart;
pub mod desktop;
#[cfg(windows)]
pub mod installation;
#[cfg(windows)]
pub mod shortcut;
pub mod single_instance;
#[cfg(windows)]
pub mod tray;

/// The choices for one game in the menu beside the clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayGame {
    pub id: uuid::Uuid,
    pub name: String,
    pub active: String,
    pub others: Vec<String>,
    pub locked: bool,
}

/// Whether someone turned animations off for the whole system.
#[cfg(windows)]
#[must_use]
pub fn reduced_motion() -> bool {
    use windows::{
        Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        },
        core::BOOL,
    };

    let mut animated = BOOL(1);
    // SAFETY: this question writes one BOOL, which outlives the call.
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut animated).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    asked.is_ok() && !animated.as_bool()
}

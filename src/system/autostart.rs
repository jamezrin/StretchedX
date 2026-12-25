//! Starting when someone signs in.

use std::path::Path;

#[cfg(not(windows))]
mod desktop_entry;

#[cfg(not(windows))]
pub use desktop_entry::{repair, set};

#[cfg(windows)]
use crate::error::AppError;

/// Tells a start at sign-in from one by hand, which opens the window.
pub const MINIMIZED: &str = "--minimized";

/// The name the app had here before it moved to GPUI. It must stay, or an update adds a second entry.
#[cfg(windows)]
const NAME: &str = "Stretched X";
#[cfg(windows)]
const BASE: &str = r"Software\Microsoft\Windows\CurrentVersion";
#[cfg(windows)]
const RUN: &str = "Run";
/// Where Task Manager notes which entries someone turned off.
#[cfg(windows)]
const APPROVED: &str = r"Explorer\StartupApproved\Run";

pub fn command_line(program: &Path) -> String {
    format!("\"{}\" {MINIMIZED}", program.display())
}

#[cfg(windows)]
pub fn set(enabled: bool) -> Result<(), AppError> {
    if enabled {
        std::env::current_exe().and_then(|program| turn_on(BASE, &program))
    } else {
        turn_off(BASE)
    }
    .map_err(failed)
}

/// Points the entry at this program again, in case it was moved. An entry that was turned off in
/// Task Manager stays off.
#[cfg(windows)]
pub fn repair() -> Result<(), AppError> {
    std::env::current_exe()
        .and_then(|program| write_entry(BASE, &program))
        .map_err(failed)
}

#[cfg(windows)]
fn failed(error: std::io::Error) -> AppError {
    AppError::backend(
        "autostart_update_failed",
        format!("Windows didn’t let Stretched X change what starts with it: {error}"),
        error.raw_os_error().map(i64::from),
    )
}

#[cfg(windows)]
fn user() -> winreg::RegKey {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
}

#[cfg(windows)]
fn turn_on(base: &str, program: &Path) -> std::io::Result<()> {
    write_entry(base, program)?;
    remove_value(base, APPROVED)
}

#[cfg(windows)]
fn turn_off(base: &str) -> std::io::Result<()> {
    remove_value(base, RUN)
}

#[cfg(windows)]
fn write_entry(base: &str, program: &Path) -> std::io::Result<()> {
    user()
        .create_subkey(format!(r"{base}\{RUN}"))?
        .0
        .set_value(NAME, &command_line(program))
}

#[cfg(windows)]
fn remove_value(base: &str, key: &str) -> std::io::Result<()> {
    let removed = user()
        .open_subkey_with_flags(format!(r"{base}\{key}"), winreg::enums::KEY_SET_VALUE)
        .and_then(|key| key.delete_value(NAME));
    match removed {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_autostart_command_quotes_the_path() {
        assert_eq!(
            command_line(Path::new(r"C:\My Apps\stretchedx.exe")),
            r#""C:\My Apps\stretchedx.exe" --minimized"#
        );
    }

    /// A stand-in for the registry key Windows reads, which is removed again.
    #[cfg(windows)]
    struct Throwaway(String);

    #[cfg(windows)]
    impl Throwaway {
        fn new() -> Self {
            Self(format!(
                r"Software\Stretched X test {}",
                uuid::Uuid::new_v4()
            ))
        }

        fn value(&self, key: &str) -> std::io::Result<winreg::RegValue> {
            user()
                .open_subkey(format!(r"{}\{key}", self.0))?
                .get_raw_value(NAME)
        }

        fn turn_off_in_task_manager(&self) {
            let disabled = winreg::RegValue {
                bytes: vec![3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
                vtype: winreg::enums::REG_BINARY,
            };
            user()
                .create_subkey(format!(r"{}\{APPROVED}", self.0))
                .unwrap()
                .0
                .set_raw_value(NAME, &disabled)
                .unwrap();
        }
    }

    #[cfg(windows)]
    impl Drop for Throwaway {
        fn drop(&mut self) {
            let _ = user().delete_subkey_all(&self.0);
        }
    }

    #[cfg(windows)]
    #[test]
    fn turning_autostart_on_and_off_round_trips() {
        let key = Throwaway::new();
        let program = Path::new(r"C:\My Apps\stretchedx.exe");

        turn_on(&key.0, program).unwrap();
        assert_eq!(
            key.value(RUN).unwrap().to_string(),
            r#""C:\My Apps\stretchedx.exe" --minimized"#
        );

        turn_off(&key.0).unwrap();
        assert!(key.value(RUN).is_err());
        turn_off(&key.0).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn only_turning_it_on_overrules_task_manager() {
        let key = Throwaway::new();
        let program = Path::new(r"C:\stretchedx.exe");
        key.turn_off_in_task_manager();

        write_entry(&key.0, program).unwrap();
        assert!(key.value(APPROVED).is_ok());

        turn_on(&key.0, program).unwrap();
        assert!(key.value(APPROVED).is_err());
    }
}

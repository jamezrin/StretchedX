//! What the installer and a running copy have to know about each other. `scripts/release/installer.iss`
//! has the other half.

use std::{fs, io, path::Path};

use windows::{Win32::System::Threading::CreateMutexW, core::w};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE},
};

/// Where Windows lists the installed copy. The end is Inno Setup's own.
const ENTRY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\com.jamezrin.stretchedx_is1";

/// Lets the installer and the uninstaller see that the app runs, for as long as it does. They ask to
/// quit it first, because its end is what puts the desktop back.
pub fn announce() {
    // SAFETY: the name is a constant. The handle is left open on purpose; Windows closes it when the
    // app ends, however it ends.
    if let Err(error) = unsafe { CreateMutexW(None, false, w!("com.jamezrin.stretchedx.running")) }
    {
        tracing::warn!(%error, "the installer cannot see that the app runs");
    }
}

/// Corrects the version in Windows' list of apps, which only the installer wrote and an update from
/// inside the app made old. A copy that was not installed is not in that list.
pub fn refresh_version(program: &Path) {
    match write_version(ENTRY, program, env!("CARGO_PKG_VERSION")) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            tracing::warn!(%error, "could not correct the version in the list of apps");
        }
        _ => {}
    }
}

fn write_version(entry: &str, program: &Path, version: &str) -> io::Result<()> {
    let entry = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(entry, KEY_QUERY_VALUE | KEY_SET_VALUE)?;
    let installed: String = entry.get_value("InstallLocation")?;
    let folder = program.parent().ok_or(io::ErrorKind::NotFound)?;
    if fs::canonicalize(installed)? != fs::canonicalize(folder)? {
        return Ok(());
    }
    if entry.get_value::<String, _>("DisplayVersion")? == version {
        return Ok(());
    }
    entry.set_value("DisplayVersion", &version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_installed_copy_corrects_its_version() {
        let key = format!(r"Software\Stretched X test {}", uuid::Uuid::new_v4());
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let installed = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let (entry, _) = user.create_subkey(&key).unwrap();
        let location = format!(r"{}\", installed.path().display());
        entry.set_value("InstallLocation", &location).unwrap();
        entry.set_value("DisplayVersion", &"1.0.0").unwrap();
        let version = || entry.get_value::<String, _>("DisplayVersion").unwrap();

        write_version(&key, &elsewhere.path().join("stretchedx.exe"), "2.0.0").unwrap();
        let after_another = version();
        write_version(&key, &installed.path().join("stretchedx.exe"), "2.0.0").unwrap();
        let after_itself = version();
        user.delete_subkey_all(&key).unwrap();

        assert_eq!(after_another, "1.0.0");
        assert_eq!(after_itself, "2.0.0");
    }
}

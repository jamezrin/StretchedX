//! The file that Linux desktops read when someone signs in, as in
//! <https://specifications.freedesktop.org/autostart-spec/latest/>.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use super::MINIMIZED;
use crate::{error::AppError, storage::atomic_write};

const FILE: &str = "com.jamezrin.stretchedx.desktop";
const COMMAND: &str = "Exec=";

pub fn set(enabled: bool) -> Result<(), AppError> {
    folder()
        .and_then(|folder| {
            if enabled {
                turn_on(&folder, &std::env::current_exe()?)
            } else {
                turn_off(&folder)
            }
        })
        .map_err(failed)
}

/// Points the file at this program again, in case it was moved. One that is gone was removed by
/// someone, and what else is in it may turn it off, so both stay that way.
pub fn repair() -> Result<(), AppError> {
    folder()
        .and_then(|folder| point_at(&folder, &std::env::current_exe()?))
        .map_err(failed)
}

fn folder() -> io::Result<PathBuf> {
    let settings = dirs::config_dir().ok_or(io::ErrorKind::NotFound)?;
    Ok(settings.join("autostart"))
}

fn failed(error: io::Error) -> AppError {
    AppError::backend(
        "autostart_update_failed",
        format!("Stretched X couldn’t change what starts when you sign in: {error}"),
        error.raw_os_error().map(i64::from),
    )
}

fn command(program: &Path) -> io::Result<String> {
    // GNOME looks for the program before it turns `%%` back into `%`, so it would never start.
    let program = program
        .to_str()
        .filter(|program| !program.contains(['\n', '\r', '%']))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "the name of its folder has characters that do not work there",
            )
        })?;
    let mut quoted = String::new();
    for character in program.chars() {
        match character {
            // Escaped once for the command and once more for the file.
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str(r"\\");
                quoted.push(character);
            }
            _ => quoted.push(character),
        }
    }
    Ok(format!("{COMMAND}\"{quoted}\" {MINIMIZED}"))
}

fn turn_on(folder: &Path, program: &Path) -> io::Result<()> {
    let command = command(program)?;
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Stretched X\nComment=Watches for your games\n{command}\nTerminal=false\n"
    );
    atomic_write(&folder.join(FILE), entry.as_bytes())
}

fn turn_off(folder: &Path) -> io::Result<()> {
    match fs::remove_file(folder.join(FILE)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn point_at(folder: &Path, program: &Path) -> io::Result<()> {
    let path = folder.join(FILE);
    let entry = match fs::read_to_string(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entry => entry?,
    };
    let command = command(program)?;
    let mut lines: Vec<&str> = entry.lines().collect();
    let Some(old) = lines.iter_mut().find(|line| line.starts_with(COMMAND)) else {
        return Ok(());
    };
    if *old == command {
        return Ok(());
    }
    *old = &command;
    atomic_write(&path, (lines.join("\n") + "\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(folder: &Path) -> String {
        fs::read_to_string(folder.join(FILE)).unwrap()
    }

    #[test]
    fn turning_it_on_and_off_leaves_nothing_behind() {
        let temp = tempfile::tempdir().unwrap();
        // Nobody may have started anything at sign-in before.
        let folder = temp.path().join("autostart");

        turn_on(&folder, Path::new("/opt/My Apps/stretchedx")).unwrap();
        assert!(entry(&folder).starts_with("[Desktop Entry]\nType=Application\n"));
        assert!(entry(&folder).contains("\nExec=\"/opt/My Apps/stretchedx\" --minimized\n"));

        turn_off(&folder).unwrap();
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        turn_off(&folder).unwrap();
    }

    #[test]
    fn odd_characters_in_the_path_are_not_taken_for_commands() {
        let command = command(Path::new(r#"/a b/$HOME/`id`/"q"/c\d"#)).unwrap();
        assert_eq!(
            command,
            r#"Exec="/a b/\\$HOME/\\`id\\`/\\"q\\"/c\\\\d" --minimized"#
        );
        for refused in ["/a\nExec=b", "/100%/stretchedx"] {
            assert!(super::command(Path::new(refused)).is_err());
        }
    }

    #[test]
    fn a_moved_program_is_found_again_without_overruling_anyone() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path();
        point_at(folder, Path::new("/new/stretchedx")).unwrap();
        assert_eq!(fs::read_dir(folder).unwrap().count(), 0);

        turn_on(folder, Path::new("/old/stretchedx")).unwrap();
        let turned_off = entry(folder) + "X-GNOME-Autostart-enabled=false\n";
        fs::write(folder.join(FILE), &turned_off).unwrap();
        point_at(folder, Path::new("/new/stretchedx")).unwrap();

        assert_eq!(entry(folder), turned_off.replace("/old/", "/new/"));
    }
}

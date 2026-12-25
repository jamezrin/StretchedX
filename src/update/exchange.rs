//! Putting the new program in the place of the running one.
//!
//! All the files are in the program's own folder, so that each step is a single rename.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

/// Tells the new program that the old one is still ending.
pub const UPDATED: &str = "--updated";

/// What is still being downloaded.
pub(super) fn partial(program: &Path) -> PathBuf {
    beside(program, "part")
}

/// The new program, complete and checked.
pub(super) fn ready(program: &Path) -> PathBuf {
    beside(program, "new")
}

/// The program before it, which Windows does not let go of while it runs.
fn old(program: &Path) -> PathBuf {
    beside(program, "old")
}

fn beside(program: &Path, ending: &str) -> PathBuf {
    let mut name = program.file_name().unwrap_or_default().to_owned();
    name.push(".");
    name.push(ending);
    program.with_file_name(name)
}

/// Deletes what an update left behind. A new program that was not used yet goes too, because by now
/// there may be a newer one.
pub fn clean_up(program: &Path) {
    for file in [partial(program), ready(program), old(program)] {
        match fs::remove_file(&file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                tracing::warn!(file = %file.display(), %error, "could not delete what an update left");
            }
            _ => {}
        }
    }
}

/// Puts a downloaded program in place, if there is one, and returns whether it did. When that fails
/// the old program is still there.
pub fn finish(program: &Path) -> io::Result<bool> {
    let ready = ready(program);
    if !ready.try_exists()? {
        return Ok(false);
    }
    if cfg!(windows) {
        // A running program can be renamed there, but not replaced.
        let old = old(program);
        let _ = fs::remove_file(&old);
        fs::rename(program, &old)?;
        if let Err(error) = fs::rename(&ready, program) {
            fs::rename(&old, program)?;
            return Err(error);
        }
    } else {
        fs::rename(&ready, program)?;
    }
    Ok(true)
}

/// Starts the program that is in place now. It waits until this one has ended.
pub fn start_again(program: &Path) -> io::Result<()> {
    Command::new(program)
        .arg(UPDATED)
        // It was for the window of this copy.
        .env_remove("XDG_ACTIVATION_TOKEN")
        .spawn()
        .map(drop)
}

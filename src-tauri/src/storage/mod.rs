mod profile_store;
mod recovery;

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub use profile_store::{AppConfigV1, ProfileStore};
pub use recovery::RecoveryJournal;

pub(crate) fn atomic_write(path: &Path, contents: &[u8]) -> io::Result<()> {
    let parent = parent_directory(path);
    fs::create_dir_all(parent)?;

    let temporary_path = sibling_path(path, "tmp");
    let mut temporary_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary_path)?;

    let result = (|| {
        temporary_file.write_all(contents)?;
        temporary_file.sync_all()?;
        drop(temporary_file);
        replace_file(&temporary_path, path)?;
        sync_parent_directory(parent)?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary_path);
    }

    result
}

#[cfg(not(windows))]
fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(source, destination)
}

#[cfg(windows)]
fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        Win32::Storage::FileSystem::{
            MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
        },
        core::PCWSTR,
    };

    let source = source
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let destination = destination
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();

    // SAFETY: both pointers reference NUL-terminated UTF-16 buffers that remain alive for the
    // duration of the call. The paths are siblings, so replacement cannot cross volumes.
    unsafe {
        MoveFileExW(
            PCWSTR(source.as_ptr()),
            PCWSTR(destination.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(io::Error::other)
}

pub(crate) fn preserve_invalid(path: &Path, contents: &[u8]) -> io::Result<PathBuf> {
    let copy_path = sibling_path(path, "invalid");
    atomic_write(&copy_path, contents)?;
    Ok(copy_path)
}

fn sibling_path(path: &Path, suffix: &str) -> PathBuf {
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();

    path.with_file_name(format!(
        "{file_name}.{timestamp}.{}.{}",
        std::process::id(),
        suffix
    ))
}

fn parent_directory(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

#[cfg(unix)]
pub(crate) fn sync_parent_directory(parent: &Path) -> io::Result<()> {
    fs::File::open(parent)?.sync_all()
}

#[cfg(not(unix))]
pub(crate) fn sync_parent_directory(_parent: &Path) -> io::Result<()> {
    // std does not offer portable directory handles on non-Unix targets, so directory-entry
    // durability is unavailable here. The flushed file and same-directory replacement remain
    // atomic; Windows additionally requests write-through from MoveFileExW.
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::sync_parent_directory;

    #[test]
    fn directory_sync_propagates_a_supported_platform_open_failure() {
        let missing_directory = tempfile::tempdir()
            .unwrap()
            .path()
            .join("directory-that-does-not-exist");

        assert!(sync_parent_directory(&missing_directory).is_err());
    }
}

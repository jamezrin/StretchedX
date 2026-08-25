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

fn atomic_write(path: &Path, contents: &[u8]) -> io::Result<()> {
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
        fs::rename(&temporary_path, path)?;
        sync_parent_directory(parent)?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary_path);
    }

    result
}

fn preserve_invalid(path: &Path, contents: &[u8]) -> io::Result<PathBuf> {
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
    // durability is unavailable here. The flushed file and same-directory rename remain atomic.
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

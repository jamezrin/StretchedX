mod pictures;
mod profile_store;
mod recovery;

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::error::AppError;

pub use pictures::PictureStore;
pub use profile_store::{AppConfigV1, ProfileStore};
pub use recovery::RecoveryJournal;

/// Loads a file, or says why not and what to use in its place. Only a damaged file is replaced, of
/// which the store keeps a copy. One that cannot be opened may be fine: another program, such as a
/// virus scanner, can hold it for a moment.
pub(crate) async fn load_or_reset<T: Default>(
    load: impl Fn() -> Result<T, AppError>,
    save: impl Fn(&T) -> Result<(), AppError>,
) -> (T, Vec<AppError>) {
    let busy = |error: &AppError| error.code().starts_with("read_");
    let mut loaded = load();
    for _ in 0..5 {
        if !loaded.as_ref().is_err_and(busy) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        loaded = load();
    }
    let error = match loaded {
        Ok(loaded) => return (loaded, Vec::new()),
        Err(error) => error,
    };
    let standard = T::default();
    let copied = !busy(&error) && !error.code().ends_with("_preservation_failed");
    let reset = if copied { save(&standard) } else { Ok(()) };
    let errors = std::iter::once(error).chain(reset.err()).collect();
    (standard, errors)
}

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

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::load_or_reset;
    use crate::error::AppError;

    /// Without a copy, writing an empty list would destroy what is left of the old one.
    #[tokio::test(start_paused = true)]
    async fn a_damaged_file_is_only_replaced_when_there_is_a_copy() {
        for (code, replaced) in [
            ("invalid_profile_document", true),
            ("invalid_profile_document_preservation_failed", false),
            ("read_profile_document_failed", false),
        ] {
            let saved = Cell::new(false);
            let load = || Err::<Vec<u8>, _>(AppError::storage(code, "damaged"));
            let save = |_: &Vec<u8>| {
                saved.set(true);
                Ok(())
            };

            let (list, errors) = load_or_reset(load, save).await;

            assert!(list.is_empty());
            assert_eq!(errors.len(), 1);
            assert_eq!(saved.get(), replaced, "{code}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn directory_sync_propagates_a_supported_platform_open_failure() {
        let missing_directory = tempfile::tempdir()
            .unwrap()
            .path()
            .join("directory-that-does-not-exist");

        assert!(super::sync_parent_directory(&missing_directory).is_err());
    }
}

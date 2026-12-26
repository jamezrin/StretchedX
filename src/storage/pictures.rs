use std::{
    collections::BTreeSet,
    fs,
    io::{self, ErrorKind},
    path::PathBuf,
};

use crate::storage::atomic_write;

/// The icons of the programs that people's games run as.
///
/// They are kept, because a program that is not in a Steam game's folder can only be found while it
/// runs, and because a game should look the same while its drive is away. Like everything about a
/// program they go by its file name. Losing them does no harm: they are found again.
#[derive(Clone, Debug)]
pub struct PictureStore {
    folder: PathBuf,
}

impl PictureStore {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    /// The PNG file kept for this program.
    pub fn load(&self, program: &str) -> Option<Vec<u8>> {
        let path = self.folder.join(file_name(program)?);
        match fs::read(&path) {
            Ok(picture) => Some(picture),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "could not read a picture");
                None
            }
        }
    }

    pub fn save(&self, program: &str, picture: &[u8]) {
        let Some(name) = file_name(program) else {
            return;
        };
        if let Err(error) = atomic_write(&self.folder.join(name), picture) {
            tracing::warn!(%error, "could not keep a picture");
        }
    }

    /// Deletes the pictures of all other programs.
    pub fn keep_only<'a>(&self, programs: impl IntoIterator<Item = &'a str>) {
        let kept: BTreeSet<String> = programs.into_iter().filter_map(file_name).collect();
        if let Err(error) = self.delete_except(&kept) {
            tracing::warn!(%error, "could not delete pictures that nobody needs");
        }
    }

    fn delete_except(&self, kept: &BTreeSet<String>) -> io::Result<()> {
        let files = match fs::read_dir(&self.folder) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            files => files?,
        };
        for file in files {
            let file = file?;
            let name = file.file_name().to_string_lossy().into_owned();
            if name.ends_with(ENDING) && !kept.contains(&name) {
                fs::remove_file(file.path())?;
            }
        }
        Ok(())
    }
}

const ENDING: &str = ".png";

/// Windows ignores case in file names. What is no file name was typed by someone, and then there is
/// no such program either.
fn file_name(program: &str) -> Option<String> {
    let usable = !program.is_empty() && !program.contains(['/', '\\', ':']);
    usable.then(|| format!("{}{ENDING}", program.to_lowercase()))
}

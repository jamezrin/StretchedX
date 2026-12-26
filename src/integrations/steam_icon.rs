//! The small picture that Steam shows for a game in its own list.
//!
//! Valve does not document where Steam keeps these and has moved them before, so callers must do
//! without one.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// The bytes of a JPEG file, 32 pixels wide.
pub fn find_icon(steam_roots: &[PathBuf], app_id: u32) -> Option<Vec<u8>> {
    steam_roots.iter().find_map(|root| {
        let cache = root.join("appcache").join("librarycache");
        // An older Steam may have left its file behind, so the newer place comes first.
        in_own_folder(&cache.join(app_id.to_string()))
            .and_then(|path| fs::read(path).ok())
            .or_else(|| fs::read(cache.join(format!("{app_id}_icon.jpg"))).ok())
    })
}

/// In a game's own folder the icon is the one picture that is named after its SHA-1. The others say
/// what they are, such as `header.jpg`.
fn in_own_folder(folder: &Path) -> Option<PathBuf> {
    let files = fs::read_dir(folder).ok()?;
    files.flatten().map(|file| file.path()).find(|path| {
        let name = path.file_stem().and_then(|name| name.to_str());
        path.extension().is_some_and(|ending| ending == "jpg")
            && name.is_some_and(|name| {
                name.len() == 40 && name.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
    })
}

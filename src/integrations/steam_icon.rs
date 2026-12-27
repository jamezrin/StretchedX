//! The pictures that Steam has of a game: the small one in its own list, and the cover.
//!
//! Valve does not document where Steam keeps these and has moved them before, so callers must do
//! without one.

use std::{
    fs,
    path::{Path, PathBuf},
};

use super::{steam_program::app_info, vdf::VdfValue};

/// Where Steam's own programs load the pictures of games from.
const PICTURES: &str = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps";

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

/// Where on the internet the cover of a game is, or else the picture at the top of its shop page.
/// Nothing is loaded. The address of a newer game has a part that only Steam knows, so it cannot be
/// made from the number alone.
pub fn cover_address(steam_roots: &[PathBuf], app_id: u32) -> Option<String> {
    steam_roots.iter().find_map(|root| {
        let app = app_info(root, app_id)?;
        let common = app.get("common")?;
        let cover = || {
            let covers = common.get("library_assets_full")?.get("library_capsule")?;
            in_some_language(covers.get("image")?)
        };
        let file = cover().or_else(|| in_some_language(common.get("header_image")?))?;
        Some(format!("{PICTURES}/{app_id}/{file}"))
    })
}

/// The English file, because others see it, or else the first.
fn in_some_language(files: &VdfValue) -> Option<&str> {
    let first = || files.entries()?.first().map(|(_, file)| file);
    let file = files.get("english").or_else(first)?.as_str()?;
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte);
    (!file.is_empty() && file.bytes().all(is_plain)).then_some(file)
}

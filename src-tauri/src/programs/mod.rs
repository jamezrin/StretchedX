//! Finding the program a game runs as, whichever launcher it came from.

#[cfg(windows)]
mod win32;

use std::collections::BTreeSet;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

#[cfg(windows)]
pub use win32::{choose, running};

#[cfg(not(windows))]
use crate::error::AppError;
use crate::integrations::steam::SteamGame;

/// Other platforms only support launch options, which do not need a program.
#[cfg(not(windows))]
pub fn running(_steam_games: &[SteamGame]) -> Result<Vec<Program>, AppError> {
    Ok(Vec::new())
}

/// A program a profile can watch for.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    pub name: String,
    pub executable_name: String,
    /// A PNG data URI.
    pub icon: Option<String>,
    pub steam_app_id: Option<u32>,
}

impl Program {
    pub fn at(
        path: &str,
        description: Option<&str>,
        product: Option<&str>,
        steam_games: &[SteamGame],
    ) -> Self {
        let steam_game = installed_steam_game(path, steam_games);
        Self {
            name: steam_game.map_or_else(
                || program_name(path, description, product),
                |game| game.name.clone(),
            ),
            executable_name: file_name(path).to_owned(),
            icon: None,
            steam_app_id: steam_game.map(|game| game.app_id),
        }
    }
}

/// Narrows the programs that own a window to those a player could mean, keeping their order.
///
/// Paths are Windows paths and are compared as text, so this works the same on every platform.
pub fn listable_programs(
    paths: impl IntoIterator<Item = String>,
    windows_directory: &str,
    own_executable: &str,
) -> Vec<String> {
    let own_executable = comparable(own_executable);
    let mut seen = BTreeSet::new();
    paths
        .into_iter()
        .filter(|path| !is_inside(path, windows_directory))
        .filter(|path| comparable(path) != own_executable)
        .filter(|path| seen.insert(comparable(path)))
        .collect()
}

/// The Steam game whose folder a program is in.
pub fn installed_steam_game<'a>(path: &str, games: &'a [SteamGame]) -> Option<&'a SteamGame> {
    games
        .iter()
        .find(|game| is_inside(path, &game.install_dir.to_string_lossy()))
}

pub fn program_name(path: &str, description: Option<&str>, product: Option<&str>) -> String {
    [description, product]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|name| !name.is_empty())
        .unwrap_or_else(|| file_title(path))
        .to_owned()
}

/// Windows ignores case in file names, and two games never differ only by it.
pub fn same_program(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

/// Turns what a user typed or pasted into the file name Stretched X watches for.
pub fn typed_program_name(typed: &str, windows: bool) -> Option<String> {
    let typed = typed.replace('"', "");
    let name = file_name(&typed).trim();
    if name.is_empty() {
        None
    } else if windows && !name.to_lowercase().ends_with(".exe") {
        Some(format!("{name}.exe"))
    } else {
        Some(name.to_owned())
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn file_title(path: &str) -> &str {
    let name = file_name(path);
    let title = name.rsplit_once('.').map_or(name, |(title, _)| title);
    // Unreal Engine names a game's real program after its build.
    title
        .strip_suffix("-Win64-Shipping")
        .or_else(|| title.strip_suffix("-WinGDK-Shipping"))
        .unwrap_or(title)
}

fn comparable(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

fn is_inside(path: &str, folder: &str) -> bool {
    let folder = comparable(folder);
    let folder = folder.trim_end_matches('\\');
    !folder.is_empty()
        && comparable(path)
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// Encodes an icon's BGRA pixels, or returns `None` when they do not describe a picture.
///
/// Icons from before Windows XP have no transparency of their own: every alpha byte is zero, and a
/// separate mask is white where the icon is see-through.
pub fn icon_data_uri(width: u32, height: u32, bgra: &[u8], mask: &[u8]) -> Option<String> {
    let length = usize::try_from(width).ok()? * usize::try_from(height).ok()? * 4;
    if length == 0 || bgra.len() != length || mask.len() != length {
        return None;
    }
    let (pixels, _) = bgra.as_chunks::<4>();
    let (mask, _) = mask.as_chunks::<4>();
    let has_alpha = pixels.iter().any(|[.., alpha]| *alpha != 0);
    let rgba: Vec<u8> = pixels
        .iter()
        .zip(mask)
        .flat_map(|([blue, green, red, alpha], [masked, ..])| {
            let alpha = if has_alpha { *alpha } else { 255 - *masked };
            [*red, *green, *blue, alpha]
        })
        .collect();

    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&rgba))
        .ok()?;
    Some(format!("data:image/png;base64,{}", STANDARD.encode(file)))
}

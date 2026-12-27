//! Finding the program a game runs as, whichever launcher it came from.

mod picture;
#[cfg(windows)]
mod win32;

use std::{collections::BTreeSet, sync::Arc};

#[cfg(windows)]
pub use win32::{choose, find_picture, running};

pub use picture::{Picture, find_picture_in};

use crate::integrations::steam::SteamGame;
#[cfg(not(windows))]
use crate::{domain::Game, error::AppError, integrations::steam::SteamDiscovery};

#[cfg(not(windows))]
pub fn running(steam_games: &[SteamGame]) -> Result<Vec<Program>, AppError> {
    let running = crate::process::running_programs()?.processes;
    let paths = running.into_iter().map(|process| process.executable);
    Ok(linux_games(paths, steam_games))
}

/// Looks for a picture of the game. Programs for Linux carry no icon, and nothing here reads those
/// of Windows programs, so it is Steam's.
#[cfg(not(windows))]
pub fn find_picture(game: &Game, _running: &BTreeSet<u32>) -> Option<Picture> {
    picture::steam_picture(game, &SteamDiscovery::standard_roots())
}

/// Narrows running programs to likely games. Wayland does not tell which programs have a window, so
/// these are the ones in a Steam game's folder and those that Wine or Proton runs.
pub fn linux_games(
    paths: impl IntoIterator<Item = String>,
    steam_games: &[SteamGame],
) -> Vec<Program> {
    const HELPERS: [&str; 5] = [
        "crashhandler",
        "crashreport",
        "crashpad",
        "crashsender",
        "launcherhelper",
    ];
    let mut seen = BTreeSet::new();
    paths
        .into_iter()
        .filter(|path| seen.insert(path.clone()))
        .filter(|path| {
            let name = file_name(path).to_lowercase();
            !HELPERS.iter().any(|helper| name.contains(helper))
        })
        .filter_map(|path| {
            let on_linux = unix_path(&path, steam_games);
            let in_wine = path.contains('\\');
            let of_wine = is_inside(&path, r"C:\windows")
                || is_inside(&path, r"C:\Program Files (x86)\Steam");
            let program = Program::at(&on_linux, None, None, steam_games);
            (program.steam_app_id.is_some() || in_wine && !of_wine).then_some(program)
        })
        .collect()
}

/// Where a program that Wine runs really is. Wine shows the whole disk as `Z:`, and Proton the
/// folder of a Steam library as `S:`.
fn unix_path(path: &str, steam_games: &[SteamGame]) -> String {
    let forward = path.replace('\\', "/");
    if let Some(rest) = forward.strip_prefix("Z:") {
        return rest.to_owned();
    }
    let in_library = forward
        .strip_prefix("S:/common/")
        .and_then(|rest| rest.split_once('/'));
    let found = in_library.and_then(|(folder, rest)| {
        let mut games = steam_games.iter();
        let game = games.find(|game| {
            game.install_dir
                .file_name()
                .is_some_and(|name| name == folder)
        })?;
        Some(format!("{}/{rest}", game.install_dir.display()))
    });
    found.unwrap_or_else(|| path.to_owned())
}

/// A program a profile can watch for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub picked_path: Option<std::path::PathBuf>,
    pub name: String,
    pub executable_name: String,
    /// A PNG file's bytes.
    pub icon: Option<Arc<Vec<u8>>>,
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
            picked_path: None,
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

/// Encodes an icon's BGRA pixels as a PNG file, or returns `None` when they do not describe a picture.
///
/// Icons from before Windows XP have no transparency of their own: every alpha byte is zero, and a
/// separate mask is white where the icon is see-through.
pub fn icon_png(width: u32, height: u32, bgra: &[u8], mask: &[u8]) -> Option<Vec<u8>> {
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
    Some(file)
}

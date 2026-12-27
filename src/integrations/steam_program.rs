//! Finding the program an installed Steam game runs as, without starting it.

use std::{
    collections::VecDeque,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use super::{appinfo, steam::SteamGame, vdf::VdfValue};
use crate::programs::same_program;

/// How many folders below the game's own a program is looked for. Unreal Engine games keep theirs
/// three folders down.
const MAX_DEPTH: usize = 4;

/// The file name of the Windows program the game runs as: the one Steam starts, or else the only
/// one in its folder. `None` when that leaves any doubt, because watching the wrong program is
/// worse than asking for the right one.
pub fn find_program(steam_roots: &[PathBuf], game: &SteamGame) -> Option<String> {
    steam_roots
        .iter()
        .filter_map(|root| app_info(root, game.app_id))
        .find_map(|app| launched_program(&app, &game.install_dir))
        .or_else(|| only_program(&game.install_dir))
}

/// Where the program with this name is in a game's folder. If there are several, it is one of those
/// closest to the top.
pub fn find_file(install_dir: &Path, program: &str) -> Option<PathBuf> {
    let mut folders = VecDeque::from([(install_dir.to_owned(), 0)]);
    while let Some((folder, depth)) = folders.pop_front() {
        // A folder that cannot be read does not hide the program in another one.
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            // Links are neither, so this never leaves the game's folder.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_file() && same_program(&name, program) {
                return Some(entry.path());
            }
            if kind.is_dir() && depth < MAX_DEPTH && !holds_installers(&name) {
                folders.push_back((entry.path(), depth + 1));
            }
        }
    }
    None
}

/// What Steam knows about an app.
pub(super) fn app_info(steam_root: &Path, app_id: u32) -> Option<VdfValue> {
    let path = steam_root.join("appcache").join("appinfo.vdf");
    match appinfo::read(&path, app_id) {
        Ok(app) => app,
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "could not read what Steam knows about a game");
            None
        }
    }
}

/// The program Steam starts for people who have nothing but the game itself.
fn launched_program(app: &VdfValue, install_dir: &Path) -> Option<String> {
    let options = app.get("config")?.get("launch")?.entries()?;
    options
        .iter()
        .map(|(_, option)| option)
        .filter(|option| is_for_playing(option))
        .filter_map(|option| {
            let path = option.get("executable")?.as_str()?;
            let name = installed_file(install_dir, path)?;
            is_game_program(name).then_some((option, name))
        })
        // The first of the best.
        .min_by_key(|(option, _)| {
            let is_default = text(option, "type").eq_ignore_ascii_case("default");
            (setting(option, "osarch") == "32", !is_default)
        })
        .map(|(_, name)| name.to_owned())
}

/// Leaves out other systems, betas, extras such as artbooks, and tools such as editors.
fn is_for_playing(option: &VdfValue) -> bool {
    let systems = setting(option, "oslist");
    let kind = text(option, "type").to_ascii_lowercase();
    (systems.is_empty() || systems.contains("windows"))
        && setting(option, "betakey").is_empty()
        && setting(option, "ownsdlc").is_empty()
        && matches!(kind.as_str(), "" | "none" | "default")
}

fn setting<'a>(option: &'a VdfValue, key: &str) -> &'a str {
    option.get("config").map_or("", |config| text(config, key))
}

fn text<'a>(object: &'a VdfValue, key: &str) -> &'a str {
    object.get(key).and_then(VdfValue::as_str).unwrap_or("")
}

/// The name of the file at a path Steam gives, if it is there. Steam uses both kinds of slashes.
fn installed_file<'a>(install_dir: &Path, path: &'a str) -> Option<&'a str> {
    let parts: Vec<&str> = path
        .trim()
        .split(['/', '\\'])
        .filter(|part| !matches!(*part, "" | "."))
        .collect();
    let stays_inside = parts
        .iter()
        .all(|part| *part != ".." && !part.contains(':'));
    let file = install_dir.join(parts.iter().collect::<PathBuf>());
    (stays_inside && file.is_file()).then(|| parts.last().copied())?
}

/// The only program in the folder that could be the game.
fn only_program(install_dir: &Path) -> Option<String> {
    let mut only: Option<String> = None;
    let mut folders = vec![(install_dir.to_owned(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        // A folder that cannot be read could hold another one.
        for entry in fs::read_dir(folder).ok()? {
            let entry = entry.ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            // Links are neither, so this never leaves the game's folder.
            let kind = entry.file_type().ok()?;
            if kind.is_dir() && depth < MAX_DEPTH && !holds_installers(&name) {
                folders.push((entry.path(), depth + 1));
            } else if kind.is_file() && is_game_program(&name) {
                match &only {
                    Some(known) if !same_program(known, &name) => return None,
                    _ => only = Some(name),
                }
            }
        }
    }
    only
}

fn holds_installers(folder: &str) -> bool {
    let folder = folder.to_lowercase();
    folder.contains("redist") || folder == "directx"
}

/// Whether a file is a program, and not one that games commonly bring along.
pub(super) fn is_game_program(file: &str) -> bool {
    /// A launcher may close when the game starts, or stay when it ends, so it says little about
    /// when someone is playing.
    const COMPANIONS: [&str; 14] = [
        "anticheat",
        "battleye",
        "beservice",
        "cefprocess",
        "crash",
        "dedicatedserver",
        "install",
        "launcher",
        "redist",
        "setup",
        "start_protected_game",
        "subprocess",
        "touchup",
        "unins0",
    ];
    let file = file.to_lowercase();
    file.strip_suffix(".exe")
        .is_some_and(|name| !COMPANIONS.iter().any(|part| name.contains(part)))
}

//! What a game looks like: the icon of its program, or else the one Steam shows for it.

use std::{
    cell::LazyCell,
    path::{Path, PathBuf},
};

use super::{file_name, same_program};
use crate::{
    domain::Game,
    integrations::{
        steam::{SteamDiscovery, SteamGame},
        steam_icon::find_icon,
        steam_program::find_file,
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// The program that this is the icon of. `None` for Steam's own, which Steam keeps itself.
    pub program: Option<String>,
    /// The bytes of a PNG or a JPEG file.
    pub file: Vec<u8>,
}

/// Takes the first of the game's programs that has an icon. A program is only known by its name, so
/// it is looked for among the `running` ones and in the folder of the Steam game. `icon` reads the
/// one of a file.
pub fn find_picture_in(
    game: &Game,
    running: &[String],
    steam_roots: &[PathBuf],
    icon: impl Fn(&Path) -> Option<Vec<u8>>,
) -> Option<Picture> {
    let steam_game = LazyCell::new(|| installed(steam_roots, game.steam_app_id?));
    let of_a_program = game.executable_matchers.iter().find_map(|matcher| {
        let program = &matcher.executable_name;
        let mut running = running.iter();
        let path = running
            .find(|path| same_program(file_name(path), program))
            .map(PathBuf::from)
            .or_else(|| find_file(&steam_game.as_ref()?.install_dir, program))?;
        Some(Picture {
            program: Some(program.clone()),
            file: icon(&path)?,
        })
    });
    of_a_program.or_else(|| steam_picture(game, steam_roots))
}

pub fn steam_picture(game: &Game, steam_roots: &[PathBuf]) -> Option<Picture> {
    Some(Picture {
        program: None,
        file: find_icon(steam_roots, game.steam_app_id?)?,
    })
}

fn installed(steam_roots: &[PathBuf], app_id: u32) -> Option<SteamGame> {
    let games = SteamDiscovery::scan(steam_roots).ok()?;
    games.into_iter().find(|game| game.app_id == app_id)
}

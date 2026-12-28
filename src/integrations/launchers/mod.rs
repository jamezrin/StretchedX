//! Installed games are hints for the confirmation form. Only the launcher's identity
//! and game key survive it. No launch command is read from a library.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum Launcher {
    Epic,
    Gog,
    BattleNet,
    HeroicEpic,
    HeroicGog,
    Lutris,
    HeroicEpicFlatpak,
    HeroicGogFlatpak,
    LutrisFlatpak,
}

use Launcher::*;

impl Launcher {
    pub fn label(self) -> &'static str {
        match self {
            Epic => "Epic Games",
            Gog => "GOG Galaxy",
            BattleNet => "Battle.net",
            HeroicEpic => "Heroic · Epic",
            HeroicGog => "Heroic · GOG",
            Lutris => "Lutris",
            HeroicEpicFlatpak => "Heroic · Epic (Flatpak)",
            HeroicGogFlatpak => "Heroic · GOG (Flatpak)",
            LutrisFlatpak => "Lutris (Flatpak)",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(try_from = "SavedTarget")]
pub struct Target {
    provider: Launcher,
    id: String,
}

#[derive(Deserialize)]
struct SavedTarget {
    provider: Launcher,
    id: String,
}
impl TryFrom<SavedTarget> for Target {
    type Error = &'static str;
    fn try_from(raw: SavedTarget) -> Result<Self, Self::Error> {
        Self::new(raw.provider, &raw.id).ok_or("Unknown launcher game")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Dispatch {
    Uri(String),
    Command(&'static str, Vec<String>),
}

impl Target {
    pub fn provider(&self) -> Launcher {
        self.provider
    }
    pub fn new(provider: Launcher, id: &str) -> Option<Self> {
        let part = |s: &str| {
            s.len() <= 128
                && s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
        };
        let valid = match provider {
            Epic => id.split(':').count() == 3 && id.split(':').all(part),
            HeroicEpic | HeroicEpicFlatpak => part(id),
            BattleNet => BATTLE.iter().any(|(_, key, _)| *key == id),
            _ => id
                .parse::<i64>()
                .is_ok_and(|n| n > 0 && n.to_string() == id),
        };
        valid.then(|| Self {
            provider,
            id: id.into(),
        })
    }

    pub fn dispatch(&self, gog_dir: Option<&str>) -> Option<Dispatch> {
        use Dispatch::*;
        let id = &self.id;
        let (program, package, url) = match self.provider {
            Epic => {
                return Some(Uri(format!(
                    "com.epicgames.launcher://apps/{}?action=launch&silent=true",
                    id.replace(':', "%3A")
                )));
            }
            Gog => {
                return Some(Command(
                    "GalaxyClient.exe",
                    vec![
                        "/launchViaAutostart".into(),
                        format!("/gameId={id}"),
                        "/command=runGame".into(),
                        format!("/path={}", gog_dir?),
                    ],
                ));
            }
            BattleNet => {
                return Some(Command(
                    "Battle.net.exe",
                    vec![format!("--exec=launch {id}")],
                ));
            }
            Lutris | LutrisFlatpak => (
                "lutris",
                "net.lutris.Lutris",
                format!("lutris:rungameid/{id}"),
            ),
            HeroicEpic | HeroicEpicFlatpak => (
                "heroic",
                "com.heroicgameslauncher.hgl",
                format!("heroic://launch/legendary/{id}"),
            ),
            HeroicGog | HeroicGogFlatpak => (
                "heroic",
                "com.heroicgameslauncher.hgl",
                format!("heroic://launch/gog/{id}"),
            ),
        };
        Some(
            if matches!(
                self.provider,
                LutrisFlatpak | HeroicEpicFlatpak | HeroicGogFlatpak
            ) {
                Command("flatpak", vec!["run".into(), package.into(), url])
            } else {
                Command(program, vec![url])
            },
        )
    }
}

// Product codes and launch IDs from Steam ROM Manager's battle-net.parser.ts.
const BATTLE: &[(&str, &str, &str)] = &[
    ("auks", "AUKS", "Call of Duty"),
    ("odin", "ODIN", "Call of Duty: Modern Warfare"),
    ("viper", "VIPR", "Call of Duty: Black Ops 4"),
    ("zeus", "ZEUS", "Call of Duty: Black Ops Cold War"),
    ("fore", "FORE", "Call of Duty: Vanguard"),
    (
        "lazr",
        "LAZR",
        "Call of Duty: Modern Warfare 2 Campaign Remastered",
    ),
    ("anbs", "ANBS", "Diablo Immortal"),
    ("wlby", "WLBY", "Crash Bandicoot 4"),
    ("rtro", "RTRO", "Blizzard Arcade Collection"),
    ("d3", "D3", "Diablo III"),
    ("pro", "Pro", "Overwatch 2"),
    ("fenris", "Fen", "Diablo IV"),
    ("hsb", "WTCG", "Hearthstone"),
    ("s2", "S2", "StarCraft II"),
    ("s1", "S1", "StarCraft Remastered"),
    ("hero", "Hero", "Heroes of the Storm"),
    ("wow", "WoW", "World of Warcraft"),
    ("osi", "OSI", "Diablo II: Resurrected"),
    ("w3", "W3", "Warcraft III: Reforged"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledGame {
    pub target: Target,
    pub name: String,
    pub directory: Option<PathBuf>,
    pub program: Option<String>,
}

fn read(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

fn json(path: &Path, limit: u64) -> Option<Value> {
    let bytes = read(path, limit)?;
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).ok()
}

fn directory(path: &Path) -> bool {
    path.is_absolute()
        && !path.to_string_lossy().starts_with(['\\'])
        && !path.to_string_lossy().starts_with("//")
        && !path.components().any(|part| part == Component::ParentDir)
        && path.is_dir()
}

// Legendary stores some relative paths with a leading separator. Never
// interpret them as an absolute path, even if the file exists elsewhere.
fn epic_program(dir: &Path, record: &Value) -> Option<Option<String>> {
    let Some(raw) = record.as_str() else {
        return Some(None);
    };
    let raw = raw.trim_start_matches(['/', '\\']);
    if raw.split(['/', '\\']).any(|part| part == "..") || raw.contains(':') {
        return None;
    }
    Some(verified(dir, raw))
}

fn verified(dir: &Path, raw: &str) -> Option<String> {
    let file = raw.replace('\\', "/");
    let path = Path::new(&file);
    let relative = if path.is_absolute() {
        path.strip_prefix(dir).ok()?
    } else {
        path
    };
    if relative.as_os_str().is_empty() || relative.to_str()?.contains(':') {
        return None;
    }
    let mut full = dir.to_owned();
    for part in relative.components() {
        if !matches!(part, Component::Normal(_) | Component::CurDir) {
            return None;
        }
        full.push(part);
        if full.symlink_metadata().ok()?.is_symlink() {
            return None;
        }
    }
    let name = full.file_name()?.to_str()?;
    (full.is_file() && !name.chars().any(char::is_control)).then(|| name.into())
}

fn candidate(
    target: Target,
    name: &str,
    dir: &Path,
    program: Option<String>,
) -> Option<InstalledGame> {
    let folder = if dir.as_os_str().is_empty() && matches!(target.provider, Lutris | LutrisFlatpak)
    {
        None
    } else if directory(dir) {
        Some(dir.to_owned())
    } else {
        return None;
    };
    let name = name.trim();
    if name.is_empty() || name.len() > 512 || name.chars().any(char::is_control) {
        return None;
    }
    Some(InstalledGame {
        target,
        name: name.to_owned(),
        directory: folder,
        program,
    })
}

#[derive(Default)]
pub struct Library {
    pub games: Vec<InstalledGame>,
    pub ambiguous: bool,
}

fn unique(mut games: Vec<InstalledGame>) -> Library {
    let mut ambiguous = false;
    games.sort_by(|a, b| a.target.cmp(&b.target));
    let mut result = Vec::new();
    for group in games.chunk_by(|a, b| a.target == b.target) {
        let first = &group[0];
        if group.iter().all(|g| g.directory == first.directory) {
            let mut game = first.clone();
            if group.iter().any(|g| g.program != first.program) {
                game.program = None
            }
            result.push(game);
        } else {
            ambiguous = true;
        }
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    Library {
        games: result,
        ambiguous,
    }
}

fn gog_info(dir: &Path, id: &str) -> Option<(String, Option<String>)> {
    if !directory(dir) {
        return None;
    }
    let info = json(&dir.join(format!("goggame-{id}.info")), 1 << 20)?;
    if info["gameId"] != id
        || info["rootGameId"].as_str().is_some_and(|root| root != id)
        || info["standalone"] == false
    {
        return None;
    }
    let mut tasks = info["playTasks"]
        .as_array()?
        .iter()
        .filter(|task| task["isPrimary"] == true);
    let program = if let Some(primary) = tasks.next()
        && tasks.next().is_none()
        && primary["type"] == "FileTask"
    {
        primary["path"]
            .as_str()
            .and_then(|path| verified(dir, path))
            .filter(|file| super::steam_program::is_game_program(file))
    } else {
        None
    };
    Some((info["name"].as_str()?.into(), program))
}
#[cfg(target_os = "linux")]
pub mod linux;
pub mod windows;

#[cfg(target_os = "linux")]
pub use linux::standard;
#[cfg(windows)]
pub use windows::standard;
#[cfg(not(any(windows, target_os = "linux")))]
pub fn standard() -> Library {
    Library::default()
}

pub fn unavailable() -> crate::error::AppError {
    crate::error::AppError::validation(
        "launcher_unavailable",
        "The launcher could not start this game.",
    )
}

pub fn open(
    target: &Target,
    attempt: &crate::launch::LaunchToken,
) -> Result<(), crate::error::AppError> {
    #[cfg(windows)]
    let (program, args) = match windows::resolve(target).ok_or_else(unavailable)? {
        Dispatch::Uri(uri) => {
            use ::windows::{
                Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
                core::{HSTRING, w},
            };
            // The URI has a fixed scheme and three validated ID components.
            let result = unsafe {
                ShellExecuteW(
                    None,
                    w!("open"),
                    &HSTRING::from(uri),
                    None,
                    None,
                    SW_SHOWNORMAL,
                )
            };
            return if result.0 as isize > 32 {
                Ok(())
            } else {
                Err(unavailable())
            };
        }
        Dispatch::Command(name, args) => (windows::client(name).ok_or_else(unavailable)?, args),
    };
    #[cfg(not(windows))]
    let (program, args) = match target.dispatch(None) {
        Some(Dispatch::Command(name @ ("heroic" | "lutris" | "flatpak"), args)) => {
            if name == "flatpak"
                && !std::process::Command::new("flatpak")
                    .args(["info", &args[1]])
                    .output()
                    .is_ok_and(|r| r.status.success())
            {
                return Err(unavailable());
            }
            (PathBuf::from(name), args)
        }
        _ => return Err(unavailable()),
    };
    let start = |args: &[String]| {
        // The player can cancel while the client is starting.
        if attempt.ended() {
            return Ok(());
        }
        let child = std::process::Command::new(&program)
            .args(args)
            .spawn()
            .map_err(|_| unavailable())?;
        // Windows releases the handle on drop. Unix needs to reap the child,
        // which may outlive the game, independently of launch readiness.
        #[cfg(windows)]
        drop(child);
        #[cfg(not(windows))]
        std::thread::spawn(move || {
            let mut child = child;
            let _ = child.wait();
        });
        Ok(())
    };
    #[cfg(windows)]
    if target.provider == BattleNet {
        return windows::launch_battle(
            || {
                crate::process::windows_processes()
                    .map(|list| {
                        list.iter()
                            .filter(|p| p.executable.eq_ignore_ascii_case("Battle.net.exe"))
                            .count()
                    })
                    .map_err(|_| unavailable())
            },
            |launch| start(if launch { &args } else { &[] }),
            std::thread::sleep,
            || attempt.ended(),
        );
    }
    start(&args)
}

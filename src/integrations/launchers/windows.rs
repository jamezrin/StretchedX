//! Registry access stays here so the readers can run against temporary folders on Linux.
use super::*;
use prost::Message;

fn epic(path: &Path) -> Option<InstalledGame> {
    let item = json(path, 1 << 20)?;
    let app = item["AppName"].as_str()?;
    let launchable = item["AppCategories"]
        .as_array()
        .is_some_and(|tags| tags.iter().any(|tag| tag == "addons/launchable"));
    if item["bIsIncompleteInstall"] != false
        || item["bIsApplication"] == false
        || !launchable
            && item["MainGameAppName"]
                .as_str()
                .is_some_and(|main| !main.is_empty() && main != app)
        || item["AppCategories"].as_array().is_some_and(|tags| {
            tags.iter().any(|tag| {
                tag.as_str().is_some_and(|s| {
                    (!launchable && (s.starts_with("addons") || s == "dlc"))
                        || s.starts_with("plugins")
                })
            })
        })
        || app.starts_with("UE_")
        || app == "EpicGamesLauncher"
    {
        return None;
    }
    let id = format!(
        "{}:{}:{app}",
        item["CatalogNamespace"].as_str()?,
        item["CatalogItemId"].as_str()?
    );
    let dir = Path::new(item["InstallLocation"].as_str()?);
    if !directory(dir) {
        return None;
    }
    let program = epic_program(dir, &item["LaunchExecutable"])?
        .filter(|file| super::super::steam_program::is_game_program(file));
    candidate(
        Target::new(Epic, &id)?,
        item["DisplayName"].as_str()?,
        dir,
        program,
    )
}

fn gog(id: &str, dir: &Path) -> Option<InstalledGame> {
    let target = Target::new(Gog, id)?;
    let (name, program) = gog_info(dir, id)?;
    candidate(target, &name, dir, program)
}

// Only the fields we use from Agent's protobuf schema (see docs/launchers.md).
#[derive(Message)]
struct Database {
    #[prost(message, repeated, tag = "1")]
    installs: Vec<Product>,
}
#[derive(Message)]
struct Product {
    #[prost(string, tag = "2")]
    code: String,
    #[prost(message, optional, tag = "3")]
    settings: Option<Settings>,
    #[prost(message, optional, tag = "4")]
    cached: Option<Cached>,
}
#[derive(Message)]
struct Settings {
    #[prost(string, tag = "1")]
    path: String,
}
#[derive(Message)]
struct Cached {
    #[prost(message, optional, tag = "1")]
    state: Option<State>,
}
#[derive(Message)]
struct State {
    #[prost(bool, tag = "1")]
    installed: bool,
    #[prost(bool, tag = "2")]
    playable: bool,
}

fn battle(product: Product) -> Option<InstalledGame> {
    let state = product.cached?.state?;
    if !state.installed || !state.playable {
        return None;
    }
    let (_, key, name) = BATTLE
        .iter()
        .find(|(code, _, _)| code.eq_ignore_ascii_case(&product.code))?;
    candidate(
        Target::new(BattleNet, key)?,
        name,
        Path::new(&product.settings?.path),
        None,
    )
}

pub fn scan(manifests: &Path, gog_games: &[(String, PathBuf)], db: &Path) -> Library {
    let items = fs::read_dir(manifests)
        .into_iter()
        .flatten()
        .take(4096)
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "item"))
        .filter_map(|path| epic(&path));
    let galaxy = gog_games
        .iter()
        .take(4096)
        .filter_map(|(id, dir)| gog(id, dir));
    let products = read(db, 512 << 10)
        .and_then(|bytes| Database::decode(bytes.as_slice()).ok())
        .into_iter()
        .flat_map(|db| db.installs)
        .take(4096)
        .filter_map(battle);
    unique(items.chain(galaxy).chain(products).collect())
}

#[cfg(windows)]
mod native {
    use super::*;
    use winreg::{RegKey, enums::*};

    fn keys(path: &str) -> impl Iterator<Item = RegKey> + '_ {
        [KEY_WOW64_32KEY, KEY_WOW64_64KEY]
            .into_iter()
            .filter_map(move |view| {
                RegKey::predef(HKEY_LOCAL_MACHINE)
                    .open_subkey_with_flags(path, KEY_READ | view)
                    .ok()
            })
    }

    fn registry() -> Vec<(String, PathBuf)> {
        let mut games = Vec::new();
        for root in keys(r"SOFTWARE\GOG.com\Games") {
            for id in root.enum_keys().take(2048).flatten() {
                if let Ok(key) = root.open_subkey(&id)
                    && let Ok(path) = key.get_value::<String, _>("path")
                {
                    games.push((id, path.into()));
                }
            }
        }
        games
    }

    pub fn standard() -> Library {
        let root = std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        scan(
            &root.join(r"Epic\EpicGamesLauncher\Data\Manifests"),
            &registry(),
            &root.join(r"Battle.net\Agent\product.db"),
        )
    }

    pub(in crate::integrations::launchers) fn resolve(target: &Target) -> Option<Dispatch> {
        match target.provider {
            Gog => {
                let games = unique(
                    registry()
                        .into_iter()
                        .filter(|(id, _)| id == &target.id)
                        .filter_map(|(id, path)| gog(&id, &path))
                        .collect(),
                );
                let [game] = games.games.as_slice() else {
                    return None;
                };
                target.dispatch(game.directory.as_ref()?.to_str())
            }
            BattleNet | Epic => target.dispatch(None),
            _ => None,
        }
    }

    pub(in crate::integrations::launchers) fn client(program: &str) -> Option<PathBuf> {
        let directory = match program {
            "GalaxyClient.exe" => keys(r"SOFTWARE\GOG.com\GalaxyClient\paths")
                .find_map(|k| k.get_value::<String, _>("client").ok()),
            "Battle.net.exe" => {
                keys(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Battle.net")
                    .find_map(|k| k.get_value::<String, _>("InstallLocation").ok())
                    .or_else(|| {
                        std::env::var("ProgramFiles(x86)")
                            .ok()
                            .map(|p| format!(r"{p}\Battle.net"))
                    })
            }
            _ => None,
        }?;
        let path = Path::new(&directory).join(program);
        (super::directory(Path::new(&directory)) && path.is_file()).then_some(path)
    }
}
#[cfg(windows)]
pub use native::standard;
#[cfg(windows)]
pub(super) use native::{client, resolve};

/// Playnite waits for five Battle.net processes and another five seconds on
/// cold starts. Never send the game request if startup stalls or the client exits.
pub fn launch_battle(
    mut count: impl FnMut() -> Result<usize, crate::error::AppError>,
    mut start: impl FnMut(bool) -> Result<(), crate::error::AppError>,
    mut wait: impl FnMut(std::time::Duration),
    cancelled: impl Fn() -> bool,
) -> Result<(), crate::error::AppError> {
    use std::time::Duration;
    if count()? > 0 {
        return start(true);
    }
    start(false)?;
    for _ in 0..30 {
        wait(Duration::from_secs(1));
        if cancelled() {
            return Ok(());
        }
        if count()? >= 5 {
            for _ in 0..5 {
                wait(Duration::from_secs(1));
                if cancelled() {
                    return Ok(());
                }
            }
            if count()? >= 5 {
                return start(true);
            }
            break;
        }
    }
    Err(crate::error::AppError::validation(
        "battle_not_ready",
        "Battle.net did not finish starting.",
    ))
}

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

use crate::{
    error::AppError,
    integrations::vdf::{VdfValue, parse},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamGame {
    pub app_id: u32,
    pub name: String,
    pub install_dir: PathBuf,
    pub manifest_path: PathBuf,
}

/// Opens an installed game in Steam.
pub fn launch_url(app_id: u32) -> Option<String> {
    (app_id > 0).then(|| format!("steam://rungameid/{app_id}"))
}

/// Discovers installed Steam applications without reading or modifying `localconfig.vdf`.
pub struct SteamDiscovery;

impl SteamDiscovery {
    pub fn standard_roots() -> Vec<PathBuf> {
        standard_roots_from(home_directory().as_deref(), windows_steam_roots())
    }

    pub fn scan_standard() -> Result<Vec<SteamGame>, AppError> {
        Self::scan(&Self::standard_roots())
    }

    /// Lists installed games. A damaged file is skipped and logged so it cannot hide the rest; the
    /// first problem is only returned when it left nothing to show.
    pub fn scan(roots: &[PathBuf]) -> Result<Vec<SteamGame>, AppError> {
        let mut problems = Vec::new();
        let mut games = BTreeMap::new();
        for library in discover_libraries(roots, &mut problems) {
            for manifest_path in manifest_paths(&library.join("steamapps"), &mut problems) {
                match game_from_manifest(&manifest_path) {
                    Ok(game) if is_steam_tool(game.app_id, &game.name) => {}
                    Ok(game) => {
                        games.entry(game.app_id).or_insert(game);
                    }
                    Err(error) => problems.push(error),
                }
            }
        }

        for problem in &problems {
            tracing::warn!(code = problem.code(), message = %problem.message, "skipped Steam data");
        }
        match problems.into_iter().next() {
            Some(problem) if games.is_empty() => Err(problem),
            _ => Ok(games.into_values().collect()),
        }
    }
}

fn manifest_paths(steamapps: &Path, problems: &mut Vec<AppError>) -> Vec<PathBuf> {
    let entries = match fs::read_dir(steamapps) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            problems.push(read_error("read_steamapps_failed", steamapps, error));
            return Vec::new();
        }
    };
    let mut paths = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) if is_manifest(&entry.path()) => paths.push(entry.path()),
            Ok(_) => {}
            Err(error) => problems.push(read_error("read_steamapps_failed", steamapps, error)),
        }
    }
    paths.sort();
    paths
}

/// Steam installs its own tools as ordinary apps and the manifest does not say which is which.
fn is_steam_tool(app_id: u32, name: &str) -> bool {
    const STEAMWORKS_REDISTRIBUTABLES: u32 = 228_980;
    const STEAM_VR: u32 = 250_820;

    let is_proton = name.strip_prefix("Proton ").is_some_and(|variant| {
        variant.starts_with(|character: char| character.is_ascii_digit())
            || matches!(variant, "Experimental" | "Hotfix" | "Next")
            || variant.ends_with(" Runtime")
    });
    matches!(app_id, STEAMWORKS_REDISTRIBUTABLES | STEAM_VR)
        || is_proton
        || name.starts_with("Steam Linux Runtime")
        || name.ends_with("Dedicated Server")
}

fn standard_roots_from(
    home: Option<&Path>,
    windows_roots: impl IntoIterator<Item = PathBuf>,
) -> Vec<PathBuf> {
    let mut roots = windows_roots.into_iter().collect::<Vec<_>>();
    if let Some(home) = home {
        roots.push(home.join(".steam").join("steam"));
        roots.push(home.join(".local").join("share").join("Steam"));
        roots.push(
            home.join(".var")
                .join("app")
                .join("com.valvesoftware.Steam")
                .join("data")
                .join("Steam"),
        );
    }

    roots
}

fn home_directory() -> Option<PathBuf> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(PathBuf::from))
}

fn windows_steam_roots() -> Vec<PathBuf> {
    let mut roots = registered_steam_roots();
    roots.extend(
        ["PROGRAMFILES(X86)", "ProgramFiles"]
            .into_iter()
            .filter_map(env::var_os)
            .map(|program_files| PathBuf::from(program_files).join("Steam")),
    );
    if let Some(user_profile) = env::var_os("USERPROFILE") {
        roots.push(
            PathBuf::from(user_profile)
                .join("AppData")
                .join("Local")
                .join("Steam"),
        );
    }
    roots
}

/// Where the Steam installer says it put Steam, which covers installs outside Program Files.
#[cfg(windows)]
fn registered_steam_roots() -> Vec<PathBuf> {
    use winreg::{
        RegKey,
        enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
    };

    [
        (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
        ),
    ]
    .into_iter()
    .filter_map(|(hive, key, value)| {
        let key = RegKey::predef(hive).open_subkey(key).ok()?;
        key.get_value::<String, _>(value).ok()
    })
    .filter(|path| !path.trim().is_empty())
    .map(PathBuf::from)
    .collect()
}

#[cfg(not(windows))]
fn registered_steam_roots() -> Vec<PathBuf> {
    Vec::new()
}

fn discover_libraries(roots: &[PathBuf], problems: &mut Vec<AppError>) -> Vec<PathBuf> {
    let mut libraries = roots.to_vec();
    for root in roots {
        let libraryfolders_path = root.join("steamapps").join("libraryfolders.vdf");
        let contents = match fs::read_to_string(&libraryfolders_path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                problems.push(read_error(
                    "read_steam_libraryfolders_failed",
                    &libraryfolders_path,
                    error,
                ));
                continue;
            }
        };
        match parse(&contents) {
            Ok(document) => libraries.extend(library_paths(root, &document)),
            Err(error) => problems.push(AppError::backend(
                "invalid_steam_libraryfolders",
                format!(
                    "Could not parse {}: {}",
                    libraryfolders_path.display(),
                    error.message
                ),
                None,
            )),
        }
    }

    distinct_directories(libraries)
}

/// Keeps the first spelling of each real directory. Steam links `~/.steam/steam` to its data
/// folder, and Windows reports the same path with different casing in different places.
fn distinct_directories(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    paths
        .into_iter()
        .filter(|path| seen.insert(fs::canonicalize(path).unwrap_or_else(|_| path.clone())))
        .collect()
}

fn library_paths(root: &Path, document: &VdfValue) -> Vec<PathBuf> {
    let Some(libraryfolders) = document.get("libraryfolders") else {
        return Vec::new();
    };
    let Some(entries) = libraryfolders.entries() else {
        return Vec::new();
    };

    entries
        .iter()
        .filter(|(key, _)| key.parse::<u32>().is_ok())
        .filter_map(|(_, value)| match value {
            VdfValue::String(path) => Some(path.as_str()),
            VdfValue::Object(_) => value.get("path").and_then(VdfValue::as_str),
        })
        .filter(|path| !path.trim().is_empty())
        .map(|path| {
            let path = PathBuf::from(path);
            if path.is_absolute() {
                path
            } else {
                root.join(path)
            }
        })
        .collect()
}

fn game_from_manifest(manifest_path: &Path) -> Result<SteamGame, AppError> {
    let contents = fs::read_to_string(manifest_path)
        .map_err(|error| read_error("read_steam_manifest_failed", manifest_path, error))?;
    let document = parse(&contents).map_err(|error| {
        AppError::backend(
            "invalid_steam_manifest",
            format!(
                "Could not parse {}: {}",
                manifest_path.display(),
                error.message
            ),
            None,
        )
    })?;
    let app_state = document
        .get("appstate")
        .ok_or_else(|| invalid_manifest(manifest_path, "missing AppState object"))?;
    let app_id = required_manifest_value(app_state, "appid", manifest_path)?
        .parse::<u32>()
        .map_err(|_| invalid_manifest(manifest_path, "appid is not a u32"))?;
    let name = required_manifest_value(app_state, "name", manifest_path)?.to_owned();
    let install_name = required_manifest_value(app_state, "installdir", manifest_path)?;
    let library = manifest_path
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| invalid_manifest(manifest_path, "manifest is not inside a Steam library"))?;

    Ok(SteamGame {
        app_id,
        name,
        install_dir: library.join("steamapps").join("common").join(install_name),
        manifest_path: manifest_path.to_owned(),
    })
}

fn required_manifest_value<'a>(
    app_state: &'a VdfValue,
    key: &str,
    manifest_path: &Path,
) -> Result<&'a str, AppError> {
    app_state
        .get(key)
        .and_then(VdfValue::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| invalid_manifest(manifest_path, format!("missing {key}")))
}

fn is_manifest(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            let lower = name.to_ascii_lowercase();
            lower.starts_with("appmanifest_") && lower.ends_with(".acf")
        })
}

fn read_error(code: &str, path: &Path, error: std::io::Error) -> AppError {
    AppError::backend(
        code,
        format!("Could not read {}: {error}", path.display()),
        None,
    )
}

fn invalid_manifest(manifest_path: &Path, detail: impl AsRef<str>) -> AppError {
    AppError::backend(
        "invalid_steam_manifest",
        format!(
            "Could not parse {}: {}",
            manifest_path.display(),
            detail.as_ref()
        ),
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::{library_paths, standard_roots_from};
    use crate::integrations::vdf::parse;
    use std::path::Path;

    #[test]
    fn parses_the_legacy_windows_libraryfolders_format() {
        let document = parse(r#""LibraryFolders" { "1" "D:\\SteamLibrary" }"#).unwrap();

        assert_eq!(
            library_paths(Path::new("C:/Steam"), &document),
            vec![Path::new("C:/Steam").join(r"D:\SteamLibrary")]
        );
    }

    #[test]
    fn standard_roots_include_the_flatpak_steam_location_without_reading_home() {
        let home = Path::new("/home/example");
        let roots = standard_roots_from(Some(home), Vec::new());

        assert!(roots.contains(&home.join(".steam").join("steam")));
        assert!(roots.contains(&home.join(".local").join("share").join("Steam")));
        assert!(
            roots.contains(
                &home
                    .join(".var")
                    .join("app")
                    .join("com.valvesoftware.Steam")
                    .join("data")
                    .join("Steam")
            )
        );
    }
}

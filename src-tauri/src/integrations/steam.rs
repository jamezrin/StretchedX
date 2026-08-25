use std::{
    collections::BTreeSet,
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

/// Discovers installed Steam applications without reading or modifying `localconfig.vdf`.
pub struct SteamDiscovery;

impl SteamDiscovery {
    pub fn standard_roots() -> Vec<PathBuf> {
        standard_roots_from(home_directory().as_deref(), windows_steam_roots())
    }

    pub fn scan_standard() -> Result<Vec<SteamGame>, AppError> {
        Self::scan(&Self::standard_roots())
    }

    pub fn scan(roots: &[PathBuf]) -> Result<Vec<SteamGame>, AppError> {
        let libraries = discover_libraries(roots)?;
        let mut manifest_paths = BTreeSet::new();
        for library in libraries {
            let steamapps = library.join("steamapps");
            let entries = match fs::read_dir(&steamapps) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(read_error("read_steamapps_failed", &steamapps, error)),
            };

            for entry in entries {
                let entry = entry
                    .map_err(|error| read_error("read_steamapps_failed", &steamapps, error))?;
                let path = entry.path();
                if is_manifest(&path) {
                    manifest_paths.insert(path);
                }
            }
        }

        let mut games = manifest_paths
            .into_iter()
            .map(|manifest_path| game_from_manifest(&manifest_path))
            .collect::<Result<Vec<_>, _>>()?;
        games.sort_by(|left, right| {
            left.app_id
                .cmp(&right.app_id)
                .then_with(|| left.name.cmp(&right.name))
        });
        Ok(games)
    }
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

    deduplicate_paths(roots)
}

fn home_directory() -> Option<PathBuf> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(PathBuf::from))
}

fn windows_steam_roots() -> Vec<PathBuf> {
    let mut roots = ["PROGRAMFILES(X86)", "ProgramFiles"]
        .into_iter()
        .filter_map(env::var_os)
        .map(|program_files| PathBuf::from(program_files).join("Steam"))
        .collect::<Vec<_>>();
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

fn discover_libraries(roots: &[PathBuf]) -> Result<Vec<PathBuf>, AppError> {
    let mut libraries = roots.to_vec();
    for root in roots {
        let libraryfolders_path = root.join("steamapps").join("libraryfolders.vdf");
        let contents = match fs::read_to_string(&libraryfolders_path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(read_error(
                    "read_steam_libraryfolders_failed",
                    &libraryfolders_path,
                    error,
                ));
            }
        };
        let document = parse(&contents).map_err(|error| {
            AppError::backend(
                "invalid_steam_libraryfolders",
                format!(
                    "Could not parse {}: {}",
                    libraryfolders_path.display(),
                    error.message
                ),
                None,
            )
        })?;
        libraries.extend(library_paths(root, &document));
    }

    Ok(deduplicate_paths(libraries))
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

fn deduplicate_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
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

//! Finding the program of a Steam game that is not running.

use std::{
    fs,
    path::{Path, PathBuf},
};

use stretchedx_lib::integrations::{
    steam::SteamGame, steam_icon::cover_address, steam_program::find_program,
};
use tempfile::{TempDir, tempdir};

/// A value in Steam's cache.
enum Value {
    Text(&'static str),
    Number(i32),
    Object(Vec<(&'static str, Value)>),
}
use Value::{Number, Object, Text};

const NAMES: [&str; 18] = [
    "appinfo",
    "config",
    "launch",
    "0",
    "1",
    "executable",
    "type",
    "oslist",
    "osarch",
    "betakey",
    "ownsdlc",
    "common",
    "library_assets_full",
    "library_capsule",
    "image",
    "header_image",
    "english",
    "german",
];

fn write_value(file: &mut Vec<u8>, value: &Value) {
    match value {
        Text(text) => file.extend([text.as_bytes(), &[0]].concat()),
        Number(number) => file.extend(number.to_le_bytes()),
        Object(entries) => {
            for (name, value) in entries {
                file.push(match value {
                    Object(_) => 0,
                    Text(_) => 1,
                    Number(_) => 2,
                });
                let name = NAMES.iter().position(|known| known == name).unwrap() as u32;
                file.extend(name.to_le_bytes());
                write_value(file, value);
            }
            file.push(8);
        }
    }
}

/// Steam's cache with these launch options for each app.
fn cache(apps: Vec<(u32, Vec<Value>)>) -> Vec<u8> {
    let apps = apps.into_iter().map(|(app_id, options)| {
        let launch = Object(["0", "1"].into_iter().zip(options).collect());
        (app_id, vec![("config", Object(vec![("launch", launch)]))])
    });
    cache_of(apps.collect())
}

/// Steam's cache with this about each app.
fn cache_of(apps: Vec<(u32, Vec<(&'static str, Value)>)>) -> Vec<u8> {
    let mut file = 0x0756_4429_u32.to_le_bytes().to_vec();
    file.extend(1_u32.to_le_bytes());
    file.extend([0; 8]);
    for (app_id, info) in apps {
        let mut app = vec![0; 60];
        write_value(&mut app, &Object(vec![("appinfo", Object(info))]));
        file.extend(app_id.to_le_bytes());
        file.extend((app.len() as u32).to_le_bytes());
        file.extend(app);
    }
    file.extend(0_u32.to_le_bytes());
    let names = file.len() as u64;
    file[8..16].copy_from_slice(&names.to_le_bytes());
    file.extend((NAMES.len() as u32).to_le_bytes());
    for name in NAMES {
        write_value(&mut file, &Text(name));
    }
    file
}

fn option(executable: &'static str, config: Vec<(&'static str, Value)>) -> Value {
    Object(vec![
        ("executable", Text(executable)),
        ("config", Object(config)),
    ])
}

fn typed(kind: &'static str, executable: &'static str) -> Value {
    Object(vec![("executable", Text(executable)), ("type", Text(kind))])
}

struct Steam(TempDir);

impl Steam {
    /// Steam with one game, number 7, that has these files.
    fn with(files: &[&str]) -> Self {
        let steam = Self(tempdir().unwrap());
        for file in files {
            let file = steam.game().install_dir.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "").unwrap();
        }
        steam
    }

    fn cached(self, cache: impl AsRef<[u8]>) -> Self {
        let folder = self.0.path().join("appcache");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("appinfo.vdf"), cache).unwrap();
        self
    }

    fn starting(self, options: Vec<Value>) -> Self {
        let other = vec![option("other.exe", Vec::new())];
        self.cached(cache(vec![(3, other), (7, options)]))
    }

    fn game(&self) -> SteamGame {
        SteamGame {
            app_id: 7,
            name: "Game".into(),
            install_dir: self.0.path().join("steamapps").join("common").join("Game"),
            manifest_path: PathBuf::new(),
        }
    }

    fn program(&self) -> Option<String> {
        let nowhere = Path::new("nowhere").to_owned();
        find_program(&[nowhere, self.0.path().to_owned()], &self.game())
    }
}

#[test]
fn uses_the_windows_program_steam_starts() {
    let steam = Steam::with(&["bin/x64/game.exe", "tool.exe", "game.sh"]).starting(vec![
        option("game.sh", vec![("oslist", Text("linux"))]),
        option(
            "bin\\x64/game.exe",
            vec![("oslist", Text("windows")), ("osarch", Number(64))],
        ),
    ]);

    assert_eq!(steam.program().as_deref(), Some("game.exe"));
}

#[test]
fn prefers_the_default_and_64_bit_programs() {
    let files = ["first.exe", "second.exe"];
    let default = vec![typed("none", "first.exe"), typed("default", "second.exe")];
    let wide = vec![
        option("first.exe", vec![("osarch", Text("32"))]),
        option("second.exe", vec![("osarch", Text("64"))]),
    ];

    for options in [default, wide] {
        let steam = Steam::with(&files).starting(options);
        assert_eq!(steam.program().as_deref(), Some("second.exe"));
    }
}

#[test]
fn passes_over_what_is_not_the_game() {
    let others = [
        option("other.exe", vec![("betakey", Text("preview"))]),
        option("other.exe", vec![("ownsdlc", Number(5))]),
        option("other.exe", vec![("oslist", Text("macos"))]),
        typed("editor", "other.exe"),
        typed("default", "missing.exe"),
        typed("default", "GameLauncher.exe"),
        typed("default", "..\\Other\\other.exe"),
    ];
    for other in others {
        let files = [
            "game.exe",
            "other.exe",
            "GameLauncher.exe",
            "../Other/other.exe",
        ];
        let steam = Steam::with(&files).starting(vec![other, typed("none", "game.exe")]);
        assert_eq!(steam.program().as_deref(), Some("game.exe"));
    }
}

#[test]
fn looks_in_the_folder_when_steam_only_starts_a_launcher() {
    let steam = Steam::with(&[
        "REDprelauncher.exe",
        "bin/x64/Cyberpunk2077.exe",
        "bin/x64/CrashReporter.exe",
        "_CommonRedist/vcredist/vc_x64.exe",
        "readme.txt",
    ])
    .starting(vec![typed("default", "REDprelauncher.exe")]);

    assert_eq!(steam.program().as_deref(), Some("Cyberpunk2077.exe"));
}

#[test]
fn does_not_choose_between_several_programs_or_fill_in_a_launcher() {
    let launcher = Steam::with(&["Launcher.exe"]).starting(vec![typed("default", "Launcher.exe")]);

    assert_eq!(launcher.program(), None);
    assert_eq!(Steam::with(&["game.exe", "bin/tool.exe"]).program(), None);
    assert_eq!(Steam::with(&[]).program(), None);
}

#[test]
fn does_without_a_cache_it_cannot_read() {
    let good = cache(vec![(7, vec![typed("default", "game.exe")])]);
    let mut newer = good.clone();
    newer[0] += 1;
    let mut caches = vec![newer, cache(Vec::new())];
    // Wherever the file breaks off.
    caches.extend((0..good.len()).map(|length| good[..length].to_vec()));

    for cache in caches {
        let steam = Steam::with(&["game.exe"]).cached(cache);
        assert_eq!(steam.program().as_deref(), Some("game.exe"));
    }
}

fn cover(common: Vec<(&'static str, Value)>) -> Option<String> {
    let steam = Steam::with(&[]).cached(cache_of(vec![(7, vec![("common", Object(common))])]));
    cover_address(&[PathBuf::from("nowhere"), steam.0.path().to_owned()], 7)
}

fn library(files: Vec<(&'static str, Value)>) -> (&'static str, Value) {
    let capsule = Object(vec![("image", Object(files))]);
    (
        "library_assets_full",
        Object(vec![("library_capsule", capsule)]),
    )
}

fn header() -> (&'static str, Value) {
    let files = vec![("english", Text("0a1b/header.jpg"))];
    ("header_image", Object(files))
}

#[test]
fn a_cover_is_where_steam_says_it_is() {
    const FOLDER: &str = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/7";
    let german = ("german", Text("2c3d/german.jpg"));
    let english = ("english", Text("2c3d/library_capsule.jpg"));

    assert_eq!(
        cover(vec![header(), library(vec![german, english])]),
        Some(format!("{FOLDER}/2c3d/library_capsule.jpg"))
    );
    let german = ("german", Text("2c3d/german.jpg"));
    assert_eq!(
        cover(vec![library(vec![german])]),
        Some(format!("{FOLDER}/2c3d/german.jpg"))
    );
    assert_eq!(
        cover(vec![header()]),
        Some(format!("{FOLDER}/0a1b/header.jpg"))
    );
}

#[test]
fn a_game_without_a_usable_cover_has_no_address() {
    assert_eq!(cover(Vec::new()), None);
    assert_eq!(cover(vec![library(vec![("english", Text(""))])]), None);
    assert_eq!(cover(vec![library(vec![("english", Text("a b?c"))])]), None);
    assert_eq!(cover_address(&[PathBuf::from("nowhere")], 7), None);
}

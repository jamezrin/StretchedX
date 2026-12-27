//! What a game looks like in the list: the icon of its program, or else the one Steam shows for it.

mod support;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex, mpsc},
};

use futures::FutureExt as _;
use gpui::TestAppContext;
use stretchedx_lib::{
    app::{AppPaths, FoundGames},
    domain::{BackendCapabilities, ExecutableMatcher, Game, GameProfile},
    integrations::{steam::SteamGame, steam_icon::find_icon, steam_program::find_file},
    programs::{Picture, Program, find_picture_in, icon_png},
    storage::PictureStore,
    ui::model::{Model, System},
};
use support::{
    FakeBackend, app_in, display, profile,
    screen::{Screen, open_app, open_with},
    system,
};
use tempfile::{TempDir, tempdir};
use uuid::Uuid;

const STEAM_ICON: &[u8] = include_bytes!("fixtures/steam-icon.jpg");
const HASH: &str = "b61dc182c372d4f9517043ba04f4fa61308a30bb";

/// An icon that can be told from others by how wide it is.
fn icon(width: u32) -> Vec<u8> {
    let pixels = vec![255; width as usize * 4];
    icon_png(width, 1, &pixels, &pixels).unwrap()
}

fn game(name: &str, programs: &[&str], steam_app_id: Option<u32>) -> GameProfile {
    let mut game = profile(Uuid::new_v4(), "");
    game.game.name = name.into();
    game.game.steam_app_id = steam_app_id;
    game.game.executable_matchers = programs.iter().map(|name| matcher(name)).collect();
    game
}

fn matcher(program: &str) -> ExecutableMatcher {
    ExecutableMatcher {
        executable_name: program.into(),
    }
}

fn program(name: &str, icon: Option<Vec<u8>>) -> Program {
    Program {
        picked_path: None,
        name: name.into(),
        executable_name: format!("{name}.exe"),
        icon: icon.map(Arc::new),
        steam_app_id: None,
    }
}

fn write(path: impl AsRef<Path>, contents: &[u8]) {
    fs::create_dir_all(path.as_ref().parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

/// How wide the picture of a game is, if it has one.
fn width(model: &Model, id: Uuid) -> Option<i32> {
    Some(model.picture(id)?.size(0).width.0)
}

/// Where icons can be found, and what was looked for: the game, and how many of its processes.
#[derive(Clone, Default)]
struct Computer {
    icons: Arc<Mutex<BTreeMap<&'static str, u32>>>,
    /// Only while the program runs.
    running_icons: Arc<Mutex<BTreeMap<&'static str, u32>>>,
    looks: Arc<Mutex<Vec<(String, usize)>>>,
}

impl Computer {
    fn with(icons: &[(&'static str, u32)]) -> Self {
        let computer = Self::default();
        *computer.icons.lock().unwrap() = icons.iter().copied().collect();
        computer
    }

    fn looks(&self) -> Vec<(String, usize)> {
        self.looks.lock().unwrap().clone()
    }

    fn find(&self, game: &Game, running: &BTreeSet<u32>) -> Option<Picture> {
        let look = (game.name.clone(), running.len());
        self.looks.lock().unwrap().push(look);
        let mut icons = self.icons.lock().unwrap().clone();
        if !running.is_empty() {
            icons.extend(self.running_icons.lock().unwrap().iter());
        }
        game.executable_matchers.iter().find_map(|program| {
            let name = &program.executable_name;
            Some(Picture {
                program: Some(name.clone()),
                file: icon(*icons.get(name.as_str())?),
            })
        })
    }

    fn system(&self) -> System {
        let computer = self.clone();
        System {
            find_picture: Arc::new(move |game, running| computer.find(game, running)),
            ..system()
        }
    }
}

fn kept(screen: &Screen) -> PictureStore {
    PictureStore::new(AppPaths::in_directory(screen.folder.path()).pictures_path())
}

#[test]
fn a_picture_is_kept_for_a_program_however_its_name_is_written() {
    let folder = tempdir().unwrap();
    let store = PictureStore::new(folder.path().join("pictures"));
    assert_eq!(store.load("Rust.exe"), None);

    store.save("Rust.exe", &icon(1));
    store.save("RUST.EXE", &icon(2));
    store.save("Doom.exe", &icon(3));

    assert_eq!(store.load("rust.exe"), Some(icon(2)));
    store.keep_only(["Rust.exe", "Unknown.exe"]);
    assert_eq!(store.load("Rust.exe"), Some(icon(2)));
    assert_eq!(store.load("Doom.exe"), None);
}

#[test]
fn a_name_that_is_a_path_never_leaves_the_folder_with_pictures() {
    let folder = tempdir().unwrap();
    let store = PictureStore::new(folder.path().join("pictures"));
    write(folder.path().join("settings.png"), b"mine");

    for name in ["../settings", r"..\settings", "C:settings", ""] {
        assert_eq!(store.load(name), None, "{name}");
        store.save(name, b"other");
    }
    store.keep_only([]);

    let files = fs::read_dir(folder.path()).unwrap();
    assert_eq!(files.count(), 1);
    assert_eq!(
        fs::read(folder.path().join("settings.png")).unwrap(),
        b"mine"
    );
}

#[test]
fn steams_icon_is_found_where_older_and_newer_versions_keep_it() {
    let steam = tempdir().unwrap();
    let cache = steam.path().join("appcache").join("librarycache");
    let roots = [PathBuf::from("nowhere"), steam.path().to_owned()];
    write(cache.join("7_header.jpg"), b"header");
    write(cache.join("7").join("header.jpg"), b"header");
    write(cache.join("7").join("library_600x900.jpg"), b"cover");
    write(cache.join("7").join(HASH).join("logo.png"), b"logo");
    assert_eq!(find_icon(&roots, 7), None);

    write(cache.join("7_icon.jpg"), b"older");
    assert_eq!(find_icon(&roots, 7).as_deref(), Some(&b"older"[..]));

    write(cache.join("7").join(format!("{HASH}.jpg")), b"newer");
    assert_eq!(find_icon(&roots, 7).as_deref(), Some(&b"newer"[..]));
    assert_eq!(find_icon(&roots, 70), None);
}

#[test]
fn a_program_is_found_as_close_to_the_top_of_its_folder_as_it_gets() {
    let folder = tempdir().unwrap();
    let game = folder.path();
    for file in [
        "Game/Binaries/Win64/Game.exe",
        "Tools/Game.exe",
        "_CommonRedist/Setup.exe",
        "1/2/3/4/5/Deep.exe",
    ] {
        write(game.join(file), b"");
    }

    let found = |name: &str| find_file(game, name);
    assert_eq!(found("GAME.EXE"), Some(game.join("Tools").join("Game.exe")));
    assert_eq!(found("Setup.exe"), None);
    assert_eq!(found("Deep.exe"), None);
    assert_eq!(find_file(&game.join("missing"), "Game.exe"), None);
}

/// Steam with one game installed, number 7.
fn steam() -> TempDir {
    let steam = tempdir().unwrap();
    let apps = steam.path().join("steamapps");
    let manifest = r#""AppState" { "appid" "7" "name" "Rust" "installdir" "Rust" }"#;
    write(apps.join("appmanifest_7.acf"), manifest.as_bytes());
    write(apps.join("common/Rust/Rust.exe"), b"");
    write(apps.join("common/Rust/RustClient.exe"), b"");
    write(
        steam.path().join("appcache/librarycache/7_icon.jpg"),
        b"steam",
    );
    steam
}

/// What is found when only these files have an icon, which is their own path.
fn found(game: &GameProfile, running: &[&str], with_icon: &[&str], steam: &Path) -> Picture {
    let running: Vec<String> = running.iter().map(|path| (*path).to_owned()).collect();
    let icon = |path: &Path| {
        let has_icon = with_icon.iter().any(|name| path.ends_with(name));
        has_icon.then(|| path.to_string_lossy().into_owned().into_bytes())
    };
    let found = find_picture_in(&game.game, &running, &[steam.to_owned()], icon);
    found.unwrap_or(Picture {
        program: None,
        file: Vec::new(),
    })
}

#[test]
fn the_first_program_with_an_icon_gives_the_picture() {
    let steam = steam();
    let rust = game("Rust", &["Rust.exe", "RustClient.exe"], Some(7));

    let both = found(&rust, &[], &["Rust.exe", "RustClient.exe"], steam.path());
    assert_eq!(both.program.as_deref(), Some("Rust.exe"));
    let second = found(&rust, &[], &["RustClient.exe"], steam.path());
    assert_eq!(second.program.as_deref(), Some("RustClient.exe"));
}

#[test]
fn steams_icon_stands_in_for_a_program_without_one() {
    let steam = steam();
    for programs in [&["Rust.exe"][..], &["Elsewhere.exe"], &[]] {
        let picture = found(&game("Rust", programs, Some(7)), &[], &[], steam.path());
        assert_eq!((picture.program, picture.file), (None, b"steam".to_vec()));
    }
    // It belongs to the game, and nobody knows which one this is.
    let other = found(&game("Rust", &["Rust.exe"], None), &[], &[], steam.path());
    assert!(other.file.is_empty());
}

#[test]
fn a_running_program_is_found_wherever_it_is() {
    let steam = steam();
    let path = "/games/ROB RUN/ROB RUN.exe";
    let running = ["/usr/bin/other", path];
    let rob = game("ROB RUN", &["rob run.exe"], None);

    let picture = found(&rob, &running, &["ROB RUN.exe"], steam.path());

    assert_eq!(picture.program.as_deref(), Some("rob run.exe"));
    assert_eq!(picture.file, path.as_bytes());
}

#[gpui::test]
async fn a_game_shows_the_icon_of_its_program(cx: &mut TestAppContext) {
    let computer = Computer::with(&[("Rust.exe", 5)]);
    let games = vec![
        game("Rust", &["Rust.exe", "RustClient.exe"], None),
        game("Doom", &["Doom.exe"], None),
    ];
    let screen = open_with(computer.system(), FakeBackend::default(), games, cx).await;

    screen.see(cx, |view| view.has("picture-Rust")).await;
    screen.wait(cx, |_| computer.looks().len() == 2).await;

    let mut view = screen.window(cx);
    assert!(!view.has("picture-Doom"));
    assert_eq!(kept(&screen).load("Rust.exe"), Some(icon(5)));
}

#[gpui::test]
async fn a_picture_is_still_there_when_its_program_cannot_be_found_any_more(
    cx: &mut TestAppContext,
) {
    let folder = TempDir::new().unwrap();
    let pictures = AppPaths::in_directory(folder.path());
    PictureStore::new(pictures.pictures_path()).save("RustClient.exe", &icon(5));
    let computer = Computer::default();
    let rust = game("Rust", &["Rust.exe", "RustClient.exe"], None);
    let backend = FakeBackend::default();

    let screen = open_app(folder, computer.system(), backend, vec![rust], 0, cx).await;

    screen.see(cx, |view| view.has("picture-Rust")).await;
    assert!(computer.looks().is_empty());
}

#[gpui::test]
async fn a_damaged_picture_leaves_the_letter(cx: &mut TestAppContext) {
    let folder = TempDir::new().unwrap();
    let pictures = AppPaths::in_directory(folder.path());
    let store = PictureStore::new(pictures.pictures_path());
    store.save("Rust.exe", b"\x89PNG and then nothing");
    store.save("Doom.exe", &icon(5));
    let games = vec![
        game("Rust", &["Rust.exe"], None),
        game("Doom", &["Doom.exe"], None),
    ];

    let screen = open_app(folder, system(), FakeBackend::default(), games, 0, cx).await;

    let mut view = screen.see(cx, |view| view.has("picture-Doom")).await;
    assert!(!view.has("picture-Rust"));
}

#[gpui::test]
async fn other_programs_can_mean_another_picture(cx: &mut TestAppContext) {
    let computer = Computer::with(&[("Launcher.exe", 5), ("Rust.exe", 7)]);
    let rust = game("Rust", &["Launcher.exe"], None);
    let id = rust.id;
    let screen = open_with(computer.system(), FakeBackend::default(), vec![rust], cx).await;
    screen.until(cx, |model| width(model, id) == Some(5)).await;

    for (programs, expected) in [
        (&["Launcher.exe", "Rust.exe"][..], Some(5)),
        (&["Rust.exe"], Some(7)),
        (&["Unknown.exe"], None),
    ] {
        screen.model.update(cx, |model, cx| {
            let programs = programs.iter().map(|name| matcher(name)).collect();
            model.edit(|game| game.game.executable_matchers = programs, cx);
        });
        screen
            .until(cx, |model| width(model, id) == expected && !model.saving())
            .await;
    }
}

#[gpui::test]
async fn nothing_is_looked_for_without_a_window(cx: &mut TestAppContext) {
    let computer = Computer::with(&[("Rust.exe", 5)]);
    let rust = game("Rust", &["Rust.exe"], None);
    let folder = TempDir::new().unwrap();
    let app = app_in(
        folder,
        FakeBackend::default(),
        vec![rust],
        computer.system(),
        cx,
    );
    app.ready(cx).await;
    cx.run_until_parked();

    assert!(computer.looks().is_empty());
}

#[gpui::test]
async fn a_program_that_is_hard_to_find_gets_its_picture_when_the_game_is_played(
    cx: &mut TestAppContext,
) {
    let computer = Computer::default();
    let rob = game("ROB RUN", &["ROB RUN.exe"], None);
    let id = rob.id;
    let screen = open_with(computer.system(), FakeBackend::default(), vec![rob], cx).await;
    screen.wait(cx, |_| computer.looks().len() == 1).await;
    computer
        .running_icons
        .lock()
        .unwrap()
        .insert("ROB RUN.exe", 9);
    screen.watch();

    screen.programs.start("ROB RUN.exe");

    screen.see(cx, |view| view.has("picture-ROB RUN")).await;
    assert_eq!(kept(&screen).load("ROB RUN.exe"), Some(icon(9)));
    // Its settings are on, so nothing about the game itself may have changed.
    let locked = screen.model.read_with(cx, |model, _| model.locked(id));
    assert!(locked);
}

#[gpui::test]
async fn a_program_without_an_icon_is_only_asked_for_once_while_it_runs(cx: &mut TestAppContext) {
    let computer = Computer::default();
    let rust = game("Rust", &["Rust.exe"], None);
    let id = rust.id;
    let screen = open_with(computer.system(), FakeBackend::default(), vec![rust], cx).await;
    screen.watch();

    for _ in 0..2 {
        screen.programs.start("Rust.exe");
        screen
            .until(cx, |model| model.running().contains(&id))
            .await;
        screen.programs.stop("Rust.exe");
        screen.until(cx, |model| !model.locked(id)).await;
    }

    let looks = [("Rust".to_owned(), 0), ("Rust".to_owned(), 1)];
    screen.wait(cx, |_| computer.looks().len() >= 2).await;
    assert_eq!(computer.looks(), looks);
}

#[gpui::test]
async fn an_earlier_look_that_ends_later_does_not_take_the_picture_away(cx: &mut TestAppContext) {
    let (go_on, wait) = mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    let system = System {
        find_picture: Arc::new(move |_, running| {
            if running.is_empty() {
                let _ = wait.lock().unwrap().recv();
                return None;
            }
            Some(Picture {
                program: None,
                file: icon(9),
            })
        }),
        ..system()
    };
    let rust = game("Rust", &["Rust.exe"], None);
    let doom = game("Doom", &["Doom.exe"], None);
    let (id, other) = (rust.id, doom.id);
    let folder = TempDir::new().unwrap();
    let store = PictureStore::new(AppPaths::in_directory(folder.path()).pictures_path());
    store.save("Doom.exe", &icon(5));
    let games = vec![rust, doom];
    let screen = open_app(folder, system, FakeBackend::default(), games, 0, cx).await;
    screen.watch();
    screen.programs.start("Rust.exe");
    screen.until(cx, |model| width(model, id) == Some(9)).await;

    drop(go_on);

    // It is looked for after the first one has ended.
    screen
        .until(cx, |model| width(model, other) == Some(5))
        .await;
    screen
        .model
        .read_with(cx, |model, _| assert_eq!(width(model, id), Some(9)));
}

#[gpui::test]
async fn a_game_added_from_the_list_keeps_the_picture_it_had_there(cx: &mut TestAppContext) {
    let found = FoundGames {
        running: vec![program("ROB RUN", Some(icon(9)))],
        ..FoundGames::default()
    };
    let system = System {
        find_games: Arc::new(move || found.clone()),
        ..system()
    };
    let screen = open_with(system, FakeBackend::default(), Vec::new(), cx).await;
    screen.window(cx).press("add-game");
    let mut view = screen.see(cx, |view| view.has("picture-ROB RUN")).await;
    // Choosing a program is not adding it yet.
    view.press("found-ROB RUN.exe");
    assert_eq!(kept(&screen).load("ROB RUN.exe"), None);

    view.press("add-checked-game");

    screen
        .see(cx, |view| {
            !view.has("dialog") && view.has("picture-ROB RUN")
        })
        .await;
    assert_eq!(kept(&screen).load("ROB RUN.exe"), Some(icon(9)));
}

#[gpui::test]
async fn a_program_chosen_on_the_games_page_brings_its_picture(cx: &mut TestAppContext) {
    let system = System {
        choose_program: Some(Rc::new(|_, _| {
            async { Ok(Some(program("Rust", Some(icon(9))))) }.boxed()
        })),
        ..system()
    };
    let mut rust = game("Rust", &["typed.exe"], None);
    rust.display_settings.refresh_rate_millihertz = Some(144_000);
    let sizes = [(2560, 1440), (1920, 1440)];
    // With what Windows can do, the whole page fits in the window.
    let backend = FakeBackend {
        capabilities: Some(BackendCapabilities {
            scaling_fill: false,
            scaling_integer: false,
            launch_wrapping: false,
            ..BackendCapabilities::all()
        }),
        ..FakeBackend::with_displays(vec![display("display-1", "Main", &sizes)])
    };
    let screen = open_with(system, backend, vec![rust], cx).await;
    let mut view = screen.window(cx);
    assert!(!view.has("picture-Rust"));

    view.press("add-program");
    view.press("browse");

    screen.see(cx, |view| view.has("picture-Rust")).await;
}

#[gpui::test]
async fn steam_games_are_listed_with_the_icon_steam_has(cx: &mut TestAppContext) {
    let steam_game = |app_id, name: &str| SteamGame {
        app_id,
        name: name.into(),
        install_dir: PathBuf::new(),
        manifest_path: PathBuf::new(),
    };
    let mut running = program("Portal", None);
    running.steam_app_id = Some(400);
    let found = FoundGames {
        running: vec![running],
        steam: vec![
            steam_game(400, "Portal"),
            steam_game(730, "Counter-Strike 2"),
            steam_game(440, "Team Fortress 2"),
        ],
        steam_icons: BTreeMap::from([(400, STEAM_ICON.to_vec()), (730, STEAM_ICON.to_vec())]),
        ..FoundGames::default()
    };
    let system = System {
        find_games: Arc::new(move || found.clone()),
        ..system()
    };
    let screen = open_with(system, FakeBackend::default(), Vec::new(), cx).await;

    screen.window(cx).press("add-game");

    let mut view = screen.see(cx, |view| view.has("steam-730")).await;
    assert!(view.has("picture-Counter-Strike 2"));
    assert!(view.has("picture-Portal"));
    assert!(!view.has("picture-Team Fortress 2"));
}

#[gpui::test]
async fn the_picture_of_a_removed_game_is_deleted_unless_another_game_needs_it(
    cx: &mut TestAppContext,
) {
    let computer = Computer::with(&[("Rust.exe", 5), ("Launcher.exe", 6)]);
    let games = [
        game("Rust", &["Rust.exe"], None),
        game("Doom", &["Launcher.exe"], None),
        game("Quake", &["Launcher.exe"], None),
    ];
    let screen = open_with(
        computer.system(),
        FakeBackend::default(),
        games.to_vec(),
        cx,
    )
    .await;
    let last = games[2].id;
    screen.until(cx, |model| width(model, last).is_some()).await;

    for game in &games[..2] {
        screen
            .model
            .update(cx, |model, cx| model.remove(game.id, cx))
            .await
            .unwrap();
    }

    assert_eq!(kept(&screen).load("Rust.exe"), None);
    assert_eq!(kept(&screen).load("Launcher.exe"), Some(icon(6)));
}

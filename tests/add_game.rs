//! Adding a game: choosing it from what was found, and checking it.

mod support;

use std::{
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
};

use futures::FutureExt as _;
use gpui::{TestAppContext, px};
use stretchedx_lib::{
    app::FoundGames,
    domain::{BackendCapabilities, Display, GameProfile, ScalingMode},
    error::AppError,
    integrations::steam::SteamGame,
    programs::Program,
    ui::model::System,
};
use support::{
    FakeBackend, display, gamescope, profile,
    screen::{Node, Screen, View, open_with},
    size, system,
};
use uuid::Uuid;

const SEARCH: &str = "Search running programs and installed games";

/// What there is to find on this computer, and what someone picks when asked for a file.
#[derive(Clone)]
struct Computer {
    found: Arc<Mutex<FoundGames>>,
    picked: Arc<Mutex<Result<Option<Program>, AppError>>>,
    /// The Steam game in whose folder the picker started, each time.
    asked: Arc<Mutex<Vec<Option<u32>>>>,
    /// The program that is found in a Steam game's folder.
    installed: Arc<Mutex<Option<String>>>,
}

impl Computer {
    fn new(running: Vec<Program>) -> Self {
        let steam = vec![SteamGame {
            app_id: 730,
            name: "Counter-Strike 2".into(),
            install_dir: PathBuf::from("D:\\Steam\\steamapps\\common\\Counter-Strike 2"),
            manifest_path: PathBuf::new(),
        }];
        Self {
            found: Arc::new(Mutex::new(FoundGames {
                running,
                steam,
                ..FoundGames::default()
            })),
            picked: Arc::new(Mutex::new(Ok(None))),
            asked: Arc::default(),
            installed: Arc::default(),
        }
    }

    fn runs(&self, running: Vec<Program>) {
        self.found.lock().unwrap().running = running;
    }

    fn picks(&self, program: Program) {
        *self.picked.lock().unwrap() = Ok(Some(program));
    }

    fn system(&self) -> System {
        let found = self.found.clone();
        let installed = self.installed.clone();
        let (picked, asked) = (self.picked.clone(), self.asked.clone());
        System {
            find_games: Arc::new(move || found.lock().unwrap().clone()),
            find_program: Arc::new(move |_| installed.lock().unwrap().clone()),
            choose_program: Some(Rc::new(move |_, steam_app_id| {
                asked.lock().unwrap().push(steam_app_id);
                let answer = picked.lock().unwrap().clone();
                async move { answer }.boxed()
            })),
            ..system()
        }
    }
}

fn program(name: &str, executable: &str, steam_app_id: Option<u32>) -> Program {
    Program {
        picked_path: None,
        name: name.into(),
        executable_name: executable.into(),
        icon: None,
        steam_app_id,
    }
}

fn diablo() -> Program {
    program("Diablo IV", "Diablo IV.exe", None)
}

fn discord() -> Program {
    program("Discord", "Discord.exe", None)
}

fn counter_strike() -> Program {
    program("Counter-Strike 2", "cs2.exe", Some(730))
}

fn monitor() -> Display {
    let sizes = [(2560, 1440), (2304, 1440), (1920, 1440), (1920, 1080)];
    display("display-1", "Gigabyte FO27Q2", &sizes)
}

/// What the app can do on Windows.
fn backend(displays: Vec<Display>) -> FakeBackend {
    FakeBackend {
        capabilities: Some(BackendCapabilities {
            scaling_fill: false,
            scaling_integer: false,
            launch_wrapping: false,
            ..BackendCapabilities::all()
        }),
        ..FakeBackend::with_displays(displays)
    }
}

/// Two programs run, and nothing was added yet.
async fn first_start(cx: &mut TestAppContext) -> (Computer, Screen) {
    let computer = Computer::new(vec![diablo(), discord()]);
    let screen = open_with(computer.system(), backend(vec![monitor()]), Vec::new(), cx).await;
    (computer, screen)
}

/// Presses `Add game` and waits for the games.
async fn add_game(screen: &Screen, cx: &mut TestAppContext) -> View {
    let mut view = screen.window(cx);
    view.cx.update(|window, _| window.activate_window());
    view.press("add-game");
    screen
        .see(cx, |view| {
            view.has("steam-730") || view.has("found-cs2.exe")
        })
        .await
}

/// Someone goes to another window, and comes back.
fn leave_and_return(view: &mut View) {
    view.cx.deactivate_window();
    view.cx.update(|window, _| window.activate_window());
    view.cx.run_until_parked();
}

/// The buttons under a title of the list, as in "Diablo IV | Diablo IV.exe".
fn listed(view: &mut View, title: &str) -> Vec<String> {
    let nodes = view.nodes();
    let rows = nodes.iter().skip_while(|node| node.text != title).skip(1);
    rows.take_while(|node| node.role == "Button" && !node.description.is_empty())
        .map(|node| format!("{} | {}", node.text, node.description))
        .collect()
}

fn node(view: &mut View, text: &str) -> Node {
    let node = view.nodes().into_iter().rfind(|node| node.text == text);
    node.unwrap_or_else(|| panic!("nothing is called {text}"))
}

/// The dialog comes after the page, which has a button of that name too.
fn can_add(view: &mut View) -> bool {
    assert!(view.has("add-checked-game"));
    node(view, "Add game").pressable
}

async fn saved(screen: &Screen, cx: &mut TestAppContext) -> GameProfile {
    screen.see(cx, |view| !view.has("dialog")).await;
    let [game] = screen.on_disk().try_into().unwrap();
    game
}

fn programs(game: &GameProfile) -> Vec<&str> {
    let programs = game.game.executable_matchers.iter();
    programs
        .map(|program| program.executable_name.as_str())
        .collect()
}

#[gpui::test]
async fn the_invitation_opens_the_list_too(cx: &mut TestAppContext) {
    let (_, screen) = first_start(cx).await;
    let mut view = screen.window(cx);
    assert!(!view.says("Discover"));

    view.press("add-first-game");

    assert_eq!(view.the("Dialog"), "Add game");
}

#[gpui::test]
async fn shows_running_programs_and_steam_games_without_a_scan(cx: &mut TestAppContext) {
    let (_, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;

    let running = ["Diablo IV | Diablo IV.exe", "Discord | Discord.exe"];
    assert_eq!(listed(&mut view, "Running now"), running);
    let steam = ["Counter-Strike 2 | Installed with Steam"];
    assert_eq!(listed(&mut view, "Steam"), steam);
}

#[gpui::test]
async fn lists_a_running_steam_game_once(cx: &mut TestAppContext) {
    let (computer, screen) = first_start(cx).await;
    computer.runs(vec![counter_strike()]);
    let mut view = add_game(&screen, cx).await;

    assert_eq!(
        listed(&mut view, "Running now"),
        ["Counter-Strike 2 | cs2.exe"]
    );
    assert!(!view.says_exactly("Steam"));
}

#[gpui::test]
async fn searches_names_and_program_files(cx: &mut TestAppContext) {
    let (_, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;
    // Typing works at once.
    assert_eq!(view.focus(), SEARCH);

    view.cx.simulate_input(" counter ");
    assert!(!view.says("Diablo IV"));
    assert!(view.has("steam-730"));

    view.keys("ctrl-a");
    view.cx.simulate_input("DISCORD.EXE");
    assert_eq!(listed(&mut view, "Running now"), ["Discord | Discord.exe"]);
    assert!(!view.has("steam-730"));

    view.keys("ctrl-a");
    view.cx.simulate_input("zelda");
    assert!(view.says("Nothing matches. Start the game, or browse for its .exe file."));
}

#[gpui::test]
async fn adds_a_running_game_from_any_launcher_in_two_clicks(cx: &mut TestAppContext) {
    let (_, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;

    view.press("found-Diablo IV.exe");
    assert_eq!(view.the("Dialog"), "Check and add");
    assert_eq!(view.value("Name"), "Diablo IV");
    assert!(view.says("Shape on Gigabyte FO27Q2"));
    assert!(node(&mut view, "4:3").on);
    view.press("add-checked-game");

    let game = saved(&screen, cx).await;
    assert_eq!(game.game.name, "Diablo IV");
    assert_eq!(game.game.steam_app_id, None);
    assert_eq!(programs(&game), ["Diablo IV.exe"]);
    assert_eq!(game.target_display_id, "display-1");
    assert_eq!(game.display_settings.game_resolution, size(1920, 1440));
    assert_eq!(game.display_settings.output_resolution, size(2560, 1440));
    assert_eq!(game.display_settings.scaling_mode, ScalingMode::Stretch);
    assert!(game.automation_rules.apply_on_process_start);
    assert!(game.automation_rules.restore_on_final_process_exit);
    assert!(game.enabled);
    // Its page is open.
    assert_eq!(screen.window(cx).the("Heading"), "Diablo IV");
}

#[gpui::test]
async fn saves_the_name_shape_and_switches_the_user_chose(cx: &mut TestAppContext) {
    let (_, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;
    view.press("found-Diablo IV.exe");
    assert_eq!(view.focus(), "Name");

    view.keys("ctrl-a backspace");
    assert!(!can_add(&mut view));
    view.cx.simulate_input(" Diablo ");
    view.press("new-shape-Native");
    view.press("new-restore-on-close");
    view.press("add-checked-game");

    let game = saved(&screen, cx).await;
    assert_eq!(game.game.name, "Diablo");
    assert_eq!(game.display_settings.game_resolution, size(2560, 1440));
    assert!(game.automation_rules.apply_on_process_start);
    assert!(!game.automation_rules.restore_on_final_process_exit);
}

#[gpui::test]
async fn uses_the_main_monitor(cx: &mut TestAppContext) {
    let computer = Computer::new(vec![diablo()]);
    let side = display("display-2", "Side", &[(1920, 1080), (1440, 1080)]);
    let backend = backend(vec![side, monitor()]);
    let screen = open_with(computer.system(), backend, Vec::new(), cx).await;
    let mut view = add_game(&screen, cx).await;

    view.press("found-Diablo IV.exe");
    assert!(view.says("Shape on Gigabyte FO27Q2"));
    view.press("add-checked-game");

    let game = saved(&screen, cx).await;
    assert_eq!(game.target_display_id, "display-1");
    assert_eq!(game.display_settings.output_resolution, size(2560, 1440));
}

#[gpui::test]
async fn fills_in_the_program_of_an_installed_steam_game(cx: &mut TestAppContext) {
    let (computer, screen) = first_start(cx).await;
    *computer.installed.lock().unwrap() = Some("cs2.exe".into());
    let mut view = add_game(&screen, cx).await;

    view.press("steam-730");
    let mut view = screen.see(cx, |view| view.says_exactly("cs2.exe")).await;
    assert!(can_add(&mut view));
    view.press("add-checked-game");

    let game = saved(&screen, cx).await;
    assert_eq!(game.game.steam_app_id, Some(730));
    assert_eq!(programs(&game), ["cs2.exe"]);
}

#[gpui::test]
async fn asks_for_the_program_of_a_steam_game_that_is_not_running_in_that_games_folder(
    cx: &mut TestAppContext,
) {
    const HINT: &str = "Choose its .exe, or start the game and come back here.";
    let (computer, screen) = first_start(cx).await;
    computer.picks(program("cs2", "cs2.exe", Some(730)));
    let mut view = add_game(&screen, cx).await;

    view.press("steam-730");
    assert!(!can_add(&mut view));
    assert!(view.says(HINT));
    view.press("browse");

    assert!(view.says_exactly("cs2.exe"));
    assert!(!view.says(HINT));
    assert_eq!(*computer.asked.lock().unwrap(), [Some(730)]);
    view.press("add-checked-game");
    let game = saved(&screen, cx).await;
    assert_eq!(game.game.name, "Counter-Strike 2");
    assert_eq!(game.game.steam_app_id, Some(730));
    assert_eq!(programs(&game), ["cs2.exe"]);
}

#[gpui::test]
async fn fills_in_the_program_once_the_user_starts_the_steam_game_and_comes_back(
    cx: &mut TestAppContext,
) {
    let (computer, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;
    view.press("steam-730");

    computer.runs(vec![counter_strike(), discord()]);
    leave_and_return(&mut view);

    let mut view = screen.see(cx, |view| view.says_exactly("cs2.exe")).await;
    assert!(!view.says_exactly("Discord.exe"));
    assert!(can_add(&mut view));
}

#[gpui::test]
async fn shows_a_game_that_was_started_after_the_list_opened(cx: &mut TestAppContext) {
    let (computer, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;
    assert!(!view.has("found-ACMirage.exe"));

    computer.runs(vec![program(
        "Assassin’s Creed Mirage",
        "ACMirage.exe",
        None,
    )]);
    leave_and_return(&mut view);
    // What was found before stays until there is something new.
    assert!(view.has("steam-730"));

    screen.see(cx, |view| view.has("found-ACMirage.exe")).await;
}

#[gpui::test]
async fn adds_a_program_that_is_not_listed_by_browsing_for_it(cx: &mut TestAppContext) {
    let (computer, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;

    // Someone closes the file picker again.
    view.press("browse-for-game");
    assert_eq!(view.the("Dialog"), "Add game");

    computer.picks(program("Tetris", "tetris.exe", None));
    view.press("browse-for-game");

    assert_eq!(view.value("Name"), "Tetris");
    assert!(view.says_exactly("tetris.exe"));
    assert_eq!(*computer.asked.lock().unwrap(), [None, None]);
}

#[gpui::test]
async fn opens_a_game_that_was_already_added_instead_of_adding_it_twice(cx: &mut TestAppContext) {
    let computer = Computer::new(vec![program("Rust", "RUSTCLIENT.exe", None), diablo()]);
    let named = |name: &str, executable| {
        let mut game = profile(Uuid::new_v4(), executable);
        game.game.name = name.into();
        game.game.steam_app_id = None;
        game
    };
    let games = vec![
        named("Apex Legends", "r5apex.exe"),
        named("Rust", "RustClient.exe"),
    ];
    let screen = open_with(
        computer.system(),
        backend(vec![monitor()]),
        games.clone(),
        cx,
    )
    .await;
    let mut view = add_game(&screen, cx).await;

    let running = ["Rust | RUSTCLIENT.exe, added", "Diablo IV | Diablo IV.exe"];
    assert_eq!(listed(&mut view, "Running now"), running);
    view.press("found-RUSTCLIENT.exe");

    assert!(!view.has("dialog"));
    assert_eq!(view.the("Heading"), "Rust");
    assert_eq!(screen.on_disk(), games);
}

#[gpui::test]
async fn warns_that_the_screen_changes_at_once_when_the_game_is_already_running(
    cx: &mut TestAppContext,
) {
    const WARNING: &str = "Diablo IV is running, so your screen changes as soon as you add it.";
    let computer = Computer::new(vec![diablo()]);
    let mut source = profile(Uuid::new_v4(), "example.exe");
    source.display_settings.refresh_rate_millihertz = Some(144_000);
    let screen = open_with(
        computer.system(),
        backend(vec![monitor()]),
        vec![source],
        cx,
    )
    .await;
    screen.watch();
    screen
        .until(cx, |model| {
            model
                .status()
                .is_some_and(|status| !status.automation_paused)
        })
        .await;
    let mut view = add_game(&screen, cx).await;

    view.press("found-Diablo IV.exe");
    view.cx.simulate_resize(gpui::size(px(760.), px(520.)));
    assert!(view.has("copy-settings"));
    assert!(view.says(WARNING));
    let warning = view.place("changes-now").unwrap();
    assert!(warning.bottom() <= view.place("add-checked-game").unwrap().top());

    // Reach the switch below the fold without moving the warning or footer.
    view.keys("shift-tab shift-tab shift-tab shift-tab");
    assert_eq!(view.focus(), "Switch when the game starts");
    assert_eq!(view.place("changes-now"), Some(warning));
    view.keys("space");
    assert!(!view.says(WARNING));
}

#[gpui::test]
async fn does_not_warn_about_a_change_that_waiting_automation_will_not_make(
    cx: &mut TestAppContext,
) {
    // The desktop did not come back after a test, so nothing else switches until it has.
    let computer = Computer::new(vec![diablo()]);
    let rust = profile(Uuid::new_v4(), "RustClient.exe");
    let backend = backend(vec![monitor()]);
    let screen = open_with(computer.system(), backend.clone(), vec![rust], cx).await;
    screen.watch();
    screen.window(cx).press("test");
    screen.see(cx, |view| view.has("end-test")).await;
    backend.fail_restore();
    screen.window(cx).press("end-test");
    screen.see(cx, |view| view.has("keep-test")).await;
    screen.window(cx).press("keep-test");
    screen.see(cx, |view| !view.has("dialog")).await;
    assert!(
        screen
            .model
            .read_with(cx, |model, _| model.status().unwrap().automation_paused)
    );
    let mut view = add_game(&screen, cx).await;

    view.press("found-Diablo IV.exe");

    assert!(!view.says("so your screen changes as soon as"));
}

#[gpui::test]
async fn accepts_several_programs_however_their_names_are_typed(cx: &mut TestAppContext) {
    let (_, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;
    view.press("found-Diablo IV.exe");

    view.press("add-program");
    view.cx.simulate_input("\"D:\\Games\\Launcher.exe\"");
    view.keys("enter");
    view.press("add-program");
    view.cx.simulate_input("helper");
    view.press("add-typed-program");
    view.press("add-program");
    view.cx.simulate_input("launcher.EXE");
    view.keys("enter");
    view.press("remove-Diablo IV.exe");
    view.press("add-checked-game");

    assert_eq!(
        programs(&saved(&screen, cx).await),
        ["Launcher.exe", "helper.exe"]
    );
}

#[gpui::test]
async fn goes_back_to_the_list_without_adding_anything(cx: &mut TestAppContext) {
    let (_, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;
    view.press("found-Diablo IV.exe");

    view.press("back-to-list");

    assert_eq!(view.the("Dialog"), "Add game");
    assert!(view.has("found-Discord.exe"));
    assert_eq!(view.focus(), SEARCH);
    assert_eq!(screen.on_disk(), []);
}

#[gpui::test]
async fn keeps_what_the_user_entered_when_saving_fails(cx: &mut TestAppContext) {
    let (_, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;
    view.press("found-Diablo IV.exe");
    view.cx.simulate_input("!");
    // A folder in its place can be neither read nor replaced.
    let file = screen.folder.path().join("profiles.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("in the way")).unwrap();

    view.keys("enter");

    let mut view = screen.see(cx, |view| view.has("dismiss-problem")).await;
    assert!(!view.the("Alert").is_empty());
    assert_eq!(view.value("Name"), "Diablo IV!");
    assert!(can_add(&mut view));
}

#[gpui::test]
async fn still_lists_running_programs_when_steam_cannot_be_read(cx: &mut TestAppContext) {
    let (computer, screen) = first_start(cx).await;
    *computer.found.lock().unwrap() = FoundGames {
        running: vec![counter_strike()],
        errors: vec![AppError::validation("invalid_steam_vdf", "line 3")],
        ..FoundGames::default()
    };
    let mut view = add_game(&screen, cx).await;

    assert!(view.says("Stretched X couldn’t read Steam’s list of games."));
    assert_eq!(
        listed(&mut view, "Running now"),
        ["Counter-Strike 2 | cs2.exe"]
    );
}

#[gpui::test]
async fn reports_a_file_picker_that_does_not_open(cx: &mut TestAppContext) {
    let (computer, screen) = first_start(cx).await;
    *computer.picked.lock().unwrap() = Err(AppError::backend(
        "program_picker_failed",
        "It broke.",
        None,
    ));
    let mut view = add_game(&screen, cx).await;

    view.press("browse-for-game");

    assert_eq!(view.the("Dialog"), "Add game");
    let (problem, dialog) = (
        view.place("problem").unwrap(),
        view.place("dialog").unwrap(),
    );
    assert!(view.the("Alert").contains("It broke."));
    assert!(dialog.contains(&problem.origin) && dialog.contains(&problem.bottom_right()));

    view.press("found-Diablo IV.exe");
    assert!(!view.has("problem"));
}

#[gpui::test]
async fn cannot_add_a_game_without_a_monitor(cx: &mut TestAppContext) {
    let computer = Computer::new(vec![diablo()]);
    let screen = open_with(computer.system(), backend(Vec::new()), Vec::new(), cx).await;
    let mut view = add_game(&screen, cx).await;

    view.press("found-Diablo IV.exe");

    assert!(view.says("Connect a monitor before adding a game."));
    assert!(!can_add(&mut view));
    view.keys("enter");
    assert_eq!(screen.on_disk(), []);
}

#[gpui::test]
async fn only_offers_steam_games_where_programs_cannot_be_watched(cx: &mut TestAppContext) {
    let computer = Computer::new(Vec::new());
    let system = System {
        choose_program: None,
        ..computer.system()
    };
    let screen = open_with(system, gamescope(vec![monitor()]), Vec::new(), cx).await;
    let mut view = add_game(&screen, cx).await;
    assert_eq!(view.focus(), "Search installed games");
    assert!(view.has("browse-for-game"));

    view.cx.simulate_input("zelda");
    assert!(view.says("Nothing matches. Check that the game is installed."));
    view.keys("ctrl-a backspace");
    view.press("steam-730");

    assert!(!view.says("Switch when this program starts"));
    assert_eq!(view.all("Switch"), [""; 0]);
    view.press("add-checked-game");
    let game = saved(&screen, cx).await;
    assert_eq!(game.game.steam_app_id, Some(730));
    assert!(!game.enabled);
}

#[gpui::test]
async fn escape_closes_and_the_focus_returns_to_where_it_was(cx: &mut TestAppContext) {
    let (_, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;

    // Escape first ends what is open inside.
    view.press("found-Diablo IV.exe");
    view.press("add-program");
    view.keys("escape");
    assert_eq!(view.the("Dialog"), "Check and add");
    view.keys("escape");

    assert!(!view.has("dialog"));
    assert_eq!(view.focus(), "Add game");
    assert_eq!(screen.on_disk(), []);
}

#[gpui::test]
async fn tab_stays_inside(cx: &mut TestAppContext) {
    let (_, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;

    let mut seen = Vec::new();
    for _ in 0..7 {
        seen.push(view.focus());
        view.keys("tab");
    }
    let round = [
        SEARCH,
        "Diablo IV",
        "Discord",
        "Counter-Strike 2",
        "Cancel",
        "Browse for its .exe",
        SEARCH,
    ];
    assert_eq!(seen, round);

    view.keys("shift-tab shift-tab");
    assert_eq!(view.focus(), "Browse for its .exe");
    // The arrow keys go through the games.
    view.keys("tab down down up");
    assert_eq!(view.focus(), "Diablo IV");
}

#[gpui::test]
async fn nothing_moves_while_someone_searches_or_goes_on(cx: &mut TestAppContext) {
    let (_, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;
    let (search, dialog) = (view.place(SEARCH), view.place("dialog"));

    view.cx.simulate_input("zelda");
    assert_eq!((view.place(SEARCH), view.place("dialog")), (search, dialog));

    view.keys("ctrl-a backspace");
    view.press("steam-730");
    assert_eq!(view.place("dialog"), dialog);
    let shape = view.place("new-shape-Native");
    view.cx.simulate_input("x");
    view.press("Program name");
    view.cx.simulate_input("cs2");
    view.keys("enter");
    assert_eq!(view.place("new-shape-Native"), shape);
}

#[gpui::test]
async fn both_steps_fit_in_the_smallest_window(cx: &mut TestAppContext) {
    let (_, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;
    view.cx.simulate_resize(gpui::size(px(760.), px(520.)));

    let fits = |view: &mut View, buttons: [&'static str; 2]| {
        let dialog = view.place("dialog").unwrap();
        assert!(dialog.top() > px(40.), "{dialog:?}");
        assert!(dialog.bottom() < px(520.), "{dialog:?}");
        for button in buttons {
            let button = view.place(button).unwrap();
            assert!(button.bottom() < dialog.bottom(), "{button:?} {dialog:?}");
            assert!(button.right() < dialog.right(), "{button:?} {dialog:?}");
        }
    };
    fits(&mut view, ["cancel", "browse-for-game"]);
    view.press("found-Diablo IV.exe");
    fits(&mut view, ["back-to-list", "add-checked-game"]);
}

#[gpui::test]
async fn the_dialog_leaves_the_title_bar_free(cx: &mut TestAppContext) {
    let computer = Computer::new(vec![diablo()]);
    let rust = profile(Uuid::new_v4(), "RustClient.exe");
    let screen = open_with(computer.system(), backend(vec![monitor()]), vec![rust], cx).await;
    screen.watch();
    screen.programs.start("RustClient.exe");
    screen.see(cx, |view| view.has("restore")).await;
    let mut view = add_game(&screen, cx).await;

    view.press("restore");

    let mut view = screen.see(cx, |view| !view.has("restore")).await;
    assert!(view.has("dialog"));
    // Settings take its place.
    view.keys("ctrl-,");
    assert!(!view.has("dialog"));
    assert_eq!(view.the("Heading"), "Settings");
}

#[gpui::test]
async fn adding_twice_adds_once(cx: &mut TestAppContext) {
    let (_, screen) = first_start(cx).await;
    let mut view = add_game(&screen, cx).await;
    view.press("found-Diablo IV.exe");

    view.cx.update(|window, cx| {
        for _ in 0..2 {
            for (stroke, up) in [("enter", false), ("enter", true)] {
                let keystroke = gpui::Keystroke::parse(stroke).unwrap();
                let event = if up {
                    gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke })
                } else {
                    gpui::PlatformInput::KeyDown(gpui::KeyDownEvent {
                        keystroke,
                        is_held: false,
                        prefer_character_input: false,
                    })
                };
                window.dispatch_event(event, cx);
            }
        }
    });

    assert_eq!(programs(&saved(&screen, cx).await), ["Diablo IV.exe"]);
}

#[gpui::test]
async fn a_new_game_can_borrow_another_games_display_settings(cx: &mut TestAppContext) {
    let computer = Computer::new(vec![diablo()]);
    let mut source = profile(Uuid::new_v4(), "example.exe");
    source.display_settings.game_resolution = size(2304, 1440);
    source.display_settings.refresh_rate_millihertz = Some(144_000);
    let screen = open_with(
        computer.system(),
        backend(vec![monitor()]),
        vec![source.clone()],
        cx,
    )
    .await;
    let mut view = add_game(&screen, cx).await;
    view.press("found-Diablo IV.exe");
    view.press("new-shape-Native");
    view.press("copy-settings");
    assert_eq!(
        view.all("ListBoxOption"),
        ["Choose a shape", "Example Game"]
    );
    view.press("copy-settings-1");
    assert!(!view.has("new-shape-Native"));
    assert!(view.says("2304 × 1440 · 144 Hz · Gigabyte FO27Q2"));
    view.press("copy-settings");
    view.press("copy-settings-0");
    assert!(node(&mut view, "Native").on);
    view.press("copy-settings");
    view.press("copy-settings-1");
    view.press("new-switch-on-start");
    view.press("add-checked-game");
    screen.see(cx, |view| !view.has("dialog")).await;
    let games = screen.on_disk();
    assert_eq!(games.len(), 2);
    let game = games.iter().find(|g| g.id != source.id).unwrap();
    assert_eq!(programs(game), ["Diablo IV.exe"]);
    assert_eq!(game.game.name, "Diablo IV");
    assert!(!game.automation_rules.apply_on_process_start);
    assert_eq!(game.display_settings, source.display_settings);
}

#[gpui::test]
async fn adding_a_running_game_during_a_pause_does_not_warn_of_an_immediate_change(
    cx: &mut TestAppContext,
) {
    let (_, screen) = first_start(cx).await;
    screen.watch();
    screen.model.update(cx, |model, cx| {
        model.set_pause(Some(stretchedx_lib::settings::PauseChoice::Indefinite), cx)
    });
    screen
        .until(cx, |model| model.status().unwrap().user_pause.is_some())
        .await;
    let mut view = add_game(&screen, cx).await;
    view.press("found-Diablo IV.exe");
    assert!(!view.has("changes-now"));
}

#[gpui::test]
async fn choosing_a_standalone_program_keeps_the_path_separate_from_the_watched_name(
    cx: &mut TestAppContext,
) {
    let computer = Computer::new(vec![]);
    let screen = open_with(computer.system(), gamescope(vec![monitor()]), vec![], cx).await;
    let mut view = add_game(&screen, cx).await;
    let path = std::env::temp_dir().join("My Games").join("example");
    let mut target = program("Example", "example", None);
    target.picked_path = Some(path.clone());
    computer.picks(target);
    view.press("browse-for-game");
    view.press("add-checked-game");
    let game = saved(&screen, cx).await.game;
    assert_eq!(game.launch.unwrap().path, path);
    assert_eq!(game.executable_matchers[0].executable_name, "example");
    assert_eq!(game.steam_app_id, None);
}

#[gpui::test]
async fn two_steam_games_sharing_a_program_need_distinct_matchers(cx: &mut TestAppContext) {
    let computer = Computer::new(vec![program("Second", "SHARED.exe", Some(42))]);
    let mut first = profile(Uuid::new_v4(), "shared.exe");
    first.game.name = "First".into();
    let screen = open_with(computer.system(), backend(vec![monitor()]), vec![first], cx).await;
    let mut view = add_game(&screen, cx).await;
    view.press("found-SHARED.exe");
    assert_eq!(view.value("Name"), "Second");
    assert!(view.says("“First” also uses SHARED.exe"));
    assert!(!can_add(&mut view));
    view.press("add-checked-game");
    assert_eq!(screen.on_disk().len(), 1);
    view.press("remove-SHARED.exe");
    view.cx.simulate_input("second");
    view.keys("enter");
    assert!(!view.says("also uses"));
    assert!(can_add(&mut view));
    view.press("add-checked-game");
    screen.see(cx, |v| !v.has("dialog")).await;
    assert_eq!(programs(&screen.on_disk()[1]), ["second.exe"]);
}

#[gpui::test]
async fn a_running_steam_game_cannot_open_an_unrelated_manual_profile(cx: &mut TestAppContext) {
    let computer = Computer::new(vec![program("Second", "shared.exe", Some(730))]);
    let mut first = profile(Uuid::new_v4(), "shared.exe");
    first.game.steam_app_id = None;
    first.game.name = "Manual game".into();
    let screen = open_with(computer.system(), backend(vec![monitor()]), vec![first], cx).await;
    screen.window(cx).press("add-game");
    let mut view = screen.see(cx, |view| view.has("found-shared.exe")).await;
    view.press("found-shared.exe");
    assert!(view.says("“Manual game” also uses shared.exe"));
    assert!(!can_add(&mut view));
}

#[gpui::test]
async fn keyboard_selection_keeps_the_launcher_when_correcting_a_conflict(cx: &mut TestAppContext) {
    use stretchedx_lib::integrations::launchers::{InstalledGame, Launcher, Target};
    let computer = Computer::new(vec![]);
    let target = Target::new(Launcher::Epic, "ns:item:game").unwrap();
    computer
        .found
        .lock()
        .unwrap()
        .installed
        .push(InstalledGame {
            name: "Summer".into(),
            program: Some("SHARED.exe".into()),
            directory: Some("unused".into()),
            target: target.clone(),
        });
    let mut first = profile(Uuid::new_v4(), "shared.exe");
    first.game.name = "First".into();
    let screen = open_with(computer.system(), backend(vec![monitor()]), vec![first], cx).await;
    let mut view = add_game(&screen, cx).await;
    view.cx.simulate_input("epic");
    assert_eq!(
        listed(&mut view, "Other launchers"),
        ["Summer | Epic Games"]
    );
    view.keys("down enter");
    assert_eq!(view.value("Name"), "Summer");
    assert!(!can_add(&mut view));
    assert!(view.says("“First” also uses SHARED.exe"));
    view.press("remove-SHARED.exe");
    view.cx.simulate_input("summer");
    view.keys("enter");
    view.press("add-checked-game");
    screen.see(cx, |v| !v.has("dialog")).await;
    let profiles = screen.on_disk();
    let game = profiles.iter().find(|p| p.game.name == "Summer").unwrap();
    assert_eq!(programs(game), ["summer.exe"]);
    assert_eq!(game.game.launcher.as_deref(), Some(&target));
    assert!(game.game.launch.is_none());
}

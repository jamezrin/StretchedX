//! The list of games, and the page of the one that is chosen.

mod support;

use std::sync::{Arc, Mutex};

use futures::FutureExt as _;
use gpui::{Pixels, TestAppContext, px, size as area};
use stretchedx_lib::{
    domain::{BackendCapabilities, Display, GameProfile, GpuVendor, Resolution, ScalingMode},
    error::AppError,
    programs::Program,
    ui::model::{Command, System},
};
use support::{
    FakeBackend, display, profile,
    screen::{Screen, View, open, open_with},
    size,
};
use uuid::Uuid;

/// A 1440p monitor with a 4:3 and a 16:10 size, and one small 4:3 size more.
fn main_monitor() -> Display {
    let sizes = [
        (2560, 1440),
        (2304, 1440),
        (1920, 1440),
        (1920, 1080),
        (1280, 960),
    ];
    display("display-1", "LG UltraGear", &sizes)
}

/// The main monitor on a graphics card whose driver Stretched X can add sizes to.
fn helped_by(vendor: GpuVendor) -> Display {
    Display {
        size_driver: Some(vendor),
        ..main_monitor()
    }
}

fn side_monitor() -> Display {
    display("display-2", "Dell U2422H", &[(1920, 1080), (1440, 1080)])
}

/// What the app can do on Windows.
fn windows() -> BackendCapabilities {
    BackendCapabilities {
        scaling_fill: false,
        scaling_integer: false,
        launch_wrapping: false,
        ..BackendCapabilities::all()
    }
}

fn backend(displays: Vec<Display>) -> FakeBackend {
    FakeBackend {
        capabilities: Some(windows()),
        ..FakeBackend::with_displays(displays)
    }
}

/// A game in 4:3 on the main monitor.
fn game(name: &str) -> GameProfile {
    let mut game = profile(Uuid::new_v4(), "game.exe");
    game.game.name = name.into();
    game.display_settings.refresh_rate_millihertz = Some(144_000);
    game
}

fn native_game(name: &str) -> GameProfile {
    let mut game = game(name);
    game.display_settings.game_resolution = size(2560, 1440);
    game.display_settings.scaling_mode = ScalingMode::Native;
    game
}

/// What the only game is saved as.
async fn saved(screen: &Screen, cx: &mut TestAppContext) -> GameProfile {
    cx.run_until_parked();
    screen.until(cx, |model| !model.saving()).await;
    let [game] = screen.on_disk().try_into().unwrap();
    game
}

fn sizes(game: &GameProfile) -> [Resolution; 2] {
    let settings = &game.display_settings;
    [settings.game_resolution, settings.output_resolution]
}

/// The choices about the picture that are pressed, such as 4:3 and Stretch.
fn chosen(view: &mut View) -> Vec<String> {
    let mut chosen = pressed(view);
    chosen.retain(|choice| !choice.starts_with("While "));
    chosen
}

fn pressed(view: &mut View) -> Vec<String> {
    let nodes = view.nodes().into_iter();
    nodes
        .filter(|node| node.role == "Button" && node.on)
        .map(|node| node.text)
        .collect()
}

fn usable(view: &mut View, text: &str) -> bool {
    let nodes = view.nodes();
    let node = nodes.iter().find(|node| node.text == text);
    node.unwrap_or_else(|| panic!("nothing is called {text}"))
        .pressable
}

#[gpui::test]
async fn choosing_a_shape_changes_the_picture_the_words_and_the_file(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![native_game("Rust")], cx).await;
    let mut view = screen.window(cx);
    assert!(view.says("2560 × 1440, the same as your monitor"));

    view.press("shape-4:3");

    assert_eq!(chosen(&mut view), ["4:3", "Stretch"]);
    assert!(view.says("1920 × 1440, stretched to fill 2560 × 1440"));
    assert!(view.says("Everything looks 1.33× wider"));
    let game = saved(&screen, cx).await;
    assert_eq!(sizes(&game), [size(1920, 1440), size(2560, 1440)]);
    assert_eq!(game.display_settings.scaling_mode, ScalingMode::Stretch);

    view.press("shape-Native");
    assert_eq!(
        sizes(&saved(&screen, cx).await),
        [size(2560, 1440), size(2560, 1440)]
    );
}

#[gpui::test]
async fn only_shapes_that_the_monitor_can_show_are_offered(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);

    let shapes = ["Native", "16:9", "16:10", "1.45:1", "4:3", "5:4", "Custom"];
    let offered = shapes.map(|shape| view.says_exactly(shape));

    assert_eq!(offered, [true, false, true, true, true, true, true]);
}

#[gpui::test]
async fn choosing_custom_changes_nothing_by_itself(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let before = screen.on_disk();
    let mut view = screen.window(cx);
    assert!(!view.has("game-size"));

    view.press("shape-Custom");

    assert_eq!(chosen(&mut view), ["Custom", "Stretch"]);
    assert!(view.has("game-size") && view.has("screen-size"));
    saved(&screen, cx).await;
    assert_eq!(screen.on_disk(), before);

    view.press("shape-4:3");
    assert!(!view.has("game-size") && !view.has("screen-size"));
}

#[gpui::test]
async fn sizes_can_be_chosen_one_by_one(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![native_game("Rust")], cx).await;
    let mut view = screen.window(cx);
    view.press("shape-Custom");

    view.press("game-size");
    assert_eq!(
        view.all("ListBoxOption"),
        [
            "1280 × 960",
            "1706 × 1280",
            "1800 × 1440",
            "1920 × 1080",
            "1920 × 1440",
            "2088 × 1440",
            "2240 × 1400",
            "2304 × 1440",
            "2560 × 1440"
        ]
    );
    view.press("game-size-0");
    view.press("screen-size");
    assert_eq!(
        view.all("ListBoxOption"),
        [
            "1280 × 960",
            "1920 × 1080",
            "1920 × 1440",
            "2304 × 1440",
            "2560 × 1440"
        ],
        "a screen only gets what the monitor lists"
    );
    view.press("screen-size-1");

    let game = saved(&screen, cx).await;
    assert_eq!(sizes(&game), [size(1280, 960), size(1920, 1080)]);
    // Windows refuses two sizes without scaling.
    assert_eq!(game.display_settings.scaling_mode, ScalingMode::Stretch);
}

#[gpui::test]
async fn a_game_size_can_be_typed(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    view.press("shape-Custom");

    view.press("Type a game size or shape");
    view.cx.simulate_input("1600x1080");
    view.keys("enter");
    view.press("use-size");

    let saved_game = saved(&screen, cx).await;
    assert_eq!(sizes(&saved_game), [size(1600, 1080), size(2560, 1440)]);
    assert_eq!(view.value("Game size"), "1600 × 1080");
    assert_eq!(view.value("Type a game size or shape"), "");
    // Once agreed to, the page has nothing more to say about it.
    assert!(!view.says("doesn’t list"));
    assert_eq!(view.focus(), "Type a game size or shape");

    // A size that makes up a shape does not take the field away from under the cursor.
    view.cx.simulate_input("1920 1440");
    view.keys("enter");
    assert!(view.all("AlertDialog").is_empty());
    assert_eq!(view.value("Game size"), "1920 × 1440");
    assert_eq!(view.focus(), "Type a game size or shape");
}

#[gpui::test]
async fn a_shape_can_be_typed(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    view.press("shape-Custom");
    view.press("Type a game size or shape");

    view.cx.simulate_input("1.5:1");
    view.keys("enter");

    assert_eq!(view.the("AlertDialog"), "Use 2160 × 1440?");
    view.press("use-size");
    let game = saved(&screen, cx).await;
    assert_eq!(sizes(&game), [size(2160, 1440), size(2560, 1440)]);
}

#[gpui::test]
async fn a_size_that_may_not_work_has_to_be_agreed_to(cx: &mut TestAppContext) {
    let monitor = helped_by(GpuVendor::Nvidia);
    let screen = open(backend(vec![monitor]), vec![game("Rust")], cx).await;
    let before = screen.on_disk();
    let mut view = screen.window(cx);

    view.press("shape-1.45:1");
    assert_eq!(view.the("AlertDialog"), "Use 2088 × 1440?");
    assert!(view.says("LG UltraGear doesn’t list this size"));
    assert!(view.says("adds it to your NVIDIA driver"));
    assert_eq!(view.focus(), "Cancel");
    view.keys("escape");
    assert!(view.all("AlertDialog").is_empty());
    view.press("shape-1.45:1");
    view.press("cancel-size");
    assert_eq!(chosen(&mut view), ["4:3", "Stretch"]);
    saved(&screen, cx).await;
    assert_eq!(screen.on_disk(), before);

    view.press("shape-1.45:1");
    view.press("use-size");
    assert_eq!(chosen(&mut view), ["1.45:1", "Stretch"]);
    let game = saved(&screen, cx).await;
    assert_eq!(sizes(&game), [size(2088, 1440), size(2560, 1440)]);

    // Neither the same size again nor one that the monitor lists has to be agreed to.
    for shape in ["shape-1.45:1", "shape-4:3"] {
        view.press(shape);
        assert!(view.all("AlertDialog").is_empty());
    }
}

#[gpui::test]
async fn a_size_that_may_not_work_can_be_tested_at_once(cx: &mut TestAppContext) {
    let backend = backend(vec![helped_by(GpuVendor::Amd)]);
    let screen = open(backend.clone(), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);

    view.press("shape-1.45:1");
    assert!(view.says("experimental on AMD"));
    view.press("test-size");

    let mut view = screen.see(cx, |view| view.has("end-test")).await;
    assert!(view.says("seconds"));
    let asked = backend.applied.lock().unwrap().clone();
    let asked: Vec<Resolution> = asked.iter().map(|asked| asked.game_resolution).collect();
    assert_eq!(asked, [size(2088, 1440)]);
    assert_eq!(sizes(&saved(&screen, cx).await)[0], size(2088, 1440));
}

#[gpui::test]
async fn a_warning_says_when_no_driver_can_help(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);

    view.press("shape-1.45:1");

    assert!(view.says("can’t add sizes to this graphics driver"));
}

#[gpui::test]
async fn another_monitor_may_not_know_the_size_either(cx: &mut TestAppContext) {
    let mut known = main_monitor();
    let mut mode = known.available_modes[0];
    mode.resolution = size(2088, 1440);
    known.available_modes.push(mode);
    let mut stretched = game("Rust");
    stretched.display_settings.game_resolution = size(2088, 1440);
    let screen = open(backend(vec![known, side_monitor()]), vec![stretched], cx).await;
    let mut view = screen.window(cx);

    view.press("monitor");
    view.press("monitor-1");
    assert_eq!(view.the("AlertDialog"), "Use 1566 × 1080?");
    assert!(view.says("Dell U2422H doesn’t list this size"));
    view.press("cancel-size");
    assert_eq!(view.value("Monitor"), "LG UltraGear");
    assert_eq!(saved(&screen, cx).await.target_display_id, "display-1");

    view.press("monitor");
    view.press("monitor-1");
    view.press("use-size");
    let game = saved(&screen, cx).await;
    assert_eq!(game.target_display_id, "display-2");
    assert_eq!(sizes(&game), [size(1566, 1080), size(1920, 1080)]);
}

#[gpui::test]
async fn a_typed_size_counts_without_enter(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![native_game("Rust")], cx).await;
    let mut view = screen.window(cx);
    view.cx.update(|window, _| window.activate_window());
    view.press("shape-Custom");
    view.press("Type a game size or shape");
    view.cx.simulate_input("1920x1440");

    view.press("shape-Custom");

    let game = saved(&screen, cx).await;
    assert_eq!(game.display_settings.game_resolution, size(1920, 1440));
}

#[gpui::test]
async fn a_size_that_makes_no_sense_is_explained_and_not_saved(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let before = screen.on_disk();
    let mut view = screen.window(cx);
    view.press("shape-Custom");
    let below = view.place("scaling-Fit");
    view.press("Type a game size or shape");

    view.cx.simulate_input("1600");
    view.keys("enter");
    assert_eq!(
        view.the("Alert"),
        "Type a size such as 1600 × 1080, or a shape such as 1.45:1."
    );
    assert_eq!(view.value("Type a game size or shape"), "1600");
    assert_eq!(view.place("scaling-Fit"), below);

    // Typing on takes the complaint away.
    view.cx.simulate_input("0x9");
    assert!(view.all("Alert").is_empty());
    view.keys("enter");
    assert_eq!(
        view.the("Alert"),
        "Type a size from 320 × 200 to 15360 × 8640."
    );

    view.keys("escape");
    assert_eq!(view.value("Type a game size or shape"), "");
    assert!(view.all("Alert").is_empty());
    saved(&screen, cx).await;
    assert_eq!(screen.on_disk(), before);
}

#[gpui::test]
async fn custom_sizes_of_one_game_stay_out_of_the_next(cx: &mut TestAppContext) {
    let games = vec![game("Rust"), game("Apex Legends")];
    let screen = open(backend(vec![main_monitor()]), games, cx).await;
    let mut view = screen.window(cx);
    view.press("shape-Custom");

    view.press("game-1");

    assert_eq!(view.the("Heading"), "Apex Legends");
    assert!(!view.has("game-size"));
}

#[gpui::test]
async fn only_supported_scaling_is_offered(cx: &mut TestAppContext) {
    let offered =
        |view: &mut View| ["Stretch", "Fit", "Fill", "Integer"].map(|mode| view.says_exactly(mode));
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    assert_eq!(offered(&mut view), [true, true, false, false]);

    view.press("scaling-Fit");

    assert_eq!(chosen(&mut view), ["4:3", "Fit"]);
    let game_saved = saved(&screen, cx).await;
    assert_eq!(game_saved.display_settings.scaling_mode, ScalingMode::Fit);
    view.cx.update(|window, _| window.remove_window());

    let everything = FakeBackend::with_displays(vec![main_monitor()]);
    let screen = open(everything, vec![game("Rust")], cx).await;
    assert_eq!(offered(&mut screen.window(cx)), [true; 4]);
}

#[gpui::test]
async fn moving_to_another_monitor_keeps_the_shape(cx: &mut TestAppContext) {
    let displays = vec![main_monitor(), side_monitor()];
    let screen = open(backend(displays), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    assert_eq!(view.value("Monitor"), "LG UltraGear");

    view.press("monitor");
    assert_eq!(view.all("ListBoxOption"), ["LG UltraGear", "Dell U2422H"]);
    view.press("monitor-1");

    assert_eq!(view.value("Monitor"), "Dell U2422H");
    assert_eq!(chosen(&mut view), ["4:3", "Stretch"]);
    let game = saved(&screen, cx).await;
    assert_eq!(game.target_display_id, "display-2");
    assert_eq!(sizes(&game), [size(1440, 1080), size(1920, 1080)]);
}

#[gpui::test]
async fn the_refresh_rate_is_saved(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    assert_eq!(view.value("Refresh rate"), "144 Hz");

    view.press("rate");
    assert_eq!(view.all("ListBoxOption"), ["144 Hz", "System default"]);
    view.press("rate-1");

    let game = saved(&screen, cx).await;
    assert_eq!(game.display_settings.refresh_rate_millihertz, None);
}

#[gpui::test]
async fn an_unplugged_monitor_can_be_replaced(cx: &mut TestAppContext) {
    let gone = "This game’s monitor isn’t connected. Connect it, or choose another one below.";
    let screen = open(backend(vec![side_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    assert!(view.says(gone));
    assert_eq!(view.value("Monitor"), "Choose a monitor");
    assert!(!usable(&mut view, "Test for 15 seconds"));
    assert!(!usable(&mut view, "Preview"));
    // What it is set to is still there to see.
    assert_eq!(chosen(&mut view), ["4:3", "Stretch"]);

    view.press("monitor");
    view.press("monitor-0");

    assert!(!view.says(gone));
    assert!(usable(&mut view, "Test for 15 seconds"));
    let game = saved(&screen, cx).await;
    assert_eq!(game.target_display_id, "display-2");
    assert_eq!(sizes(&game), [size(1440, 1080), size(1920, 1080)]);
}

#[gpui::test]
async fn no_monitor_at_all_does_not_break_the_page(cx: &mut TestAppContext) {
    let backend = backend(Vec::new());
    let screen = open(backend.clone(), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    assert!(view.says("This game’s monitor isn’t connected."));

    for id in ["monitor", "rate", "shape-Custom", "game-size", "test"] {
        view.press(id);
        view.keys("escape");
    }
    assert_eq!(backend.calls(), [""; 0]);

    // Coming back to the window looks again.
    backend.connect(vec![main_monitor()]);
    view.cx.deactivate_window();
    view.cx.update(|window, _| window.activate_window());
    let connected = |view: &mut View| !view.says("isn’t connected") && view.has("test");
    let mut view = screen.see(cx, connected).await;
    assert_eq!(view.value("Monitor"), "LG UltraGear");
}

#[gpui::test]
async fn the_switches_are_saved(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    let switches = [
        "Switch when Rust starts",
        "Put my desktop back when it closes",
        "Switch before launching",
    ];
    assert_eq!(view.all("Switch"), switches);
    let on = |view: &mut View| -> Vec<bool> {
        let nodes = view.nodes().into_iter();
        nodes
            .filter(|node| node.role == "Switch")
            .map(|node| node.on)
            .collect()
    };
    assert_eq!(on(&mut view), [true, true, false]);

    view.press("switch-on-start");
    assert_eq!(on(&mut view), [false, true, false]);
    assert_eq!(view.the("Status"), "No games to watch");
    view.press("restore-on-close");

    let rules = saved(&screen, cx).await.automation_rules;
    assert!(!rules.apply_on_process_start && !rules.restore_on_final_process_exit);
}

#[gpui::test]
async fn a_game_can_have_its_settings_only_while_it_is_in_front(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let before = screen.on_disk();
    let mut view = screen.window(cx);
    assert_eq!(pressed(&mut view), ["4:3", "Stretch", "While it runs"]);
    let places = |view: &mut View| ["switch-on-start", "add-program"].map(|id| view.place(id));
    let place = places(&mut view);

    view.press("when-While it’s in front");

    assert_eq!(
        pressed(&mut view),
        ["4:3", "Stretch", "While it’s in front"]
    );
    // The desktop always comes back then, so there is nothing to choose about that.
    assert_eq!(
        view.all("Switch"),
        [
            "Switch when Rust is in front",
            "Wait a few seconds when I change windows",
            "Switch before launching"
        ]
    );
    assert_eq!(
        places(&mut view).map(|at| at.unwrap().origin),
        place.map(|at| at.unwrap().origin)
    );
    let rules = saved(&screen, cx).await.automation_rules;
    assert!(rules.only_in_front && !rules.wait_before_switching);

    let mut view = screen.window(cx);
    view.press("wait-before-switching");
    let rules = saved(&screen, cx).await.automation_rules;
    assert!(rules.wait_before_switching);

    let mut view = screen.window(cx);
    view.press("wait-before-switching");
    view.press("when-While it runs");
    assert_eq!(saved(&screen, cx).await, before[0]);
}

#[gpui::test]
async fn a_game_is_paused_and_resumed_on_its_page(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let before = screen.on_disk();
    let mut view = screen.window(cx);
    let remove = view.place("remove-game");

    view.press("pause-game");

    assert_eq!(view.the("Status"), "No games to watch");
    assert_eq!(view.focus(), "Resume game");
    assert_eq!(view.place("remove-game"), remove);
    // Only that changes, so everything else is as it was afterwards.
    let mut paused = before[0].clone();
    paused.automation_rules.apply_on_process_start = false;
    assert_eq!(saved(&screen, cx).await, paused);

    let mut view = screen.window(cx);
    view.press("pause-game");
    assert_eq!(view.the("Status"), "Watching for 1 game");
    assert_eq!(saved(&screen, cx).await, before[0]);
}

fn program(name: &str) -> Program {
    Program {
        picked_path: None,
        name: name.into(),
        executable_name: name.into(),
        icon: None,
        steam_app_id: None,
    }
}

fn programs(game: &GameProfile) -> Vec<&str> {
    let programs = game.game.executable_matchers.iter();
    programs
        .map(|program| program.executable_name.as_str())
        .collect()
}

#[gpui::test]
async fn a_program_can_be_typed_browsed_and_removed(cx: &mut TestAppContext) {
    let picks = Arc::new(Mutex::new(vec![
        Ok(Some(program("Launcher.exe"))),
        // Changed their mind.
        Ok(None),
    ]));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (answers, questions) = (picks.clone(), asked.clone());
    let system = System {
        choose_program: Some(std::rc::Rc::new(move |_, steam_app_id| {
            questions.lock().unwrap().push(steam_app_id);
            let answer = answers.lock().unwrap().pop().unwrap();
            async move { answer }.boxed()
        })),
        ..System::default()
    };
    let backend = backend(vec![main_monitor()]);
    let screen = open_with(system, backend, vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    assert!(!view.has("Program name"));

    view.press("add-program");
    assert_eq!(view.focus(), "Program name");
    view.cx.simulate_input("rust client");
    view.keys("enter");
    assert_eq!(
        programs(&saved(&screen, cx).await),
        ["game.exe", "rust client.exe"]
    );
    assert_eq!(view.focus(), "Add another program");

    // Steam's own folder for this game is where it starts looking.
    view.press("add-program");
    view.press("browse");
    cx.run_until_parked();
    assert_eq!(programs(&saved(&screen, cx).await).len(), 2);
    let mut view = screen.window(cx);
    view.press("browse");
    assert_eq!(
        programs(&saved(&screen, cx).await),
        ["game.exe", "rust client.exe", "Launcher.exe"]
    );
    assert_eq!(*asked.lock().unwrap(), [Some(252_490); 2]);

    let mut view = screen.window(cx);
    view.press("remove-Launcher.exe");
    view.press("remove-game.exe");
    assert_eq!(programs(&saved(&screen, cx).await), ["rust client.exe"]);
}

#[gpui::test]
async fn a_program_is_added_once_and_only_with_a_name(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);

    view.press("add-program");
    view.cx.simulate_input("GAME.EXE");
    view.press("add-typed-program");
    assert!(!view.has("Program name"));
    assert_eq!(programs(&saved(&screen, cx).await), ["game.exe"]);

    view.press("add-program");
    view.cx.simulate_input("  ");
    view.keys("enter");
    assert!(view.has("Program name"));
    view.keys("escape");
    assert!(!view.has("Program name"));
    assert_eq!(programs(&saved(&screen, cx).await), ["game.exe"]);
}

#[gpui::test]
async fn a_program_that_was_typed_counts_without_enter(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    view.cx.update(|window, _| window.activate_window());

    view.press("add-program");
    view.cx.simulate_input("rust.exe");
    view.press("shape-Native");

    assert_eq!(
        programs(&saved(&screen, cx).await),
        ["game.exe", "rust.exe"]
    );
}

#[gpui::test]
async fn a_program_that_was_typed_survives_closing_and_quitting(cx: &mut TestAppContext) {
    for quit in [false, true] {
        // Behind another window the field keeps the focus, and is not left either.
        for in_front in [true, false] {
            let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
            let mut view = screen.window(cx);
            view.cx.update(|window, _| window.activate_window());
            view.press("add-program");
            view.cx.simulate_input("rust.exe");
            if !in_front {
                view.cx.deactivate_window();
            }

            if quit {
                screen.send(Command::Quit, cx);
                screen
                    .wait(cx, |_| screen.service.shutdown_complete())
                    .await;
            } else {
                screen.send(Command::CloseWindow, cx);
                screen.wait(cx, |cx| cx.windows().is_empty()).await;
            }

            assert_eq!(
                programs(&saved(&screen, cx).await),
                ["game.exe", "rust.exe"],
                "quit {quit}, in front {in_front}"
            );
        }
    }
}

#[gpui::test]
async fn without_a_program_the_page_asks_for_one(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    let ask = "Choose the program that starts when you play Rust.";
    assert!(!view.says(ask));

    view.press("remove-game.exe");

    assert!(view.says(ask));
    assert_eq!(view.the("Status"), "No games to watch");
    view.press("Program name");
    view.cx.simulate_input("rust.exe");
    view.keys("enter");
    assert!(!view.says(ask));
    let game = saved(&screen, cx).await;
    assert!(game.enabled);
    assert_eq!(programs(&game), ["rust.exe"]);
}

#[gpui::test]
async fn a_picker_that_does_not_open_says_so(cx: &mut TestAppContext) {
    let system = System {
        choose_program: Some(std::rc::Rc::new(|_, _| {
            async {
                Err(AppError::backend(
                    "program_picker_failed",
                    "It broke.",
                    None,
                ))
            }
            .boxed()
        })),
        ..System::default()
    };
    let backend = backend(vec![main_monitor()]);
    let screen = open_with(system, backend, vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);

    view.press("add-program");
    view.press("browse");
    cx.run_until_parked();

    assert!(screen.window(cx).says("It broke."));
}

#[gpui::test]
async fn a_running_games_page_is_locked_and_others_are_not(cx: &mut TestAppContext) {
    let mut other = game("Apex Legends");
    other.game.executable_matchers[0].executable_name = "r5apex.exe".into();
    let mut monitor = main_monitor();
    monitor.hdr = Some(false);
    let screen = open(backend(vec![monitor]), vec![game("Rust"), other], cx).await;
    screen.watch();
    screen.programs.start("game.exe");
    let why = "Close Rust or restore your desktop to change these settings.";
    let mut view = screen.see(cx, |view| view.says(why)).await;

    for control in [
        "Pause game",
        "Remove game",
        "4:3",
        "Fit",
        "Monitor",
        "Refresh rate",
        "On",
        "Off",
        "Switch when Rust starts",
        "Remove game.exe",
        "Add another program",
        "Test for 15 seconds",
    ] {
        assert!(!usable(&mut view, control), "{control}");
    }
    let before = screen.on_disk();
    view.press("shape-Native");
    view.press("switch-on-start");
    cx.run_until_parked();
    assert_eq!(screen.on_disk(), before);

    let mut view = screen.window(cx);
    view.press("game-1");
    assert!(!view.says("to change these settings"));
    assert!(usable(&mut view, "4:3"));
    // Only one game can have the screen.
    assert!(!usable(&mut view, "Test for 15 seconds"));
    assert!(!usable(&mut view, "Preview"));
}

#[gpui::test]
async fn testing_waits_until_the_desktop_is_back(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    assert!(usable(&mut screen.window(cx), "Test for 15 seconds"));

    screen.watch();
    screen.programs.start("game.exe");
    let mut view = screen.see(cx, |view| view.has("restore")).await;
    assert!(!usable(&mut view, "Test for 15 seconds"));
    assert!(!usable(&mut view, "Preview"));

    view.press("restore");
    let mut view = screen.see(cx, |view| !view.has("restore")).await;
    view.press("test");
    screen
        .until(cx, |model| model.countdown() == Some(15))
        .await;
}

#[gpui::test]
async fn the_test_is_in_sight_without_scrolling(cx: &mut TestAppContext) {
    let mut long = game(&"Rust ".repeat(40));
    long.game.executable_matchers = (0..12)
        .map(|number| stretchedx_lib::domain::ExecutableMatcher {
            executable_name: format!("a long program name {number}.exe"),
        })
        .collect();
    let screen = open(backend(vec![main_monitor()]), vec![long], cx).await;
    let mut view = screen.window(cx);

    for (width, height) in [(984., 660.), (760., 520.)] {
        view.cx.simulate_resize(area(px(width), px(height)));
        let place = view.place("test").unwrap();
        assert!(place.bottom() <= px(height) && place.right() <= px(width));
        assert!(place.top() >= px(height - 56.), "{place:?}");
    }
}

#[gpui::test]
async fn nothing_on_the_page_moves_when_the_stretch_note_appears(cx: &mut TestAppContext) {
    const NOTE: &str = "Stretch needs full-screen scaling turned on in your graphics driver.";
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    let ids = [
        "scaling-Fit",
        "stretch-help",
        "monitor",
        "rate",
        "switch-on-start",
        "add-program",
    ];

    for width in [984., 760.] {
        view.cx.simulate_resize(area(px(width), px(660.)));
        view.press("scaling-Stretch");
        assert!(view.says(NOTE) && usable(&mut view, "Show me how"));
        let with = ids.map(|id| view.place(id));

        view.press("scaling-Fit");
        assert!(!view.says(NOTE) && !view.says("Show me how"));
        assert_eq!(ids.map(|id| view.place(id)), with);
    }
}

#[gpui::test]
async fn nothing_on_the_page_moves_when_the_scaling_switch_appears(cx: &mut TestAppContext) {
    for vendor in [GpuVendor::Nvidia, GpuVendor::Amd] {
        let mut monitor = main_monitor();
        monitor.scaling_driver = Some(vendor);
        let screen = open(backend(vec![monitor]), vec![game("Rust")], cx).await;
        let mut view = screen.window(cx);
        let ids = ["scaling-Fit", "stretch-help", "monitor", "switch-on-start"];

        for width in [984., 760.] {
            view.cx.simulate_resize(area(px(width), px(660.)));
            view.press("scaling-Stretch");
            assert!(view.has("use-driver-scaling") && usable(&mut view, "Change manually"));
            let with = ids.map(|id| view.place(id));
            let (switch, by_hand) = (
                view.place("use-driver-scaling").unwrap(),
                view.place("show-stretch-help").unwrap(),
            );
            assert!(
                by_hand.left() > switch.right() && by_hand.top() < switch.bottom(),
                "{width}: {switch:?} {by_hand:?}"
            );

            view.press("use-driver-scaling");
            assert_eq!(ids.map(|id| view.place(id)), with);

            view.press("scaling-Fit");
            assert!(!view.has("use-driver-scaling") && !view.says("Stretch needs this"));
            assert_eq!(ids.map(|id| view.place(id)), with);
        }
    }
}

#[gpui::test]
async fn a_pressed_choice_is_bold_without_pushing_the_others(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![native_game("Rust")], cx).await;
    let mut view = screen.window(cx);
    let ids = ["shape-Native", "shape-16:10", "shape-4:3", "shape-Custom"];

    let before = ids.map(|id| view.place(id));
    view.press("shape-16:10");

    assert_eq!(ids.map(|id| view.place(id)), before);
}

#[gpui::test]
async fn the_picture_takes_its_new_shape_smoothly(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    let width = |view: &mut View| view.place("picture").unwrap().size.width;
    let stretched = width(&mut view);
    // The computer running this may have animations turned off, as GitHub's Windows ones do.
    view.cx.update(|_, cx| cx.set_reduce_motion(false));

    view.press("scaling-Fit");
    let first = width(&mut view);
    assert!(first > stretched * 0.8, "{first} of {stretched}");
    let end = |view: &mut View| {
        for _ in 0..30 {
            let pause = std::time::Duration::from_millis(20);
            view.cx.executor().advance_clock(pause);
            view.cx.update(|window, _| window.refresh());
            view.cx.run_until_parked();
        }
    };
    end(&mut view);
    let fitted = width(&mut view);
    // 4:3 on 16:9 is three quarters wide.
    assert!((fitted / stretched - 0.75).abs() < 0.01, "{fitted}");

    // Someone who turned animations off sees the result at once.
    view.cx.update(|_, cx| cx.set_reduce_motion(true));
    view.press("scaling-Stretch");
    assert_eq!(width(&mut view), stretched);
}

#[gpui::test]
async fn an_empty_list_invites_to_add_a_game(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), Vec::new(), cx).await;
    let mut view = screen.window(cx);

    assert_eq!(view.the("Heading"), "No games yet");
    assert!(view.says("Add a game from any launcher. Stretched X changes your screen when it starts and puts it back when it closes."));
    assert!(usable(&mut view, "Add game"));
    assert!(!view.has("test"));
}

#[gpui::test]
async fn the_list_tells_what_each_game_does(cx: &mut TestAppContext) {
    let mut off = game("Apex Legends");
    off.game.executable_matchers[0].executable_name = "r5apex.exe".into();
    off.automation_rules.apply_on_process_start = false;
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust"), off], cx).await;
    let list = |view: &mut View| -> Vec<(String, String, bool)> {
        let nodes = view.nodes().into_iter();
        nodes
            .filter(|node| node.role == "Tab")
            .map(|node| (node.text, node.description, node.on))
            .collect()
    };
    let row = |name: &str, detail: &str, on| (name.to_owned(), detail.to_owned(), on);
    let mut view = screen.window(cx);
    assert_eq!(
        list(&mut view),
        [
            row("Rust", "1920 × 1440", true),
            row("Apex Legends", "Paused", false)
        ]
    );

    view.press("game-1");
    assert_eq!(view.the("Heading"), "Apex Legends");
    screen.watch();
    screen.programs.start("game.exe");
    let mut view = screen.see(cx, |view| view.has("restore")).await;
    assert_eq!(
        list(&mut view),
        [
            row("Rust", "Running", false),
            row("Apex Legends", "Paused", true)
        ]
    );

    // No game is open on the settings page.
    view.press("settings");
    assert_eq!(view.the("Heading"), "Settings");
    assert!(list(&mut view).iter().all(|(.., on)| !on));
    view.press("game-0");
    assert_eq!(view.the("Heading"), "Rust");
}

#[gpui::test]
async fn many_games_scroll_and_leave_add_and_settings_in_place(cx: &mut TestAppContext) {
    let games: Vec<GameProfile> = (0..40).map(|n| game(&format!("Game {n}"))).collect();
    let last = games[39].id;
    let screen = open(backend(vec![main_monitor()]), games, cx).await;
    let mut view = screen.window(cx);
    view.cx.simulate_resize(area(px(984.), px(660.)));
    let bottom = |view: &mut View, id| view.place(id).unwrap().bottom();

    assert!(bottom(&mut view, "settings") <= px(660.));
    assert!(bottom(&mut view, "game-39") > px(660.));

    // The chosen game is in sight, also when something else chose it.
    screen.model.update(cx, |model, cx| model.select(last, cx));
    let mut view = screen.window(cx);
    let add = view.place("add-game").unwrap().top();
    assert!(bottom(&mut view, "game-39") <= add);
}

#[gpui::test]
async fn tab_brings_what_has_the_focus_into_sight(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    view.cx.simulate_resize(area(px(760.), px(520.)));
    let foot: Pixels = view.place("test").unwrap().top() - px(11.);
    assert!(view.place("add-program").unwrap().bottom() > foot);

    for _ in 0..40 {
        view.keys("tab");
        if view.focus() == "Add another program" {
            break;
        }
    }

    assert_eq!(view.focus(), "Add another program");
    let place = view.place("add-program").unwrap();
    assert!(place.bottom() <= foot, "{place:?} under {foot}");
}

#[gpui::test]
async fn an_edit_that_cannot_be_saved_is_undone_and_explained(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    assert!(view.says("All changes saved"));
    // A folder in its place can be neither read nor replaced.
    let file = screen.folder.path().join("profiles.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("in the way")).unwrap();

    view.press("shape-Native");

    let mut view = screen.see(cx, |view| view.has("dismiss-problem")).await;
    assert_eq!(chosen(&mut view), ["4:3", "Stretch"]);
}

#[gpui::test]
async fn unplugging_the_highlighted_monitor_cannot_select_another_one(cx: &mut TestAppContext) {
    let mut on_the_side = game("Rust");
    on_the_side.target_display_id = "display-2".into();
    let backend = backend(vec![main_monitor(), side_monitor()]);
    let screen = open(backend.clone(), vec![on_the_side], cx).await;
    let mut view = screen.window(cx);
    view.cx.update(|window, _| window.activate_window());
    view.press("monitor");
    assert_eq!(view.all("ListBoxOption").len(), 2);

    view.cx.deactivate_window();
    backend.connect(vec![main_monitor()]);
    view.cx.update(|window, _| window.activate_window());
    let mut view = screen.see(cx, |view| view.says("isn’t connected")).await;
    assert!(view.all("ListBoxOption").is_empty());
    view.keys("enter");
    assert_eq!(saved(&screen, cx).await.target_display_id, "display-2");

    backend.connect(vec![side_monitor(), main_monitor()]);
    let mut view = screen.window(cx);
    view.cx.deactivate_window();
    view.cx.update(|window, _| window.activate_window());
    let mut view = screen.see(cx, |view| !view.says("isn’t connected")).await;
    assert_eq!(view.value("Monitor"), "Dell U2422H");
}

#[gpui::test]
async fn vibrance_is_only_offered_when_the_monitor_has_a_driver_for_it(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![native_game("Rust")], cx).await;
    let mut view = screen.window(cx);
    assert!(!view.has("vibrance-75%"));

    let mut nvidia_monitor = main_monitor();
    nvidia_monitor.vibrance_driver = Some(GpuVendor::Nvidia);
    let screen = open(backend(vec![nvidia_monitor]), vec![native_game("Rust")], cx).await;
    let mut view = screen.window(cx);
    assert!(
        view.has("vibrance-Unchanged") && view.has("vibrance-75%") && view.has("vibrance-Custom")
    );
}

#[gpui::test]
async fn vibrance_presets_and_custom_percentages_update_the_page_and_file(cx: &mut TestAppContext) {
    for vendor in [GpuVendor::Nvidia, GpuVendor::Amd] {
        let mut monitor = main_monitor();
        monitor.vibrance_driver = Some(vendor);
        let screen = open(backend(vec![monitor]), vec![native_game("Rust")], cx).await;
        let mut view = screen.window(cx);
        let anchor = view.place("switch-on-start");

        view.press("vibrance-75%");
        assert!(view.says("Color vibrance at 75%"));
        assert!(view.says("Your own setting comes back with your desktop."));
        if vendor == GpuVendor::Amd {
            assert!(view.says("Experimental on AMD: we have no AMD card to try it on."));
        }
        // The note keeps its place, so controls below it do not jump.
        assert_eq!(view.place("switch-on-start"), anchor);
        assert_eq!(
            saved(&screen, cx).await.display_settings.color_vibrance,
            Some(75)
        );

        view.press("vibrance-Custom");
        assert!(view.says("Now 75%"));
        view.press("Type a vibrance percentage");
        view.cx.simulate_input("150%");
        view.keys("enter");
        assert!(view.says("Type a percentage from 0% to 100%."));
        assert_eq!(
            saved(&screen, cx).await.display_settings.color_vibrance,
            Some(75)
        );

        view.keys("escape");
        view.press("Type a vibrance percentage");
        view.cx.simulate_input("82%");
        view.keys("enter");
        assert!(view.says("Color vibrance at 82%"));
        assert!(view.says("Now 82%"));
        assert_eq!(
            saved(&screen, cx).await.display_settings.color_vibrance,
            Some(82)
        );

        view.press("vibrance-Unchanged");
        assert!(!view.says("Color vibrance at"));
        assert_eq!(
            saved(&screen, cx).await.display_settings.color_vibrance,
            None
        );
    }
}

#[gpui::test]
async fn each_named_preset_keeps_its_own_display_choices(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    view.cx.simulate_resize(area(px(760.), px(520.)));
    view.press("presets");
    assert!(!view.says_exactly("Remove"));
    view.press("preset-new");
    assert_eq!(view.focus(), "Preset name");
    view.cx.simulate_input("Casual");
    view.keys("enter");
    view.press("preset-done");
    view.press("shape-Native");
    let casual = saved(&screen, cx).await;
    assert_eq!(casual.preset_name, "Casual");
    assert_eq!(casual.display_settings.game_resolution, size(2560, 1440));

    let mut view = screen.window(cx);
    view.press("presets");
    view.press("preset-choice");
    view.press("preset-choice-1");
    view.keys("escape");
    let original = saved(&screen, cx).await;
    assert_eq!(original.preset_name, "Default");
    assert_eq!(original.display_settings.game_resolution, size(1920, 1440));
    assert_eq!(
        original.presets[0].display_settings,
        casual.display_settings
    );

    let mut view = screen.window(cx);
    view.press("presets");
    view.press("preset-rename");
    view.keys("ctrl-a backspace");
    view.cx.simulate_input("Competitive");
    view.keys("enter");
    view.press("preset-remove");
    assert!(view.says("Competitive"));
    view.press("preset-cancel");
    assert!(view.says("Competitive"));
    view.press("preset-remove");
    view.press("preset-confirm-remove");
    view.press("preset-done");
    let remaining = saved(&screen, cx).await;
    assert_eq!(remaining.preset_name, "Casual");
    assert!(remaining.presets.is_empty());
}

#[gpui::test]
async fn a_removal_cannot_follow_a_change_of_active_preset(cx: &mut TestAppContext) {
    use stretchedx_lib::rules::presets::{PresetChange, change};
    let mut rust = game("Rust");
    change(&mut rust, PresetChange::Create("Casual".into())).unwrap();
    let screen = open(backend(vec![main_monitor()]), vec![rust], cx).await;
    let mut view = screen.window(cx);
    view.press("presets");
    view.press("preset-remove");
    assert!(view.has("preset-confirm-remove"));
    // Simulate the active preset changing underneath the confirmation after a refused save.
    screen.model.update(cx, |model, cx| {
        model
            .change_preset(PresetChange::Select("Default".into()), cx)
            .unwrap();
    });
    assert!(!screen.window(cx).has("preset-confirm-remove"));
    assert_eq!(saved(&screen, cx).await.presets.len(), 1);
}

#[gpui::test]
async fn a_duplicate_name_warning_stays_inside_the_preset_form(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    view.press("presets");
    view.press("preset-new");
    view.cx.simulate_input("default");
    view.keys("enter");
    assert!(view.says("already has a preset"));
    view.keys("escape");
    assert!(!view.says("already has a preset"));
}

#[gpui::test]
async fn hdr_is_only_offered_for_a_supported_monitor(cx: &mut TestAppContext) {
    let mut monitor = main_monitor();
    monitor.hdr = Some(true);
    let screen = open(
        backend(vec![monitor, side_monitor()]),
        vec![game("Rust")],
        cx,
    )
    .await;
    let mut view = screen.window(cx);
    assert!(chosen(&mut view).contains(&"Unchanged".to_owned()));
    view.press("monitor");
    view.press("monitor-1");
    assert!(!view.has("hdr-On"));
    assert!(!view.says_exactly("HDR"));
}

#[gpui::test]
async fn each_preset_can_turn_hdr_on_off_or_leave_it_alone(cx: &mut TestAppContext) {
    let mut monitor = main_monitor();
    monitor.hdr = Some(false);
    let screen = open(backend(vec![monitor]), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    view.press("hdr-On");
    view.press("presets");
    view.press("preset-new");
    view.cx.simulate_input("Casual");
    view.keys("enter");
    view.press("preset-done");
    view.press("hdr-Off");
    assert!(chosen(&mut view).contains(&"Off".to_owned()));
    let casual = saved(&screen, cx).await;
    assert_eq!(casual.display_settings.hdr, Some(false));
    assert_eq!(casual.presets[0].display_settings.hdr, Some(true));

    let mut view = screen.window(cx);
    view.press("hdr-Unchanged");
    assert_eq!(saved(&screen, cx).await.display_settings.hdr, None);
}

#[gpui::test]
async fn launching_through_steam_waits_for_the_saved_shape(cx: &mut TestAppContext) {
    let screen = open(backend(vec![main_monitor()]), vec![game("Example")], cx).await;
    let mut view = screen.window(cx);
    view.press("shape-Native");
    view.press("launch-game");
    assert!(view.says_exactly("Launching…"));
    let profile = saved(&screen, cx).await;
    assert_eq!(profile.display_settings.game_resolution, size(2560, 1440));
    screen.wait(cx, |cx| cx.opened_url().is_some()).await;
    assert_eq!(cx.opened_url().as_deref(), Some("steam://rungameid/252490"));
}

#[gpui::test]
async fn identical_monitors_stay_distinct_across_presets_and_reconnects(cx: &mut TestAppContext) {
    let mut main = main_monitor();
    main.position = Some((0, 0));
    let mut side = main.clone();
    side.primary = false;
    side.position = Some((2560, 0));
    side.id = "display-2".into();
    let backend = backend(vec![main.clone(), side.clone()]);
    let screen = open(backend.clone(), vec![game("Rust")], cx).await;
    let mut view = screen.window(cx);
    view.press("presets");
    view.press("preset-new");
    view.cx.simulate_input("Side");
    view.keys("enter");
    view.press("preset-done");
    view.press("monitor");
    assert_eq!(
        view.all("ListBoxOption"),
        ["Main · LG UltraGear", "Right · LG UltraGear"]
    );
    view.press("monitor-1");
    let selected = saved(&screen, cx).await;
    assert_eq!(selected.target_display_id, "display-2");
    assert_eq!(selected.presets[0].target_display_id, "display-1");
    let mut view = screen.window(cx);
    view.press("preview");
    assert!(view.says_exactly("Rust · Side · Right · LG UltraGear"));
    view.keys("escape");

    let mut view = screen.window(cx);
    view.cx.update(|window, _| window.activate_window());
    view.cx.deactivate_window();
    backend.connect(vec![main.clone()]);
    view.cx.update(|window, _| window.activate_window());
    let mut view = screen.see(cx, |view| view.says("isn’t connected")).await;
    assert!(!usable(&mut view, "Test for 15 seconds"));
    view.cx.deactivate_window();
    backend.connect(vec![side, main]);
    view.cx.update(|window, _| window.activate_window());
    let mut view = screen.see(cx, |view| !view.says("isn’t connected")).await;
    assert_eq!(view.value("Monitor"), "Right · LG UltraGear");
    assert_eq!(saved(&screen, cx).await, selected);
}

#[gpui::test]
async fn a_program_used_by_another_game_is_explained_and_not_saved(cx: &mut TestAppContext) {
    let mut other = game("Quake");
    other.game.executable_matchers[0].executable_name = "Quake.exe".into();
    let games = vec![game("Rust"), other];
    let screen = open(backend(vec![main_monitor()]), games.clone(), cx).await;
    let mut view = screen.window(cx);
    view.press("add-program");
    view.cx.simulate_input("QUAKE");
    view.keys("enter");
    assert!(view.says("“Quake” also uses QUAKE.exe"));
    assert!(!view.has("remove-QUAKE.exe"));
    assert_eq!(screen.on_disk(), games);
}

#[gpui::test]
async fn previously_shared_programs_stay_until_the_player_resolves_the_conflict(
    cx: &mut TestAppContext,
) {
    let games = vec![game("Rust"), game("Quake")];
    let screen = open(backend(vec![main_monitor()]), games.clone(), cx).await;
    let mut view = screen.window(cx);
    assert!(view.says("“Quake” also uses game.exe"));
    assert_eq!(screen.on_disk(), games);
    view.press("remove-game.exe");
    screen.until(cx, |model| !model.saving()).await;
    assert!(!screen.window(cx).says("also uses"));
    let saved = screen.on_disk();
    assert!(programs(&saved[0]).is_empty());
    assert_eq!(saved[1], games[1]);
}

#[gpui::test]
async fn case_sensitive_programs_can_differ_only_in_capitalization(cx: &mut TestAppContext) {
    let mut other = game("Quake");
    other.game.executable_matchers[0].executable_name = "quake".into();
    let system = System {
        exe_only: false,
        ..System::default()
    };
    let screen = open_with(
        system,
        backend(vec![main_monitor()]),
        vec![game("Rust"), other],
        cx,
    )
    .await;
    let mut view = screen.window(cx);
    view.press("add-program");
    view.cx.simulate_input("Quake");
    view.keys("enter");
    screen.until(cx, |model| !model.saving()).await;
    assert!(!screen.window(cx).says("also uses"));
    assert_eq!(programs(&screen.on_disk()[0]), ["game.exe", "Quake"]);
}

#[gpui::test]
async fn choosing_a_launch_target_cannot_claim_another_games_watched_program(
    cx: &mut TestAppContext,
) {
    let mut first = game("Example");
    first.game.steam_app_id = None;
    first.game.executable_matchers.clear();
    first.enabled = false;
    let games = vec![first, game("Quake")];
    let system = System {
        choose_program: Some(std::rc::Rc::new(|_, _| {
            async {
                let mut picked = program("game.exe");
                picked.picked_path = Some(std::env::temp_dir().join("game.exe"));
                Ok(Some(picked))
            }
            .boxed()
        })),
        ..System::default()
    };
    let screen = open_with(system, backend(vec![main_monitor()]), games.clone(), cx).await;
    assert!(!screen.window(cx).has("switch-before-launch"));
    screen.window(cx).press("launch-game");
    cx.run_until_parked();
    screen.until(cx, |model| !model.saving()).await;
    assert_eq!(screen.on_disk(), games);
    assert!(screen.window(cx).says("“Quake” also uses game.exe"));
}

#[gpui::test]
async fn a_launch_can_be_cancelled_before_steam_answers(cx: &mut TestAppContext) {
    let game = game("Example");
    let id = game.id;
    let screen = open(backend(vec![main_monitor()]), vec![game], cx).await;
    screen.watch();
    let mut view = screen.window(cx);
    view.press("switch-before-launch");
    view.press("launch-game");
    assert!(view.says_exactly("Launching…"));
    assert!(view.has("cancel-launch"));
    screen.wait(cx, |cx| cx.opened_url().is_some()).await;
    screen.until(cx, |m| m.locked(id) && !m.playing(id)).await;
    let mut view = screen.window(cx);
    assert!(view.says("Steam may still start"));
    view.press("cancel-launch");
    screen
        .until(cx, |m| !m.locked(id) && !m.launching(id))
        .await;
    assert!(screen.window(cx).says_exactly("Launch game"));
    assert!(screen.on_disk()[0].automation_rules.switch_before_launching);
}

#[gpui::test]
async fn a_game_cannot_switch_early_without_monitoring(cx: &mut TestAppContext) {
    let mut game = game("Example");
    game.automation_rules.switch_before_launching = true;
    let screen = open(backend(vec![main_monitor()]), vec![game], cx).await;
    screen.window(cx).press("launch-game");
    screen
        .see(cx, |view| view.says("can’t watch for this game"))
        .await;
    assert_eq!(cx.opened_url(), None);
}

#[cfg(target_os = "linux")]
#[gpui::test]
async fn pausing_after_a_direct_launch_does_not_offer_to_start_a_second_copy(
    cx: &mut TestAppContext,
) {
    use stretchedx_lib::{domain::profile::LaunchProgram, settings::PauseChoice};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("game");
    std::os::unix::fs::symlink("/bin/sh", &path).unwrap();
    let mut game = game("Arena");
    let id = game.id;
    game.game.steam_app_id = None;
    game.game.launch = Some(Box::new(LaunchProgram {
        path,
        arguments: vec![
            "-c".into(),
            "echo start >> starts; for i in 1 2 3 4 5; do [ -f done ] && exit; /bin/sleep 1; done"
                .into(),
        ],
    }));
    game.automation_rules.switch_before_launching = true;
    let screen = open(backend(vec![main_monitor()]), vec![game], cx).await;
    screen.watch();
    screen.window(cx).press("launch-game");
    screen
        .wait(cx, |_| temp.path().join("starts").exists())
        .await;
    assert!(screen.window(cx).has("cancel-launch"));
    screen.programs.start("game.exe");
    screen
        .until(cx, |m| m.running().contains(&id) && !m.launching(id))
        .await;
    screen
        .model
        .update(cx, |m, cx| m.set_pause(Some(PauseChoice::Indefinite), cx));
    screen.until(cx, |m| !m.locked(id)).await;
    assert!(screen.window(cx).says_exactly("Running"));
    screen.window(cx).press("launch-game");
    std::fs::write(temp.path().join("done"), "").unwrap();
    screen
        .until(cx, |m| !m.playing(id) && !m.launching(id))
        .await;
    assert_eq!(
        std::fs::read_to_string(temp.path().join("starts")).unwrap(),
        "start\n"
    );
}

#[gpui::test]
async fn variable_refresh_is_saved_per_preset_and_explained_when_unavailable(
    cx: &mut TestAppContext,
) {
    let mut monitor = main_monitor();
    monitor.vrr = Some(stretchedx_lib::domain::Vrr::DriverPreference(false));
    let screen = open(
        backend(vec![monitor, side_monitor()]),
        vec![game("Rust")],
        cx,
    )
    .await;
    let mut view = screen.window(cx);
    assert!(view.says_exactly("Variable refresh rate"));
    assert!(chosen(&mut view).contains(&"Keep current".to_owned()));
    view.press("vrr-On");
    view.press("presets");
    view.press("preset-new");
    view.cx.simulate_input("Casual");
    view.keys("enter");
    view.press("preset-done");
    view.press("vrr-Off");
    let casual = saved(&screen, cx).await;
    assert_eq!(casual.display_settings.vrr, Some(false));
    assert_eq!(casual.presets[0].display_settings.vrr, Some(true));
    let mut view = screen.window(cx);
    view.press("monitor");
    view.press("monitor-1");
    assert!(!view.has("vrr-On"));
    assert!(view.says("Variable refresh rate is unavailable"));
    view.press("vrr-Keep current");
    assert_eq!(saved(&screen, cx).await.display_settings.vrr, None);
}

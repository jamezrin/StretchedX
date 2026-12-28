//! A game's page on Linux, where Stretched X only prepares what Steam starts the game with.

mod support;

use gpui::TestAppContext;
use stretchedx_lib::{
    app::{BackendDescriptor, BackendKind},
    backend::gamescope::{GamescopeBackend, GamescopeCommand, GamescopeHelpOutput},
    domain::{BackendCapabilities, GameProfile, ScalingMode},
};
use support::{
    FakeBackend, GAMESCOPE_HELP, display, gamescope, profile,
    screen::{Screen, View, open},
    size,
};
use uuid::Uuid;

const RUST: &str = "gamescope -w 1440 -h 1080 -W 1920 -H 1080 -r 144 -S stretch -f -- %command%";

/// Rust in 4:3 on a 1080p monitor.
fn rust() -> GameProfile {
    let mut rust = profile(Uuid::new_v4(), "RustClient.exe");
    rust.game.name = "Rust".into();
    rust.enabled = false;
    rust.display_settings.game_resolution = size(1440, 1080);
    rust.display_settings.output_resolution = size(1920, 1080);
    rust.display_settings.refresh_rate_millihertz = Some(144_000);
    rust
}

fn on_a_known_monitor() -> FakeBackend {
    gamescope(vec![display("display-1", "LG UltraGear", &[(1920, 1080)])])
}

fn on_an_unknown_monitor() -> FakeBackend {
    gamescope(Vec::new())
}

async fn saved(screen: &Screen, cx: &mut TestAppContext) -> GameProfile {
    cx.run_until_parked();
    screen.until(cx, |model| !model.saving()).await;
    let [game] = screen.on_disk().try_into().unwrap();
    game
}

fn chosen(view: &mut View) -> Vec<String> {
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

fn clipboard(cx: &TestAppContext) -> Option<String> {
    cx.read_from_clipboard()?.text()
}

#[gpui::test]
async fn launch_options_follow_the_settings(cx: &mut TestAppContext) {
    let screen = open(on_a_known_monitor(), vec![rust()], cx).await;
    let mut view = screen.window(cx);
    assert!(view.says_exactly("Paste this once into Rust’s launch options in Steam"));
    assert!(!view.has("preview"));
    assert!(view.says_exactly(RUST));

    // They change together with the choice, without waiting for the file.
    view.press("scaling-Fit");
    assert!(view.says_exactly(&RUST.replace("stretch", "fit")));
    view.press("shape-Native");
    assert!(
        view.says_exactly(
            "gamescope -w 1920 -h 1080 -W 1920 -H 1080 -r 144 -S auto -f -- %command%"
        )
    );
    view.press("rate");
    view.press("rate-1");
    assert!(view.says_exactly("gamescope -w 1920 -h 1080 -W 1920 -H 1080 -S auto -f -- %command%"));

    let settings = saved(&screen, cx).await.display_settings;
    assert_eq!(settings.game_resolution, size(1920, 1080));
    assert_eq!(settings.scaling_mode, ScalingMode::Native);
    assert_eq!(settings.refresh_rate_millihertz, None);
}

#[gpui::test]
async fn copying_puts_the_shown_text_on_the_clipboard(cx: &mut TestAppContext) {
    let screen = open(on_a_known_monitor(), vec![rust()], cx).await;
    let mut view = screen.window(cx);
    assert!(!view.says("Copied"));

    view.press("copy-static");
    assert_eq!(clipboard(cx).as_deref(), Some(RUST));
    assert!(view.says_exactly("Copied to the clipboard"));

    // What is on the clipboard is not what is shown any more.
    view.press("scaling-Fill");
    screen.until(cx, |model| !model.saving()).await;
    let mut view = screen.window(cx);
    assert!(view.says_exactly("All changes saved"));
    view.press("copy-static");
    let filled = RUST.replace("stretch", "fill");
    assert_eq!(clipboard(cx), Some(filled));

    // Another page has its own things to copy.
    assert!(view.says("Copied"));
    view.press("settings");
    assert!(!view.says("Copied"));
}

#[gpui::test]
async fn opening_in_steam_uses_the_games_own_link(cx: &mut TestAppContext) {
    let screen = open(on_a_known_monitor(), vec![rust()], cx).await;

    assert!(!screen.window(cx).has("switch-before-launch"));
    screen.window(cx).press("launch-game");
    screen.wait(cx, |cx| cx.opened_url().is_some()).await;

    assert_eq!(cx.opened_url().as_deref(), Some("steam://rungameid/252490"));
}

#[gpui::test]
async fn a_game_without_a_steam_number_has_no_steam_button(cx: &mut TestAppContext) {
    let mut game = rust();
    game.game.steam_app_id = None;
    let screen = open(on_a_known_monitor(), vec![game], cx).await;
    let mut view = screen.window(cx);

    assert!(!view.says_exactly("Open in Steam"));
    assert!(usable(&mut view, "Choose program"));
}

#[gpui::test]
async fn an_undetected_monitor_asks_for_its_size(cx: &mut TestAppContext) {
    let screen = open(on_an_unknown_monitor(), vec![rust()], cx).await;
    let mut view = screen.window(cx);
    assert!(!view.has("monitor"));
    assert_eq!(view.value("Screen size"), "1920 × 1080");

    view.press("screen-size");
    let sizes = view.all("ListBoxOption");
    assert_eq!(sizes.len(), 13);
    for common in ["1280 × 800", "1920 × 1080", "2560 × 1440", "3840 × 2160"] {
        assert!(sizes.contains(&common.into()), "{common} in {sizes:?}");
    }
    let wanted = sizes.iter().position(|size| size == "2560 × 1440");
    assert_eq!(wanted, Some(7));
    view.press("screen-size-7");

    // The shape stays, so the game's own size follows.
    assert_eq!(chosen(&mut view), ["4:3", "Stretch"]);
    assert!(view.says("gamescope -w 1920 -h 1440 -W 2560 -H 1440 -r 144"));
    let settings = saved(&screen, cx).await.display_settings;
    assert_eq!(settings.game_resolution, size(1920, 1440));
    assert_eq!(settings.output_resolution, size(2560, 1440));

    view.press("rate");
    let rates = view.all("ListBoxOption");
    for rate in ["60 Hz", "144 Hz", "165 Hz", "240 Hz", "360 Hz"] {
        assert!(rates.contains(&rate.into()), "{rate} in {rates:?}");
    }
}

#[gpui::test]
async fn sizes_of_ones_own_ask_for_an_undetected_monitor_once(cx: &mut TestAppContext) {
    let screen = open(on_an_unknown_monitor(), vec![rust()], cx).await;
    let mut view = screen.window(cx);
    let place = view.place("screen-size").unwrap().left();

    view.press("shape-Custom");

    let named = |view: &mut View, name: &str| {
        let nodes = view.nodes();
        nodes.iter().filter(|node| node.text == name).count()
    };
    assert_eq!(named(&mut view, "Game size"), 1);
    assert_eq!(named(&mut view, "Screen size"), 1);
    assert_eq!(view.place("screen-size").unwrap().left(), place);
    view.press("screen-size");
    view.press("screen-size-7");
    assert!(view.says("gamescope -w 1440 -h 1080 -W 2560 -H 1440 -r 144"));
}

#[gpui::test]
async fn any_size_can_be_typed(cx: &mut TestAppContext) {
    let screen = open(on_a_known_monitor(), vec![rust()], cx).await;
    let mut view = screen.window(cx);
    view.press("shape-Custom");

    view.press("Type a game size or shape");
    view.cx.simulate_input("1111x999");
    view.keys("enter");

    assert!(view.says("gamescope -w 1111 -h 999 -W 1920 -H 1080 -r 144"));
    // Gamescope draws it at any size, so there is nothing to warn about.
    assert!(!view.says("doesn’t list"));
    let settings = saved(&screen, cx).await.display_settings;
    assert_eq!(settings.game_resolution, size(1111, 999));
}

#[gpui::test]
async fn the_size_of_an_undetected_monitor_can_be_typed(cx: &mut TestAppContext) {
    let screen = open(on_an_unknown_monitor(), vec![rust()], cx).await;
    let mut view = screen.window(cx);

    view.press("Type a screen size");
    view.cx.simulate_input("2880x1800");
    view.keys("enter");

    // The shape stays, so the game's own size follows.
    assert_eq!(chosen(&mut view), ["4:3", "Stretch"]);
    assert_eq!(view.value("Screen size"), "2880 × 1800");
    assert!(view.says("gamescope -w 2400 -h 1800 -W 2880 -H 1800 -r 144"));
}

#[gpui::test]
async fn a_game_follows_another_monitor_and_remembers_it(cx: &mut TestAppContext) {
    let monitors = vec![
        display("display-1", "LG UltraGear", &[(1920, 1080)]),
        display("tv", "TV", &[(3840, 2160)]),
    ];
    let screen = open(gamescope(monitors), vec![rust()], cx).await;
    let mut view = screen.window(cx);
    assert_eq!(view.value("Monitor"), "LG UltraGear");

    view.press("monitor");
    view.press("monitor-1");

    assert!(view.says("gamescope -w 2880 -h 2160 -W 3840 -H 2160 -r 144"));
    assert_eq!(saved(&screen, cx).await.target_display_id, "tv");
}

#[gpui::test]
async fn there_is_no_status_no_automation_and_no_test(cx: &mut TestAppContext) {
    let mut game = rust();
    // Saved on Windows.
    game.enabled = true;
    let screen = open(on_a_known_monitor(), vec![game], cx).await;
    let mut view = screen.window(cx);

    assert_eq!(view.the("Heading"), "Rust");
    assert!(!view.has("status-text"));
    assert_eq!(view.all("Switch"), [""; 0]);
    for id in [
        "pause-game",
        "test",
        "add-program",
        "stretch-help",
        "notice",
    ] {
        assert!(!view.has(id), "{id}");
    }
    assert!(!view.says("graphics driver"));
    view.press("app-menu");
    assert_eq!(view.all("MenuItem"), ["Settings", "Quit"]);
    view.keys("escape");
    view.right_click("game-0");
    assert_eq!(view.all("MenuItem"), ["Remove game"]);
}

#[gpui::test]
async fn what_this_gamescope_cannot_do_is_said_instead_of_copied(cx: &mut TestAppContext) {
    let backend = FakeBackend {
        gamescope: Some(GamescopeBackend::from_help(
            &GAMESCOPE_HELP.replace("fill, ", ""),
        )),
        ..on_a_known_monitor()
    };
    let mut game = rust();
    game.display_settings.scaling_mode = ScalingMode::Fill;
    let screen = open(backend, vec![game], cx).await;
    let mut view = screen.window(cx);

    assert!(view.says("does not support the selected scaling mode"));
    assert!(!view.says("%command%"));
    assert!(!usable(&mut view, "Copy launch options"));

    view.press("scaling-Fit");
    assert!(view.says_exactly(&RUST.replace("stretch", "fit")));
    assert!(usable(&mut view, "Copy launch options"));
}

struct NoGamescope;

impl GamescopeCommand for NoGamescope {
    fn help(&self) -> Result<GamescopeHelpOutput, String> {
        Err("No such file or directory (os error 2)".into())
    }
}

async fn without_launch_options(kind: BackendKind, cx: &mut TestAppContext) -> Screen {
    let missing = kind == BackendKind::Unsupported;
    let backend = FakeBackend {
        unavailable: GamescopeBackend::probe_with_command(NoGamescope)
            .err()
            .filter(|_| missing),
        capabilities: Some(BackendCapabilities::none()),
        descriptor: Some(BackendDescriptor {
            kind,
            name: "Not here".into(),
        }),
        ..FakeBackend::default()
    };
    open(backend, vec![rust()], cx).await
}

#[gpui::test]
async fn missing_gamescope_says_what_to_install(cx: &mut TestAppContext) {
    let screen = without_launch_options(BackendKind::Unsupported, cx).await;
    let mut view = screen.window(cx);

    assert_eq!(view.the("Heading"), "Gamescope isn’t installed");
    assert!(view.says_exactly("Stretched X uses it to change a game’s shape on Linux. Install it with your package manager, then open Stretched X again."));
    // Once is enough, and in words.
    assert!(!view.has("problem"));
    // There is nothing to set up without it.
    assert!(!view.says("%command%") && !view.has("shape-Native"));
    assert!(!usable(&mut view, "Add game"));
    view.press("settings");
    assert_eq!(view.the("Heading"), "Settings");
}

#[gpui::test]
async fn an_old_gamescope_is_not_called_missing(cx: &mut TestAppContext) {
    let screen = without_launch_options(BackendKind::Gamescope, cx).await;
    let mut view = screen.window(cx);

    assert_eq!(view.the("Heading"), "Gamescope is too old");
    assert!(view.says_exactly("Yours can’t change a game’s shape. Update it with your package manager, then open Stretched X again."));
}

#[gpui::test]
async fn choosing_a_preset_updates_the_options_without_replacing_the_clipboard(
    cx: &mut TestAppContext,
) {
    let screen = open(on_a_known_monitor(), vec![rust()], cx).await;
    let mut view = screen.window(cx);
    view.press("presets");
    view.press("preset-new");
    view.cx.simulate_input("Fit");
    view.keys("enter");
    view.press("preset-done");
    view.press("scaling-Fit");
    view.press("copy-static");
    assert_eq!(clipboard(cx), Some(RUST.replace("stretch", "fit")));

    let mut view = screen.window(cx);
    view.press("presets");
    view.press("preset-choice");
    view.press("preset-choice-1");
    view.press("preset-done");
    assert!(view.says_exactly(RUST));
    assert_eq!(clipboard(cx), Some(RUST.replace("stretch", "fit")));
    screen.window(cx).press("copy-static");
    assert_eq!(clipboard(cx).as_deref(), Some(RUST));
}

#[gpui::test]
async fn the_steam_wrapper_stays_the_same_when_the_shape_changes(cx: &mut TestAppContext) {
    let screen = open(on_a_known_monitor(), vec![rust()], cx).await;
    let mut view = screen.window(cx);
    view.press("copy-launch-options");
    let line = clipboard(cx).unwrap();
    assert!(line.ends_with(" launch --steam-app-id 252490 -- %command%"));
    assert!(view.says_exactly(&line));
    view.press("scaling-Fill");
    view.press("copy-launch-options");
    assert_eq!(clipboard(cx), Some(line));
}

#[gpui::test]
async fn standalone_arguments_are_edited_one_at_a_time(cx: &mut TestAppContext) {
    let mut game = rust();
    game.game.steam_app_id = None;
    game.game.launch = Some(Box::new(stretchedx_lib::domain::profile::LaunchProgram {
        path: std::env::current_exe().unwrap(),
        arguments: vec![],
    }));
    let screen = open(on_a_known_monitor(), vec![game], cx).await;
    let mut view = screen.window(cx);
    assert!(view.says_exactly("Launch game"));
    view.press("add-argument");
    view.press("Argument 1");
    view.cx.simulate_input("two words");
    assert_eq!(
        saved(&screen, cx).await.game.launch.unwrap().arguments,
        ["two words"]
    );
}

#[gpui::test]
async fn the_launcher_gets_the_saved_id_and_a_missing_handler_leaves_the_program_alone(
    cx: &mut TestAppContext,
) {
    use std::sync::{Arc, Mutex};
    use stretchedx_lib::integrations::launchers::{Launcher, Target, unavailable};
    let mut game = rust();
    game.game.steam_app_id = None;
    let target = Target::new(Launcher::LutrisFlatpak, "123").unwrap();
    game.game.launcher = Some(Box::new(target.clone()));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let mut system = support::system();
    system.open_launcher = Arc::new(move |game, _| {
        seen.lock().unwrap().push(game.clone());
        Err(unavailable())
    });
    let screen = support::screen::open_with(system, on_a_known_monitor(), vec![game], cx).await;
    let mut view = screen.window(cx);
    assert!(view.says("Launch with Lutris (Flatpak)"));
    view.press("copy-prefix");
    assert!(view.says("Copied to the clipboard"));
    assert_eq!(clipboard(cx).unwrap(), RUST.trim_end_matches(" %command%"));
    view.press("launch-game");
    screen.see(cx, |v| v.says("Open the launcher")).await;
    assert_eq!(*calls.lock().unwrap(), [target]);
    assert!(saved(&screen, cx).await.game.launch.is_none());
}

#[gpui::test]
async fn a_direct_launch_override_can_be_removed_without_losing_the_game(cx: &mut TestAppContext) {
    use stretchedx_lib::integrations::launchers::{Launcher, Target};
    let mut game = rust();
    game.game.steam_app_id = None;
    game.game.launcher = Target::new(Launcher::HeroicEpic, "Quail").map(Box::new);
    game.game.launch = Some(Box::new(stretchedx_lib::domain::profile::LaunchProgram {
        path: std::env::current_exe().unwrap(),
        arguments: vec!["old".into()],
    }));
    let screen = open(on_a_known_monitor(), vec![game.clone()], cx).await;
    let mut view = screen.window(cx);
    assert!(view.says("Launch with Heroic · Epic instead"));
    view.press("use-launcher");
    assert!(view.has("copy-prefix"));
    let after = saved(&screen, cx).await;
    assert!(after.game.launch.is_none());
    assert_eq!(after.game.launcher, game.game.launcher);
    assert_eq!(after.display_settings, game.display_settings);
    assert_eq!(
        after.game.executable_matchers,
        game.game.executable_matchers
    );
}

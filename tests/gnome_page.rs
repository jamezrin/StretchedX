//! The window where the monitor itself changes to a game's size, as on GNOME.

mod support;

use gpui::TestAppContext;
use stretchedx_lib::{
    app::{BackendDescriptor, BackendKind, FoundGames},
    domain::{BackendCapabilities, Display, DisplayMode, GameProfile, ScalingMode},
    ui::model::{Command, System},
};
use support::{
    FakeBackend, display, gamescope, profile,
    screen::{Screen, View, open_app, open_with},
    size,
};
use tempfile::TempDir;
use uuid::Uuid;

/// What the app can do around itself on Linux.
fn linux() -> System {
    System {
        set_autostart: |_| Ok(()),
        has_tray: false,
        exe_only: false,
        find_games: std::sync::Arc::new(FoundGames::default),
        ..System::default()
    }
}

fn descriptor(kind: BackendKind) -> Option<BackendDescriptor> {
    Some(BackendDescriptor {
        kind,
        name: "Here".into(),
    })
}

/// A monitor that is slower at the size of the game.
fn monitor() -> Display {
    let mut monitor = display("display-1", "LG UltraGear", &[(2560, 1440)]);
    let slower = [60_000, 120_000].map(|rate| DisplayMode::new(size(1920, 1440), rate).unwrap());
    monitor.available_modes.extend(slower);
    monitor
}

fn gnome() -> FakeBackend {
    FakeBackend {
        capabilities: Some(BackendCapabilities {
            scaling_fit: false,
            scaling_fill: false,
            scaling_integer: false,
            launch_wrapping: false,
            signal_follows_game: true,
            desktop_scale: true,
            other_monitors_off: true,
            follows_front: false,
            ..BackendCapabilities::all()
        }),
        descriptor: descriptor(BackendKind::Gnome),
        ..FakeBackend::with_displays(vec![monitor()])
    }
}

fn rust() -> GameProfile {
    let mut rust = profile(Uuid::new_v4(), "RustClient");
    rust.game.name = "Rust".into();
    rust.display_settings.refresh_rate_millihertz = Some(120_000);
    rust
}

fn saved(screen: &Screen) -> serde_json::Value {
    let file = screen.folder.path().join("settings.json");
    serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
}

#[gpui::test]
async fn a_game_only_gets_choices_that_gnome_has(cx: &mut TestAppContext) {
    let screen = open_with(linux(), gnome(), vec![rust()], cx).await;
    let mut view = screen.window(cx);

    assert!(view.has("scaling-Stretch") && !view.has("scaling-Fit"));
    // Nothing on the computer decides about the black bars.
    assert!(view.says("Your monitor does the stretching."));
    assert!(!view.says("graphics driver"));
    assert!(view.has("test") && view.has("switch-on-start"));
    // Nothing there tells which game is in front.
    assert!(!view.says("While it’s in front"));

    view.press("rate");
    let rates = view.all("ListBoxOption");
    assert_eq!(rates, ["60 Hz", "120 Hz", "System default"]);
    view.keys("escape");

    // The monitor gets the game's size, so there is no second one to choose.
    view.press("shape-Custom");
    assert!(view.has("game-size") && !view.has("screen-size"));
    // GNOME only switches to sizes that it lists.
    assert!(!view.has("Type a game size or shape"));
    view.press("shape-Native");
    assert!(!view.says("Your monitor does the stretching."));
}

#[gpui::test]
async fn a_native_programs_typed_name_stays_as_it_is(cx: &mut TestAppContext) {
    let screen = open_with(linux(), gnome(), vec![rust()], cx).await;
    let mut view = screen.window(cx);
    assert!(!view.says("Browse for its .exe"));

    view.press("add-program");
    view.cx.simulate_input("RustDedicated");
    view.press("add-typed-program");

    screen.until(cx, |model| !model.saving()).await;
    let [game] = screen.on_disk().try_into().unwrap();
    assert_eq!(
        game.game.executable_matchers[0].executable_name,
        "RustClient"
    );
}

#[gpui::test]
async fn turning_off_the_other_monitors_needs_others(cx: &mut TestAppContext) {
    let alone = open_with(linux(), gnome(), vec![rust()], cx).await;
    assert!(!alone.window(cx).has("other-monitors-off"));
    alone
        .window(cx)
        .cx
        .update(|window, _| window.remove_window());

    let second = display("tv", "LG TV", &[(3840, 2160)]);
    let backend = gnome();
    backend.connect(vec![monitor(), second]);
    let screen = open_with(linux(), backend.clone(), vec![rust()], cx).await;
    screen.window(cx).press("other-monitors-off");
    screen.until(cx, |model| !model.saving()).await;
    assert!(screen.on_disk()[0].display_settings.turn_off_other_monitors);

    // While they are off, the choice does not vanish.
    backend.connect(vec![monitor()]);
    screen.watch();
    screen.programs.start("RustClient");
    screen.until(cx, |model| model.displays().len() == 1).await;
    assert!(screen.window(cx).has("other-monitors-off"));
}

#[gpui::test]
async fn starting_at_sign_in_is_offered_while_there_is_something_to_watch(cx: &mut TestAppContext) {
    let screen = open_with(linux(), gnome(), vec![rust()], cx).await;
    let mut view = screen.window(cx);
    view.press("settings");
    assert_eq!(
        view.all("Switch"),
        [
            "Start when I sign in",
            "Keep running when I close the window"
        ]
    );

    view.press("start-at-sign-in");

    screen.until(cx, |model| !model.saving()).await;
    assert_eq!(saved(&screen)["startWithOs"], true);
}

/// Gamescope, with switching the monitor as a choice.
fn either() -> FakeBackend {
    FakeBackend {
        descriptor: descriptor(BackendKind::Gamescope),
        alternative: Some(Box::new(gnome())),
        ..gamescope(vec![monitor()])
    }
}

/// Goes from Gamescope to switching the monitor, in the settings as anyone would. A game's page may
/// not be open meanwhile: for a moment it would still ask for launch options.
async fn switch_the_monitor(screen: &Screen, cx: &mut TestAppContext) -> View {
    let mut view = screen.window(cx);
    view.press("settings");
    view.press("switch-desktop");
    let mut view = screen.see(cx, |view| view.has("run-unseen")).await;
    view.press("game-0");
    view
}

#[gpui::test]
async fn switching_the_monitor_can_be_chosen_without_a_restart(cx: &mut TestAppContext) {
    let screen = open_with(linux(), either(), vec![rust()], cx).await;
    let mut view = screen.window(cx);
    assert!(view.says("%command%") && !view.has("test"));
    view.press("settings");
    assert_eq!(
        view.all("Switch"),
        ["Switch my monitor instead of using Gamescope"]
    );

    view.press("switch-desktop");
    let mut view = screen.see(cx, |view| view.has("run-unseen")).await;
    assert_eq!(saved(&screen)["switchDesktop"], true);
    view.press("game-0");
    let mut view = screen.see(cx, |view| view.has("test")).await;
    assert!(!view.says("%command%") && view.has("keep-scale"));

    view.press("settings");
    view.press("switch-desktop");
    let mut view = screen.see(cx, |view| !view.has("run-unseen")).await;
    view.press("game-0");
    assert!(view.says("%command%"));
}

#[gpui::test]
async fn a_changed_screen_has_to_come_back_before_the_way_changes(cx: &mut TestAppContext) {
    let screen = open_with(linux(), either(), vec![rust()], cx).await;
    switch_the_monitor(&screen, cx).await;
    screen.watch();
    screen.programs.start("RustClient");
    let mut view = screen.see(cx, |view| view.has("restore")).await;

    view.press("settings");
    view.press("switch-desktop");

    let mut view = screen.see(cx, |view| view.has("problem")).await;
    assert!(view.says("Restore your desktop first, then try again."));
    assert_eq!(saved(&screen)["switchDesktop"], true);
    assert!(view.has("run-unseen"));
}

#[gpui::test]
async fn a_game_prepared_for_gamescope_is_watched_once_that_is_possible(cx: &mut TestAppContext) {
    let screen = open_with(linux(), either(), vec![rust()], cx).await;
    screen.window(cx).press("shape-Native");
    screen.until(cx, |model| !model.saving()).await;

    assert!(screen.on_disk()[0].enabled);
}

#[gpui::test]
async fn a_game_prepared_for_gamescope_only_needs_a_program_and_a_monitor(cx: &mut TestAppContext) {
    for monitor_first in [true, false] {
        let mut prepared = rust();
        prepared.game.executable_matchers.clear();
        prepared.enabled = false;
        // Gamescope draws on whichever monitor there is, and has scalings that GNOME has not.
        prepared.target_display_id.clear();
        prepared.display_settings.scaling_mode = ScalingMode::Fit;
        let switches = gnome();
        let backend = FakeBackend {
            alternative: Some(Box::new(switches.clone())),
            ..either()
        };
        let screen = open_with(linux(), backend, vec![prepared], cx).await;
        let mut view = switch_the_monitor(&screen, cx).await;

        // The extra automation row can put the program field below the fixed footer.
        view.cx
            .simulate_resize(gpui::size(gpui::px(984.), gpui::px(800.)));
        for monitor in [monitor_first, !monitor_first] {
            if monitor {
                view.press("monitor");
                view.press("monitor-0");
            } else {
                view.press("Program name");
                view.cx.simulate_input("RustClient");
                view.press("add-typed-program");
            }
            screen.until(cx, |model| !model.saving()).await;
            assert!(!view.has("problem"), "monitor first: {monitor_first}");
        }

        let [game] = screen.on_disk().try_into().unwrap();
        assert_eq!(game.target_display_id, "display-1");
        assert_eq!(
            game.game.executable_matchers[0].executable_name,
            "RustClient"
        );
        assert!(game.enabled);
        view.press("test");
        screen.until(cx, |model| model.countdown().is_some()).await;
        let shown = switches.applied.lock().unwrap()[0].clone();
        assert_eq!(shown.game_resolution, size(1920, 1440));
        assert_eq!(shown.scaling_mode, ScalingMode::Stretch);
        view.cx.update(|window, _| window.remove_window());
    }
}

#[gpui::test]
async fn a_scaling_chosen_for_gamescope_has_to_be_chosen_again(cx: &mut TestAppContext) {
    const MISSING: &str = "This game’s scaling isn’t available here. Choose another one.";
    // Also at the monitor's own size, where nothing is scaled.
    for native in [false, true] {
        let mut prepared = rust();
        prepared.display_settings.scaling_mode = ScalingMode::Fit;
        if native {
            prepared.display_settings.game_resolution = size(2560, 1440);
            prepared.display_settings.refresh_rate_millihertz = None;
        }
        let screen = open_with(linux(), either(), vec![prepared], cx).await;
        assert!(!screen.window(cx).says(MISSING));
        let mut view = switch_the_monitor(&screen, cx).await;
        let stretch = |view: &mut View| {
            let nodes = view.nodes();
            let stretch = nodes.iter().find(|node| node.text == "Stretch");
            stretch.expect("there is no Stretch").on
        };
        assert!(view.says(MISSING) && !stretch(&mut view));

        // It does not stand in the way of anything else.
        view.press("switch-on-start");
        screen.until(cx, |model| !model.saving()).await;
        assert!(!view.has("problem"));
        assert!(screen.on_disk()[0].paused());

        view.press("scaling-Stretch");
        screen.until(cx, |model| !model.saving()).await;
        assert!(!view.says(MISSING) && stretch(&mut view));
        let saved = &screen.on_disk()[0].display_settings;
        assert_eq!(saved.scaling_mode, ScalingMode::Stretch);
        view.cx.update(|window, _| window.remove_window());
    }
}

#[gpui::test]
async fn keeping_the_desktops_scale_is_saved_for_the_game(cx: &mut TestAppContext) {
    let screen = open_with(linux(), gnome(), vec![rust()], cx).await;
    assert!(!screen.on_disk()[0].display_settings.keep_desktop_scale);

    screen.window(cx).press("keep-scale");

    screen.until(cx, |model| !model.saving()).await;
    assert!(screen.on_disk()[0].display_settings.keep_desktop_scale);
}

#[gpui::test]
async fn closing_the_window_quits_unless_someone_wants_it_to_go_on(cx: &mut TestAppContext) {
    let never = usize::MAX;
    let quits = open_app(
        TempDir::new().unwrap(),
        linux(),
        gnome(),
        vec![rust()],
        never,
        cx,
    )
    .await;
    quits.window(cx).cx.simulate_close();
    quits.wait(cx, |_| quits.service.shutdown_complete()).await;
    quits
        .window(cx)
        .cx
        .update(|window, _| window.remove_window());

    let stays = open_app(
        TempDir::new().unwrap(),
        linux(),
        gnome(),
        vec![rust()],
        never,
        cx,
    )
    .await;
    let mut view = stays.window(cx);
    view.press("settings");
    view.press("run-unseen");
    stays.until(cx, |model| !model.saving()).await;
    stays.window(cx).cx.simulate_close();
    stays.wait(cx, |cx| cx.windows().is_empty()).await;
    assert!(!stays.service.shutdown_complete());

    // Opening it again shows the window.
    stays.send(Command::Show(None), cx);
    stays.wait(cx, |cx| !cx.windows().is_empty()).await;
}

#[gpui::test]
async fn a_missing_gamescope_points_to_the_other_way(cx: &mut TestAppContext) {
    let backend = FakeBackend {
        capabilities: Some(BackendCapabilities::none()),
        descriptor: descriptor(BackendKind::Unsupported),
        alternative: Some(Box::new(gnome())),
        ..FakeBackend::default()
    };
    let screen = open_with(linux(), backend, Vec::new(), cx).await;
    let mut view = screen.window(cx);

    assert!(view.says("Or let Stretched X switch your monitor instead: turn that on in Settings."));
    view.press("settings");
    assert!(view.has("switch-desktop"));
}

#[gpui::test]
async fn a_game_can_be_paused_where_the_monitor_is_switched(cx: &mut TestAppContext) {
    let screen = open_with(linux(), gnome(), vec![rust()], cx).await;
    let mut view = screen.window(cx);

    view.right_click("game-0");
    view.press("menu-pause-game");

    assert_eq!(view.the("Status"), "No games to watch");
    screen.until(cx, |model| !model.saving()).await;
    assert!(screen.on_disk()[0].paused());
    let mut view = screen.window(cx);
    view.press("pause-game");
    assert_eq!(view.the("Status"), "Watching for 1 game");
}

#[gpui::test]
async fn copying_checks_the_refresh_rate_at_the_size_the_game_uses(cx: &mut TestAppContext) {
    let source = rust();
    let mut faster = profile(Uuid::new_v4(), "Other");
    faster.display_settings.refresh_rate_millihertz = Some(144_000);
    let screen = open_with(linux(), gnome(), vec![source.clone(), faster], cx).await;
    screen.model.read_with(cx, |model, _| {
        assert_eq!(model.copy_sources().collect::<Vec<_>>(), [&source]);
    });
}

#[gpui::test]
async fn persistent_switching_needs_its_own_confirmation(cx: &mut TestAppContext) {
    let mut backend = either();
    let alternative = backend.alternative.as_mut().unwrap();
    alternative.descriptor = descriptor(BackendKind::Plasma);
    alternative
        .capabilities
        .as_mut()
        .unwrap()
        .other_monitors_off = false;
    let screen = open_with(linux(), backend, vec![rust()], cx).await;
    let mut view = screen.window(cx);
    view.press("settings");
    view.press("switch-desktop");
    assert!(view.says("KDE saves display changes to disk"));
    view.keys("escape");
    assert!(!view.has("run-unseen"));
    view.press("switch-desktop");
    view.press("confirm-switch");
    let mut view = screen.see(cx, |view| view.has("run-unseen")).await;
    assert_eq!(saved(&screen)["switchPlasma"], true);
    assert_eq!(saved(&screen)["switchDesktop"], false);
    view.press("switch-desktop");
    screen.see(cx, |view| !view.has("run-unseen")).await;
}

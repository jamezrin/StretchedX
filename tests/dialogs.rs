//! Questions that have to be answered first, and the help with stretching.

mod support;

use gpui::TestAppContext;
use stretchedx_lib::{
    app::AppPaths,
    domain::{GameProfile, GpuVendor},
    storage::RecoveryJournal,
    ui::model::Command,
};
use support::{
    FakeBackend, display, profile,
    screen::{Screen, View, open, open_in},
    snapshot,
};
use tempfile::TempDir;
use uuid::Uuid;

const RESTORED: &str = "restore:Desktop before Stretched X";

fn game(name: &str) -> GameProfile {
    let mut game = profile(Uuid::new_v4(), "game.exe");
    game.game.name = name.into();
    game
}

/// The window can be active, as it is when someone uses it.
fn window(screen: &Screen, cx: &mut TestAppContext) -> View {
    let mut view = screen.window(cx);
    view.cx.update(|window, _| window.activate_window());
    view
}

async fn testing(backend: &FakeBackend, cx: &mut TestAppContext) -> (Screen, View) {
    let screen = open(backend.clone(), vec![game("Rust")], cx).await;
    window(&screen, cx).press("test");
    let view = screen.see(cx, |view| view.has("dialog")).await;
    (screen, view)
}

/// What the question says. How fast it counts depends on how busy the computer is.
fn seconds_left(view: &mut View) -> u8 {
    let said = view.the("Timer");
    let left = said
        .strip_prefix("Your desktop comes back in ")
        .and_then(|rest| rest.strip_suffix(" seconds."));
    left.and_then(|left| left.parse().ok())
        .unwrap_or_else(|| panic!("{said}"))
}

#[gpui::test]
async fn a_test_counts_down_and_goes_back_on_request(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let (screen, mut view) = testing(&backend, cx).await;

    assert_eq!(view.the("AlertDialog"), "Testing Rust’s settings");
    let first = seconds_left(&mut view);
    assert!(first <= 15);
    assert_eq!(view.focus(), "Go back now");
    let mut view = screen.see(cx, |view| seconds_left(view) < first).await;
    assert_eq!(backend.count(RESTORED), 0);

    view.keys("enter");

    let mut view = screen.see(cx, |view| !view.has("dialog")).await;
    assert_eq!(backend.count(RESTORED), 1);
    assert_eq!(view.focus(), "Test for 15 seconds");
}

#[gpui::test]
async fn escape_during_a_test_goes_back(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let (screen, mut view) = testing(&backend, cx).await;

    view.keys("escape");

    screen.see(cx, |view| !view.has("dialog")).await;
    assert_eq!(backend.count(RESTORED), 1);
}

#[gpui::test]
async fn a_test_cannot_be_left_on(cx: &mut TestAppContext) {
    let (_screen, mut view) = testing(&FakeBackend::default(), cx).await;

    assert!(!view.has("keep-test"));
    // Nothing else is within reach of the keyboard.
    view.keys("tab");
    assert_eq!(view.focus(), "Go back now");
}

#[gpui::test]
async fn a_test_that_cannot_be_ended_stays_open_and_says_why(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let (screen, mut view) = testing(&backend, cx).await;
    backend.fail_restore();

    view.press("end-test");

    let why = "Stretched X couldn’t put your desktop back. Try again, or keep it as it is.";
    let mut view = screen.see(cx, |view| view.says(why)).await;
    assert!(view.has("dialog"));
    assert!(!view.says("Your desktop comes back in"));

    backend.allow_restore();
    view.press("end-test");
    screen.see(cx, |view| !view.has("dialog")).await;
    assert_eq!(backend.count(RESTORED), 2);
}

/// Otherwise the question would cover the page for good.
#[gpui::test]
async fn a_test_that_cannot_be_ended_can_be_left_for_later(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let (screen, mut view) = testing(&backend, cx).await;
    backend.fail_restore();
    view.press("end-test");
    let mut view = screen.see(cx, |view| view.has("keep-test")).await;

    view.keys("tab");
    assert_eq!(view.focus(), "Keep it");
    view.keys("tab");
    assert_eq!(view.focus(), "Go back now");
    view.press("keep-test");

    let mut view = screen.see(cx, |view| !view.has("dialog")).await;
    assert_eq!(view.the("Status"), "Desktop not restored");
    backend.allow_restore();
    view.press("restore");
    screen.see(cx, |view| !view.has("restore")).await;
}

#[gpui::test]
async fn the_question_is_there_again_after_reopening_the_window_mid_test(cx: &mut TestAppContext) {
    let (screen, _) = testing(&FakeBackend::default(), cx).await;

    screen.send(Command::CloseWindow, cx);
    screen.wait(cx, |cx| cx.windows().is_empty()).await;
    screen.send(Command::Show(None), cx);

    let mut view = screen.see(cx, |view| view.has("dialog")).await;
    assert_eq!(view.focus(), "Go back now");
}

#[gpui::test]
async fn nothing_but_an_answer_ends_a_test(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let (_screen, mut view) = testing(&backend, cx).await;

    view.keys("ctrl-,");

    assert!(view.has("dialog"));
    assert_eq!(backend.count(RESTORED), 0);
}

#[gpui::test]
async fn removing_a_game_asks_first(cx: &mut TestAppContext) {
    let games = vec![game("Rust"), game("Apex Legends")];
    let screen = open(FakeBackend::default(), games.clone(), cx).await;
    let mut view = window(&screen, cx);

    view.press("remove-game");
    assert_eq!(view.the("AlertDialog"), "Remove Rust?");
    let about = "Stretched X stops switching your screen for it. The game itself stays installed.";
    assert!(view.says_exactly(about));
    // The button that changes nothing.
    assert_eq!(view.focus(), "Keep");
    view.keys("enter");
    assert!(!view.has("dialog"));
    assert_eq!(view.focus(), "Remove game");
    assert_eq!(screen.on_disk(), games);

    view.press("remove-game");
    view.press("confirm-removal");

    let mut view = screen.see(cx, |view| !view.has("dialog")).await;
    assert_eq!(view.the("Heading"), "Apex Legends");
    assert_eq!(screen.on_disk(), games[1..]);
}

#[gpui::test]
async fn a_right_click_in_the_list_removes_that_game(cx: &mut TestAppContext) {
    let games = vec![game("Rust"), game("Apex Legends")];
    let screen = open(FakeBackend::default(), games.clone(), cx).await;
    let mut view = window(&screen, cx);

    view.right_click("game-1");
    assert_eq!(view.all("MenuItem"), ["Pause game", "Remove game"]);
    // It is about the game under the pointer, and the open one stays open.
    assert_eq!(view.the("Heading"), "Rust");
    view.right_click("status");
    assert!(view.all("MenuItem").is_empty());
    assert_eq!(view.focus(), "Apex Legends");

    view.right_click("game-1");
    view.keys("down down enter");
    assert!(view.all("MenuItem").is_empty());
    assert_eq!(view.the("AlertDialog"), "Remove Apex Legends?");
    view.keys("escape");
    assert_eq!(view.focus(), "Apex Legends");
    assert_eq!(screen.on_disk(), games);

    view.right_click("game-1");
    view.press("menu-remove-game");
    view.press("confirm-removal");

    let mut view = screen.see(cx, |view| !view.has("dialog")).await;
    assert_eq!(view.the("Heading"), "Rust");
    assert_eq!(screen.on_disk(), games[..1]);
}

#[gpui::test]
async fn a_right_click_in_the_list_pauses_that_game(cx: &mut TestAppContext) {
    let mut apex = game("Apex Legends");
    apex.game.executable_matchers[0].executable_name = "r5apex.exe".into();
    let backend = FakeBackend::default();
    let screen = open(backend.clone(), vec![game("Rust"), apex], cx).await;
    screen.watch();
    let mut view = window(&screen, cx);

    view.right_click("game-1");
    view.press("menu-pause-game");

    assert!(view.all("MenuItem").is_empty());
    // The open game stays open and is still watched.
    assert_eq!(view.the("Heading"), "Rust");
    assert_eq!(view.the("Status"), "Watching for 1 game");
    screen
        .wait(cx, |_| {
            let games = screen.on_disk();
            !games[0].paused() && games[1].paused()
        })
        .await;

    // Both start, and only the one that is not paused gets the screen.
    screen.programs.start("r5apex.exe");
    screen.programs.start("game.exe");
    let mut view = screen.see(cx, |view| view.has("restore")).await;
    assert_eq!(view.the("Status"), "Rust is running");

    view.right_click("game-1");
    assert_eq!(view.all("MenuItem"), ["Resume game", "Remove game"]);
    view.press("menu-pause-game");
    screen.wait(cx, |_| !screen.on_disk()[1].paused()).await;
}

#[gpui::test]
async fn a_running_game_cannot_be_paused_or_removed_from_the_list(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), vec![game("Rust")], cx).await;
    screen.watch();
    screen.programs.start("game.exe");
    let mut view = screen.see(cx, |view| view.has("restore")).await;

    view.right_click("game-0");
    view.press("menu-pause-game");
    view.press("menu-remove-game");

    assert_eq!(view.all("MenuItem"), ["Pause game", "Remove game"]);
    assert!(!view.has("dialog"));
    assert!(!screen.on_disk()[0].paused());
}

#[gpui::test]
async fn a_failed_removal_stays_open_and_says_why(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), vec![game("Rust")], cx).await;
    let mut view = window(&screen, cx);
    // A folder in its place can be neither read nor replaced.
    let file = screen.folder.path().join("profiles.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("in the way")).unwrap();

    view.press("remove-game");
    view.press("confirm-removal");

    let mut view = screen.see(cx, |view| view.has("problem")).await;
    assert_eq!(view.the("AlertDialog"), "Remove Rust?");
    let (problem, dialog) = (
        view.place("problem").unwrap(),
        view.place("dialog").unwrap(),
    );
    assert!(!problem.intersects(&dialog));
    assert!(view.says_exactly("Rust"));
    // It can be tried again.
    std::fs::remove_dir_all(&file).unwrap();
    view.press("confirm-removal");
    let mut view = screen.see(cx, |view| !view.has("dialog")).await;
    assert!(view.says("No games yet"));
}

#[gpui::test]
async fn the_stretch_help_covers_nvidia_and_amd(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), vec![game("Rust")], cx).await;
    let mut view = window(&screen, cx);

    view.press("show-stretch-help");

    assert_eq!(view.the("Dialog"), "Turn on full-screen scaling");
    for text in [
        "NVIDIA: open NVIDIA Control Panel, then “Adjust desktop size and position”. Choose “Full-screen” and perform scaling on the GPU.",
        "AMD: open AMD Software, then Settings and Display. Turn on GPU Scaling and choose “Full panel”.",
        "Other graphics cards have a similar display scaling setting.",
    ] {
        assert!(view.says_exactly(text), "{text}");
    }
    assert_eq!(view.focus(), "Close");
    view.keys("escape");
    assert!(!view.has("dialog"));
    assert_eq!(view.focus(), "Show me how");
}

/// The monitor of [`game`] on a card of this vendor.
fn on_a_card_by(vendor: GpuVendor) -> FakeBackend {
    let mut monitor = display("display-1", "LG UltraGear", &[(2560, 1440), (1920, 1440)]);
    monitor.scaling_driver = Some(vendor);
    FakeBackend::with_displays(vec![monitor])
}

#[gpui::test]
async fn stretched_x_turns_on_scaling_for_those_who_ask(cx: &mut TestAppContext) {
    let backend = on_a_card_by(GpuVendor::Nvidia);
    let screen = open(backend, vec![game("Rust")], cx).await;
    let mut view = window(&screen, cx);
    assert!(!screen.on_disk()[0].display_settings.use_driver_scaling);

    view.press("use-driver-scaling");

    assert!(!view.has("dialog"));
    assert_eq!(view.focus(), "Turn on full-screen scaling");
    assert!(view.says(
        "Stretch needs this in your NVIDIA driver. Your own setting comes back with your desktop."
    ));
    cx.run_until_parked();
    screen.until(cx, |model| !model.saving()).await;
    assert!(screen.on_disk()[0].display_settings.use_driver_scaling);
}

#[gpui::test]
async fn a_driver_that_stretches_already_is_not_said_to_need_it(cx: &mut TestAppContext) {
    const ALREADY: &str =
        "This is already on in your NVIDIA driver, so nothing has to change there.";
    let mut monitor = display("display-1", "LG UltraGear", &[(2560, 1440), (1920, 1440)]);
    monitor.scaling_driver = Some(GpuVendor::Nvidia);
    monitor.scaling_on = true;
    let backend = FakeBackend::with_displays(vec![monitor]);
    let screen = open(backend, vec![game("Rust")], cx).await;
    let mut view = window(&screen, cx);

    assert!(view.says(ALREADY) && !view.says("Stretch needs this"));
    assert!(view.has("use-driver-scaling"));

    // While a game's settings are on, it may be Stretched X that turned it on.
    view.press("test");
    screen.until(cx, |model| model.countdown().is_some()).await;
    assert!(!view.says(ALREADY) && view.says("Stretch needs this"));
}

#[gpui::test]
async fn scaling_can_still_be_turned_on_by_hand(cx: &mut TestAppContext) {
    let screen = open(on_a_card_by(GpuVendor::Nvidia), vec![game("Rust")], cx).await;
    let mut view = window(&screen, cx);

    view.press("show-stretch-help");

    assert_eq!(view.the("Dialog"), "Turn on full-screen scaling");
    assert!(view.says("NVIDIA: open") && !view.says("AMD"));
    view.keys("escape");
    assert_eq!(view.focus(), "Change manually");
}

#[gpui::test]
async fn people_with_an_amd_card_are_asked_for_help(cx: &mut TestAppContext) {
    let screen = open(on_a_card_by(GpuVendor::Amd), vec![game("Rust")], cx).await;
    let mut view = window(&screen, cx);

    assert!(view.says("experimental on AMD") && view.says("please say whether it works"));
    view.press("report-amd");
    let opened = view.cx.opened_url().unwrap();
    assert!(opened.ends_with("template=amd-scaling.yml"), "{opened}");
    view.press("show-stretch-help");
    assert!(view.says("AMD: open") && !view.says("NVIDIA"));
}

const DOES_NOT_FIT: &str = "Stretched X can’t put your desktop back";

/// The app after a game was played on monitors that are no longer connected.
async fn undocked(backend: &FakeBackend, cx: &mut TestAppContext) -> Screen {
    let folder = TempDir::new().unwrap();
    RecoveryJournal::new(AppPaths::in_directory(folder.path()).recovery_path())
        .write(&snapshot("Desktop before Stretched X"))
        .unwrap();
    backend.change_monitors(true);
    open_in(folder, backend.clone(), vec![game("Rust")], 0, cx).await
}

#[gpui::test]
async fn a_desktop_that_fits_other_monitors_can_be_tried_again(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let screen = undocked(&backend, cx).await;

    window(&screen, cx).press("restore");

    let mut view = screen.see(cx, |view| view.has("dialog")).await;
    assert_eq!(view.the("AlertDialog"), DOES_NOT_FIT);
    assert!(view.says_exactly("Some saved settings are unavailable. Check that the same monitors are connected and still support those settings, then try again or keep your screen as it is."));
    assert_eq!(view.focus(), "Try again");
    view.press("restore-again");
    screen.wait(cx, |_| backend.count(RESTORED) == 2).await;
    assert!(screen.window(cx).has("dialog"));

    backend.change_monitors(false);
    screen.window(cx).press("restore-again");

    let mut view = screen.see(cx, |view| !view.has("dialog")).await;
    assert!(!view.has("restore"));
    assert_eq!(view.the("Status"), "Watching for 1 game");
}

#[gpui::test]
async fn a_screen_can_be_kept_when_the_monitors_changed(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let screen = undocked(&backend, cx).await;
    window(&screen, cx).press("restore");
    let mut view = screen.see(cx, |view| view.has("dialog")).await;

    view.press("keep-desktop");

    let mut view = screen.see(cx, |view| !view.has("dialog")).await;
    assert!(!view.has("restore"));
    assert_eq!(view.the("Status"), "Watching for 1 game");
    assert_eq!(backend.count(RESTORED), 1);
}

#[gpui::test]
async fn changed_monitors_are_asked_about_each_time(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let screen = undocked(&backend, cx).await;
    window(&screen, cx).press("restore");
    let mut view = screen.see(cx, |view| view.has("dialog")).await;
    view.press("keep-desktop");
    screen.see(cx, |view| !view.has("dialog")).await;

    screen.watch();
    screen.programs.start("game.exe");
    let mut view = screen.see(cx, |view| view.has("restore")).await;
    view.press("restore");

    let mut view = screen.see(cx, |view| view.has("dialog")).await;
    assert_eq!(view.the("AlertDialog"), DOES_NOT_FIT);
}

#[gpui::test]
async fn the_question_about_other_monitors_waits_for_its_turn(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let screen = undocked(&backend, cx).await;
    let mut view = window(&screen, cx);
    view.press("add-game");
    assert_eq!(view.the("Dialog"), "Add game");

    // From the icon next to the clock.
    screen.send(Command::Restore, cx);
    screen
        .until(cx, |model| model.status().unwrap().restore_failed)
        .await;

    let mut view = screen.window(cx);
    assert_eq!(view.the("Dialog"), "Add game");
    view.keys("escape");
    let mut view = screen.see(cx, |view| !view.has("dialog")).await;
    // The button asks at once, and Escape puts it off.
    view.press("restore");
    assert_eq!(view.the("AlertDialog"), DOES_NOT_FIT);
    assert_eq!(backend.count(RESTORED), 1);
    view.keys("escape");
    assert!(!view.has("dialog"));
    screen.send(Command::Restore, cx);
    screen.wait(cx, |_| backend.count(RESTORED) == 2).await;
    assert!(!screen.window(cx).has("dialog"));
}

#[gpui::test]
async fn previewing_a_preset_never_changes_the_screen_or_the_saved_game(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let mut rust = game("Rust");
    rust.preset_name = "Competitive".into();
    let screen = open(backend.clone(), vec![rust.clone()], cx).await;
    let mut view = window(&screen, cx);
    view.cx
        .simulate_resize(gpui::size(gpui::px(760.), gpui::px(520.)));
    view.press("preview");
    assert_eq!(view.the("Dialog"), "What will change?");
    assert_eq!(view.focus(), "Close");
    assert!(view.says_exactly("Rust · Competitive · Test Display"));
    assert!(view.says_exactly("Desktop"));
    assert!(view.says_exactly("Requested"));
    assert!(view.says_exactly("1920 × 1440"));
    assert!(view.place("preview-test").unwrap().bottom() <= gpui::px(520.));
    view.keys("escape");
    assert!(!view.has("dialog"));
    assert_eq!(view.focus(), "Preview");
    assert!(backend.calls().is_empty());
    assert_eq!(screen.on_disk(), [rust]);
}

#[gpui::test]
async fn testing_from_the_preview_uses_the_same_countdown_and_restores_the_desktop(
    cx: &mut TestAppContext,
) {
    let backend = FakeBackend::default();
    let screen = open(backend.clone(), vec![game("Rust")], cx).await;
    let mut view = window(&screen, cx);
    view.press("preview");
    view.keys("tab");
    assert_eq!(view.focus(), "Test for 15 seconds");
    view.keys("enter");
    let mut view = screen
        .see(cx, |v| v.has("time-left") || !v.all("Timer").is_empty())
        .await;
    assert!(seconds_left(&mut view) <= 15);
    view.keys("escape");
    screen.see(cx, |v| !v.has("dialog")).await;
    assert_eq!(backend.count(RESTORED), 1);
}

#[gpui::test]
async fn disconnecting_the_monitor_invalidates_the_open_preview(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let screen = open(backend.clone(), vec![game("Rust")], cx).await;
    let mut view = window(&screen, cx);
    view.press("preview");
    view.cx.deactivate_window();
    backend.connect(Vec::new());
    view.cx.update(|window, _| window.activate_window());
    let mut view = screen
        .see(cx, |v| v.says("This preview is no longer available"))
        .await;
    assert!(!view.has("preview-test"));
    view.keys("enter");
    assert!(!view.has("dialog"));
    assert!(backend.calls().is_empty());
}

#[gpui::test]
async fn the_keyboard_can_create_a_shortcut_for_default_after_its_id_is_saved(
    cx: &mut TestAppContext,
) {
    use std::sync::{Arc, Mutex};
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let output = recorded.clone();
    let mut system = support::system();
    system.create_shortcut = Some(Arc::new(move |program, shortcut| {
        assert_eq!(program, std::env::current_exe().unwrap());
        output
            .lock()
            .unwrap()
            .push((shortcut.name.clone(), shortcut.profile, shortcut.preset));
        Ok(())
    }));
    let rust = game("Rust");
    let id = rust.id;
    let screen = support::screen::open_with(system, FakeBackend::default(), vec![rust], cx).await;
    let mut view = window(&screen, cx);
    view.press("presets");
    for _ in 0..8 {
        view.keys("tab");
        if view.focus() == "Create desktop shortcut" {
            break;
        }
    }
    assert_eq!(view.focus(), "Create desktop shortcut");
    view.keys("enter");
    screen
        .see(cx, |view| view.says("Desktop shortcut created"))
        .await;
    let saved = screen.on_disk();
    assert_eq!(
        *recorded.lock().unwrap(),
        [(
            "Rust – Default".to_string(),
            id,
            saved[0].preset_id.unwrap()
        )]
    );
}

#[gpui::test]
async fn a_denied_desktop_write_is_explained_in_the_dialog(cx: &mut TestAppContext) {
    let mut system = support::system();
    system.create_shortcut = Some(std::sync::Arc::new(|_, _| {
        Err(std::io::ErrorKind::PermissionDenied.into())
    }));
    let screen =
        support::screen::open_with(system, FakeBackend::default(), vec![game("Rust")], cx).await;
    let mut view = window(&screen, cx);
    view.press("presets");
    view.press("preset-shortcut");
    screen
        .see(cx, |view| {
            view.says("Check that you can save files on your desktop")
        })
        .await;
}

//! Questions that have to be answered first, and the help with stretching.

mod support;

use gpui::TestAppContext;
use stretchedx_lib::{domain::GameProfile, ui::model::Command};
use support::{
    FakeBackend, profile,
    screen::{Screen, View, open},
};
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
        .and_then(|rest| rest.strip_suffix(" seconds unless you keep it."));
    left.and_then(|left| left.parse().ok())
        .unwrap_or_else(|| panic!("{said}"))
}

#[gpui::test]
async fn a_test_counts_down_and_goes_back_on_request(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let (screen, mut view) = testing(&backend, cx).await;

    assert_eq!(view.the("AlertDialog"), "Does this look right?");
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
async fn keeping_a_test_closes_the_question(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let (screen, mut view) = testing(&backend, cx).await;

    // Both buttons are within reach of the keyboard, and nothing else is.
    view.keys("tab");
    assert_eq!(view.focus(), "Keep it");
    view.keys("tab");
    assert_eq!(view.focus(), "Go back now");
    view.press("keep-test");

    let mut view = screen.see(cx, |view| !view.has("dialog")).await;
    assert_eq!(backend.count(RESTORED), 0);
    assert!(view.has("restore"));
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

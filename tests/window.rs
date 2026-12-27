//! What the window shows and does.

mod support;

use std::{sync::atomic::Ordering, time::Duration};

use gpui::{Bounds, Pixels, SystemNotificationResponse, TestAppContext, px, size as area};
use stretchedx_lib::{app::AppPaths, domain::GameProfile, ui::model::Command};
use support::{
    FakeBackend, profile,
    screen::{Screen, View, open, open_in},
};
use tempfile::TempDir;
use uuid::Uuid;

fn game(name: &str) -> GameProfile {
    let mut profile = profile(Uuid::new_v4(), "game.exe");
    profile.game.name = name.into();
    profile
}

/// Opens the app with a game that is running.
async fn open_playing(name: &str, cx: &mut TestAppContext) -> Screen {
    let screen = open(FakeBackend::default(), vec![game(name)], cx).await;
    screen.programs.start("game.exe");
    screen.watch();
    screen.until(cx, |model| !model.running().is_empty()).await;
    screen
}

#[gpui::test]
async fn restore_and_the_window_buttons_never_move(cx: &mut TestAppContext) {
    const FIXED: [&str; 4] = ["restore", "minimise", "maximise", "close"];
    let long = "Rust ".repeat(40);
    let mut places: Vec<Vec<Bounds<Pixels>>> = Vec::new();

    for name in ["Rust", &long, "モンスターハンターワイルズ"] {
        let screen = open_playing(name, cx).await;
        let mut found = Vec::new();
        for width in [984., 760.] {
            let mut window = screen.window(cx);
            window.cx.simulate_resize(area(px(width), px(520.)));
            assert_eq!(window.the("Status"), format!("{name} is running"));
            let status = window.place("status-text").unwrap();
            let restore = window.place("restore").unwrap();
            assert!(status.right() <= restore.left(), "{status:?} {restore:?}");
            found.extend(FIXED.map(|id| window.place(id).unwrap()));
            assert_eq!(found.last().unwrap().right().max(px(width)), px(width));
        }
        places.push(found);
        screen
            .window(cx)
            .cx
            .update(|window, _| window.remove_window());
    }

    assert_eq!(places[0], places[1]);
    assert_eq!(places[0], places[2]);
}

#[gpui::test]
async fn restore_shows_only_when_there_is_something_to_restore(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), vec![game("Rust")], cx).await;
    let mut window = screen.window(cx);
    assert_eq!(window.the("Status"), "Watching for 1 game");
    assert!(!window.has("restore"));

    screen.watch();
    screen.programs.start("game.exe");
    screen.see(cx, |window| window.has("restore")).await;

    screen.programs.stop("game.exe");
    let mut window = screen.see(cx, |window| !window.has("restore")).await;
    assert_eq!(window.the("Status"), "Watching for 1 game");
}

#[gpui::test]
async fn restore_puts_the_desktop_back(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let screen = open(backend.clone(), vec![game("Rust")], cx).await;
    screen.watch();
    screen.programs.start("game.exe");
    let mut window = screen.see(cx, |window| window.has("restore")).await;

    window.press("restore");

    screen.see(cx, |window| !window.has("restore")).await;
    assert_eq!(backend.count("restore:Desktop before Stretched X"), 1);
}

#[gpui::test]
async fn a_damaged_recovery_file_offers_to_start_watching_again(cx: &mut TestAppContext) {
    let folder = TempDir::new().unwrap();
    let recovery = AppPaths::in_directory(folder.path());
    std::fs::write(recovery.recovery_path(), "{ damaged").unwrap();
    let screen = open_in(folder, FakeBackend::default(), vec![game("Rust")], 0, cx).await;
    let mut window = screen.window(cx);
    assert_eq!(window.the("Status"), "Desktop not restored");
    assert!(
        window
            .all("Button")
            .contains(&"Start watching again".into())
    );

    screen.send(Command::RestoreShortcut, cx);
    assert!(recovery.recovery_path().exists());
    assert!(screen.window(cx).has("restore"));
    window.press("restore");

    let mut window = screen.see(cx, |window| !window.has("restore")).await;
    assert_eq!(window.the("Status"), "Watching for 1 game");
}

#[gpui::test]
async fn the_menu_opens_settings_and_quits(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), vec![game("Rust")], cx).await;
    let mut window = screen.window(cx);
    assert_ne!(window.the("Heading"), "Settings");

    window.press("app-menu");
    assert_eq!(
        window.all("MenuItem"),
        [
            "Restore desktop",
            "Pause for 15 minutes",
            "Pause for 1 hour",
            "Pause until resumed",
            "Settings",
            "Quit"
        ]
    );
    window.press("menu-settings");
    assert_eq!(window.the("Heading"), "Settings");
    assert!(window.all("MenuItem").is_empty());

    window.press("app-menu");
    window.press("menu-quit");
    screen
        .wait(cx, |_| screen.service.shutdown_complete())
        .await;
}

#[gpui::test]
async fn the_menu_works_with_the_keyboard(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), vec![game("Rust")], cx).await;
    let mut window = screen.window(cx);

    window.keys("tab");
    assert_eq!(window.focus(), "Stretched X");
    // Skip Restore desktop when there is nothing to restore.
    window.keys("enter down");
    assert_eq!(window.focus(), "Pause for 15 minutes");
    window.keys("down");
    assert_eq!(window.focus(), "Pause for 1 hour");
    window.keys("down");
    assert_eq!(window.focus(), "Pause until resumed");
    window.keys("down");
    assert_eq!(window.focus(), "Settings");
    window.keys("down");
    assert_eq!(window.focus(), "Quit");
    window.keys("down");
    assert_eq!(window.focus(), "Pause for 15 minutes");
    window.keys("up");
    assert_eq!(window.focus(), "Quit");

    window.keys("escape");
    assert!(window.all("MenuItem").is_empty());
    assert_eq!(window.focus(), "Stretched X");

    window.keys("enter up up enter");
    assert_eq!(window.the("Heading"), "Settings");
}

#[gpui::test]
async fn a_click_beside_the_menu_closes_it(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), vec![game("Rust")], cx).await;
    let mut window = screen.window(cx);

    window.press("app-menu");
    window.press("status");
    assert!(window.all("MenuItem").is_empty());
    assert_eq!(window.focus(), "Stretched X");

    window.press("app-menu");
    window.press("app-menu");
    assert!(window.all("MenuItem").is_empty());
}

#[gpui::test]
async fn shortcuts_work_wherever_the_focus_is(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), vec![game("Rust")], cx).await;
    let mut window = screen.window(cx);

    window.keys("ctrl-,");
    assert_eq!(window.the("Heading"), "Settings");
    window.keys("tab tab ctrl-q");
    screen
        .wait(cx, |_| screen.service.shutdown_complete())
        .await;
}

#[gpui::test]
async fn pausing_all_games_restores_the_desktop_and_keeps_each_games_preferences(
    cx: &mut TestAppContext,
) {
    let screen = open_playing("Rust", cx).await;
    let before = screen.on_disk();
    let mut window = screen.window(cx);
    window.press("app-menu");
    window.press("menu-pause-indefinite");
    let mut window = screen
        .see(cx, |window| window.the("Status") == "All games paused")
        .await;
    assert!(!window.has("restore"));
    assert!(window.all("MenuItem").is_empty());
    assert_eq!(screen.on_disk(), before);
    window.press("app-menu");
    assert_eq!(
        window.all("MenuItem"),
        ["Restore desktop", "Resume all games", "Settings", "Quit"]
    );
    window.press("menu-resume");
    screen
        .see(cx, |window| window.the("Status") != "All games paused")
        .await;
    assert_eq!(screen.on_disk(), before);
}

#[gpui::test]
async fn a_timed_pause_shows_when_it_ends_and_can_be_ended_early_by_keyboard(
    cx: &mut TestAppContext,
) {
    let screen = open(FakeBackend::default(), vec![game("Rust")], cx).await;
    let mut window = screen.window(cx);
    window.keys("tab enter down enter");
    let mut window = screen
        .see(cx, |window| {
            window.the("Status").starts_with("Paused until ")
        })
        .await;
    assert_eq!(window.focus(), "Stretched X");
    window.keys("enter down");
    assert_eq!(window.focus(), "Resume all games");
    window.keys("enter");
    screen
        .see(cx, |window| window.the("Status") == "Watching for 1 game")
        .await;
}

#[gpui::test]
async fn hiding_and_showing_keeps_page_game_and_size(cx: &mut TestAppContext) {
    let games = vec![game("Rust"), game("Counter-Strike 2")];
    let second = games[1].id;
    let screen = open(FakeBackend::default(), games, cx).await;
    screen
        .model
        .update(cx, |model, cx| model.select(second, cx));
    let mut window = screen.window(cx);
    window.keys("ctrl-,");
    window.cx.simulate_resize(area(px(810.), px(570.)));

    window.cx.simulate_close();
    screen.wait(cx, |cx| cx.windows().is_empty()).await;
    screen.send(Command::Show(None), cx);

    let mut window = screen.see(cx, |_| true).await;
    assert_eq!(window.the("Heading"), "Settings");
    let size = window.cx.update(|window, _| window.viewport_size());
    assert_eq!(size, area(px(810.), px(570.)));
    assert_eq!(
        screen
            .model
            .read_with(cx, |model, _| model.selected().unwrap().id),
        second
    );
}

#[gpui::test]
async fn closing_quits_without_a_tray_and_hides_with_one(cx: &mut TestAppContext) {
    let folder = || TempDir::new().unwrap();
    let backend = FakeBackend::default;
    let never = open_in(folder(), backend(), vec![game("Rust")], usize::MAX, cx).await;
    never.window(cx).cx.simulate_close();
    never.wait(cx, |_| never.service.shutdown_complete()).await;
    never
        .window(cx)
        .cx
        .update(|window, _| window.remove_window());

    // The first try fails, as it does while Windows is still starting.
    let late = open_in(folder(), backend(), vec![game("Rust")], 1, cx).await;
    assert_eq!(late.tray.borrow().0, "");
    cx.executor().advance_clock(Duration::from_secs(2));
    assert_eq!(late.tray.borrow().0, "Watching for 1 game");
    late.window(cx).cx.simulate_close();
    late.wait(cx, |cx| cx.windows().is_empty()).await;
    assert!(!late.service.shutdown_complete());
}

#[gpui::test]
async fn closing_quits_when_the_setting_says_so(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), vec![game("Rust")], cx).await;
    screen.model.update(cx, |model, cx| {
        model.change_settings(|settings| settings.close_to_tray = false, cx);
    });
    screen.until(cx, |model| !model.saving()).await;

    let mut window = screen.window(cx);
    if cfg!(windows) {
        // Windows presses the button itself, and says so.
        window.cx.simulate_close();
    } else {
        window.press("close");
    }

    screen
        .wait(cx, |_| screen.service.shutdown_complete())
        .await;
}

#[gpui::test]
async fn a_refused_quit_opens_the_window_and_says_why(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let screen = open(backend.clone(), vec![game("Rust")], cx).await;
    screen.watch();
    screen.programs.start("game.exe");
    screen.see(cx, |window| window.has("restore")).await;
    screen.window(cx).cx.simulate_close();
    screen.wait(cx, |cx| cx.windows().is_empty()).await;
    backend.fail_restore();

    screen.send(Command::Quit, cx);

    let why = "Stretched X couldn’t put your desktop back, so it’s still open.";
    let mut window = screen.see(cx, |window| window.says(why)).await;
    window.press("dismiss-problem");
    assert!(!window.says(why));
}

#[gpui::test]
async fn the_tray_says_the_same_as_the_window(cx: &mut TestAppContext) {
    let screen = open_playing("Rust", cx).await;
    screen
        .wait(cx, |_| {
            *screen.tray.borrow() == ("Rust is running".into(), true)
        })
        .await;

    // An edit is told too, although nothing happened to the screen.
    screen.programs.stop("game.exe");
    screen.until(cx, |model| model.running().is_empty()).await;
    screen.model.update(cx, |model, cx| {
        model.edit(
            |game| game.automation_rules.apply_on_process_start = false,
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(*screen.tray.borrow(), ("No games to watch".into(), false));
}

#[gpui::test]
async fn a_failed_switch_notifies_only_when_nobody_is_looking(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    backend.fail_apply.store(true, Ordering::Release);
    let screen = open(backend, vec![game("Rust")], cx).await;
    screen.watch();
    let failed = |window: &mut View| window.says("Stretched X couldn’t switch for Rust.");

    screen.programs.start("game.exe");
    let mut window = screen.see(cx, failed).await;
    assert_eq!(cx.shown_system_notifications(), []);

    // The window is still open, behind the game.
    window.press("dismiss-problem");
    window.cx.deactivate_window();
    screen.programs.stop("game.exe");
    let polls = screen.programs.polls.load(Ordering::Acquire);
    screen
        .wait(cx, |_| {
            screen.programs.polls.load(Ordering::Acquire) > polls + 2
        })
        .await;
    screen.programs.start("game.exe");
    screen.see(cx, failed).await;
    let shown = cx.shown_system_notifications();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].title, "Couldn't switch for Rust");

    // Choosing the notification shows the window.
    screen.window(cx).cx.simulate_close();
    screen.wait(cx, |cx| cx.windows().is_empty()).await;
    cx.simulate_system_notification_response(SystemNotificationResponse {
        tag: shown[0].tag.clone(),
        action_id: None,
    });
    assert!(failed(&mut screen.see(cx, |_| true).await));
}

/// Signing out of Windows ends the app without asking and without waiting for the interface.
#[gpui::test]
async fn the_system_ending_the_app_still_saves_and_restores(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let [playing, mut other] = [game("Rust"), game("Quake")];
    other.game.executable_matchers[0].executable_name = "quake.exe".into();
    let id = other.id;
    let screen = open(backend.clone(), vec![playing, other], cx).await;
    screen.watch();
    screen.programs.start("game.exe");
    screen
        .until(cx, |model| {
            !model.status().unwrap().active_profile_ids.is_empty()
        })
        .await;
    screen.model.update(cx, |model, cx| {
        model.select(id, cx);
        model.edit(|game| game.game.name = "Quake II".into(), cx);
        model.change_settings(|settings| settings.close_to_tray = false, cx);
    });

    cx.quit();

    assert!(screen.service.shutdown_complete());
    assert_eq!(backend.count("restore:Desktop before Stretched X"), 1);
    assert_eq!(screen.on_disk()[1].game.name, "Quake II");
    let settings = std::fs::read_to_string(screen.folder.path().join("settings.json")).unwrap();
    assert!(settings.contains(r#""closeToTray": false"#), "{settings}");
}

#[gpui::test]
async fn the_saved_shortcut_restores_without_opening_a_window(cx: &mut TestAppContext) {
    use std::{cell::RefCell, rc::Rc};
    use stretchedx_lib::{settings::RestoreShortcut, ui::model::System};
    let folder = TempDir::new().unwrap();
    let paths = AppPaths::in_directory(folder.path());
    std::fs::write(
        paths.settings_path(),
        r#"{"restoreShortcut":"ctrlAltR","watcherPollIntervalMs":100}"#,
    )
    .unwrap();
    let key = Rc::new(RefCell::new(None));
    let pressed = key.clone();
    let system = System {
        register_shortcut: Some(Rc::new(move |shortcut, restore| {
            assert_eq!(shortcut, RestoreShortcut::CtrlAltR);
            pressed.replace(Some(restore));
            Ok(Box::new(()))
        })),
        ..support::system()
    };
    let backend = FakeBackend::default();
    let screen =
        support::screen::open_app(folder, system, backend.clone(), vec![game("Rust")], 0, cx).await;
    screen.watch();
    screen.programs.start("game.exe");
    screen.see(cx, |view| view.has("restore")).await;
    screen.send(Command::CloseWindow, cx);
    screen.wait(cx, |cx| cx.windows().is_empty()).await;
    key.borrow().as_ref().unwrap()();
    screen
        .until(cx, |model| {
            model.status().unwrap().active_profile_ids.is_empty()
        })
        .await;
    assert!(cx.windows().is_empty());
    assert_eq!(backend.count("restore:Desktop before Stretched X"), 1);
    assert!(!paths.recovery_path().exists());
}

#[gpui::test]
async fn the_tray_can_pause_and_resume_without_showing_the_window(cx: &mut TestAppContext) {
    use stretchedx_lib::settings::PauseChoice;
    let screen = open_playing("Rust", cx).await;
    screen.send(Command::CloseWindow, cx);
    screen.wait(cx, |cx| cx.windows().is_empty()).await;
    screen.send(Command::Pause(Some(PauseChoice::Hour)), cx);
    screen
        .wait(cx, |_| screen.tray.borrow().0.starts_with("Paused until "))
        .await;
    assert!(!screen.tray.borrow().1);
    screen.send(Command::Pause(None), cx);
    screen
        .wait(cx, |_| screen.tray.borrow().0 == "Rust is running")
        .await;
    assert!(cx.windows().is_empty());
}

fn with_presets() -> GameProfile {
    use stretchedx_lib::rules::presets::{PresetChange, change};
    let mut rust = game("Rust");
    change(&mut rust, PresetChange::Create("Competitive".into())).unwrap();
    rust.display_settings.refresh_rate_millihertz = Some(144_000);
    rust
}

#[gpui::test]
async fn the_tray_changes_only_the_requested_game_while_the_window_is_closed(
    cx: &mut TestAppContext,
) {
    let backend = FakeBackend::default();
    let first = game("Doom");
    let rust = with_presets();
    let screen = open(backend.clone(), vec![first.clone(), rust.clone()], cx).await;
    screen.send(Command::CloseWindow, cx);
    screen.wait(cx, |cx| cx.windows().is_empty()).await;
    assert_eq!(screen.tray_presets.borrow().len(), 1);
    assert_eq!(screen.tray_presets.borrow()[0].active, "Competitive");
    assert_eq!(screen.tray_presets.borrow()[0].others, ["Default"]);
    screen.send(Command::Preset(rust.id, "Default".into()), cx);
    screen.until(cx, |model| !model.saving()).await;
    let saved = screen.on_disk();
    assert_eq!(saved[0], first);
    assert_eq!(saved[1].preset_name, "Default");
    assert_eq!(saved[1].display_settings, rust.presets[0].display_settings);
    assert_eq!(saved[1].presets[0].display_settings, rust.display_settings);
    assert_eq!(screen.tray_presets.borrow()[0].active, "Default");
    assert_eq!(
        screen
            .model
            .read_with(cx, |model, _| model.selected().unwrap().id),
        first.id
    );
    assert!(cx.windows().is_empty());
    assert!(backend.calls().is_empty());
}

#[gpui::test]
async fn the_tray_rejects_stale_choices_and_locks_a_game_that_started(cx: &mut TestAppContext) {
    let rust = with_presets();
    let screen = open(FakeBackend::default(), vec![rust.clone()], cx).await;
    screen.send(Command::Preset(rust.id, "Deleted".into()), cx);
    screen.send(Command::Preset(Uuid::new_v4(), "Default".into()), cx);
    assert_eq!(screen.on_disk(), std::slice::from_ref(&rust));
    screen.watch();
    screen.programs.start("game.exe");
    screen
        .wait(cx, |_| screen.tray_presets.borrow()[0].locked)
        .await;
    screen.send(Command::Preset(rust.id, "Default".into()), cx);
    assert_eq!(screen.tray_presets.borrow()[0].active, "Competitive");
    assert_eq!(screen.on_disk(), [rust]);
    screen.programs.stop("game.exe");
    screen
        .wait(cx, |_| !screen.tray_presets.borrow()[0].locked)
        .await;
}

#[gpui::test]
async fn removing_the_last_alternative_clears_the_tray_menu(cx: &mut TestAppContext) {
    use stretchedx_lib::rules::presets::PresetChange;
    let screen = open(FakeBackend::default(), vec![with_presets()], cx).await;
    assert_eq!(screen.tray_presets.borrow().len(), 1);
    screen.model.update(cx, |model, cx| {
        model.change_preset(PresetChange::Remove, cx).unwrap()
    });
    screen.until(cx, |model| !model.saving()).await;
    assert!(screen.tray_presets.borrow().is_empty());
}

#[gpui::test]
async fn a_tray_change_closes_lists_that_would_edit_the_wrong_preset(cx: &mut TestAppContext) {
    let rust = with_presets();
    let screen = open(FakeBackend::default(), vec![rust.clone()], cx).await;
    let mut view = screen.window(cx);
    view.press("presets");
    view.press("preset-choice");
    view.keys("down");
    assert_eq!(view.all("ListBoxOption").len(), 2);
    screen.send(Command::Preset(rust.id, "Default".into()), cx);
    let mut view = screen.window(cx);
    assert!(view.all("ListBoxOption").is_empty());
    assert_eq!(view.value("Active preset"), "Default");
    view.press("preset-done");
    view.press("rate");
    assert!(!view.all("ListBoxOption").is_empty());
    screen.send(Command::Preset(rust.id, "Competitive".into()), cx);
    assert!(screen.window(cx).all("ListBoxOption").is_empty());
    screen.until(cx, |model| !model.saving()).await;
    assert_eq!(screen.on_disk(), [rust]);
}

#[gpui::test]
async fn a_refused_save_puts_the_previous_checkmark_back_in_the_tray(cx: &mut TestAppContext) {
    let rust = with_presets();
    let screen = open(FakeBackend::default(), vec![rust.clone()], cx).await;
    screen.send(Command::CloseWindow, cx);
    screen.wait(cx, |cx| cx.windows().is_empty()).await;
    let file = screen.folder.path().join("profiles.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("blocked")).unwrap();
    screen.send(Command::Preset(rust.id, "Default".into()), cx);
    screen
        .until(cx, |model| !model.saving() && model.problem().is_some())
        .await;
    assert_eq!(screen.tray_presets.borrow()[0].active, "Competitive");
    assert!(cx.windows().is_empty());
}

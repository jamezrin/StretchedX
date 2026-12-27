//! The settings page.

mod support;

use std::{rc::Rc, sync::Mutex};

use gpui::TestAppContext;
use stretchedx_lib::{
    app::AppEvent,
    error::AppError,
    settings::{AppSettings, RestoreShortcut},
    ui::model::System,
    words::{SHORTCUT_UNAVAILABLE, diagnostics},
};
use support::{
    FakeBackend, gamescope, profile,
    screen::{Screen, View, open, open_app, open_with},
};
use tempfile::TempDir;
use uuid::Uuid;

fn settings(screen: &Screen, cx: &mut TestAppContext) -> View {
    let mut view = screen.window(cx);
    view.cx.update(|window, _| window.activate_window());
    view.press("settings");
    assert_eq!(view.the("Heading"), "Settings");
    view
}

fn on(view: &mut View, switch: &str) -> bool {
    let nodes = view.nodes().into_iter();
    let mut switches = nodes.filter(|node| node.role == "Switch" && node.text == switch);
    switches.next().expect("there is no such switch").on
}

fn saved(screen: &Screen) -> serde_json::Value {
    let file = screen.folder.path().join("settings.json");
    serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
}

#[gpui::test]
async fn start_with_windows_is_saved_and_registered(cx: &mut TestAppContext) {
    static REGISTERED: Mutex<Vec<bool>> = Mutex::new(Vec::new());
    let system = System {
        set_autostart: |on| {
            REGISTERED.lock().unwrap().push(on);
            Ok(())
        },
        ..System::default()
    };
    let screen = open_with(system, FakeBackend::default(), Vec::new(), cx).await;
    let mut view = settings(&screen, cx);
    assert!(view.says("Opens in the background when you sign in."));
    assert!(!on(&mut view, "Start with Windows"));

    view.press("start-with-windows");

    assert!(on(&mut view, "Start with Windows"));
    screen.until(cx, |model| !model.saving()).await;
    assert_eq!(saved(&screen)["startWithOs"], true);
    assert_eq!(*REGISTERED.lock().unwrap(), [true]);
}

#[gpui::test]
async fn a_refused_registration_turns_the_switch_back_and_says_so(cx: &mut TestAppContext) {
    let system = System {
        set_autostart: |_| Err(AppError::backend("autostart_failed", "It broke.", Some(5))),
        ..System::default()
    };
    let screen = open_with(system, FakeBackend::default(), Vec::new(), cx).await;
    let mut view = settings(&screen, cx);

    view.press("start-with-windows");

    let mut view = screen.see(cx, |view| view.has("problem")).await;
    assert!(view.the("Alert").contains("It broke."));
    assert!(!on(&mut view, "Start with Windows"));
}

#[gpui::test]
async fn start_minimised_is_saved(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), Vec::new(), cx).await;
    let mut view = settings(&screen, cx);
    assert!(view.says("Opens in the tray without a window"));
    assert!(!on(&mut view, "Start minimised"));

    view.press("start-minimised");

    assert!(on(&mut view, "Start minimised"));
    assert!(!on(&mut view, "Start with Windows"));
    screen.until(cx, |model| !model.saving()).await;
    assert_eq!(saved(&screen)["startMinimised"], true);
}

#[gpui::test]
async fn keep_running_when_closed_is_saved(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), Vec::new(), cx).await;
    let mut view = settings(&screen, cx);
    let about = "Stretched X stays in the tray and goes on watching for your games.";
    assert!(view.says(about));
    assert!(on(&mut view, "Keep running when I close the window"));

    view.press("keep-running");

    assert!(!on(&mut view, "Keep running when I close the window"));
    screen.until(cx, |model| !model.saving()).await;
    assert_eq!(saved(&screen)["closeToTray"], false);
    assert!(!screen.service.close_to_tray());
}

#[gpui::test]
async fn programs_to_ignore_can_be_added_and_removed(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), Vec::new(), cx).await;
    let mut view = settings(&screen, cx);
    assert!(view.says("well-known screenshot tools"));

    view.press("Program name");
    view.cx.simulate_input("snap");
    view.keys("enter");
    screen.until(cx, |model| !model.saving()).await;
    assert_eq!(
        saved(&screen)["ignoredPrograms"],
        serde_json::json!(["snap.exe"])
    );

    view.press("remove-snap.exe");
    screen.until(cx, |model| !model.saving()).await;
    assert_eq!(saved(&screen)["ignoredPrograms"], serde_json::json!([]));
}

fn with_shortcuts() -> System {
    System {
        register_shortcut: Some(Rc::new(|shortcut, _| {
            if shortcut == RestoreShortcut::CtrlShiftF11 {
                Err(AppError::backend(
                    "shortcut_unavailable",
                    "Already in use.",
                    None,
                ))
            } else {
                Ok(Box::new(()))
            }
        })),
        ..System::default()
    }
}

#[gpui::test]
async fn the_restore_shortcut_can_be_chosen_changed_and_turned_off(cx: &mut TestAppContext) {
    let screen = open_with(with_shortcuts(), FakeBackend::default(), Vec::new(), cx).await;
    let mut view = settings(&screen, cx);
    let label = "Restore desktop shortcut";
    assert_eq!(view.value(label), "Off");
    view.press("restore-shortcut");
    assert_eq!(
        view.all("ListBoxOption"),
        ["Off", "Ctrl+Alt+R", "Ctrl+Shift+F11", "Ctrl+Alt+Home"]
    );
    view.keys("down enter");
    assert_eq!(view.value(label), "Ctrl+Alt+R");
    screen.until(cx, |model| !model.saving()).await;
    assert_eq!(
        saved(&screen)["restoreShortcut"],
        serde_json::json!(RestoreShortcut::CtrlAltR)
    );

    view.press("restore-shortcut");
    view.press("restore-shortcut-3");
    assert_eq!(view.value(label), "Ctrl+Alt+Home");
    screen.until(cx, |model| !model.saving()).await;
    assert_eq!(
        saved(&screen)["restoreShortcut"],
        serde_json::json!(RestoreShortcut::CtrlAltHome)
    );

    view.press("restore-shortcut");
    view.press("restore-shortcut-0");
    assert_eq!(view.value(label), "Off");
    screen.until(cx, |model| !model.saving()).await;
    assert!(saved(&screen)["restoreShortcut"].is_null());
}

#[gpui::test]
async fn a_shortcut_in_use_leaves_the_previous_choice_in_place(cx: &mut TestAppContext) {
    let screen = open_with(with_shortcuts(), FakeBackend::default(), Vec::new(), cx).await;
    let mut view = settings(&screen, cx);
    view.press("restore-shortcut");
    view.press("restore-shortcut-1");
    screen.until(cx, |model| !model.saving()).await;

    view.press("restore-shortcut");
    view.press("restore-shortcut-2");
    assert!(view.says(SHORTCUT_UNAVAILABLE));
    assert_eq!(view.value("Restore desktop shortcut"), "Ctrl+Alt+R");
    assert_eq!(
        saved(&screen)["restoreShortcut"],
        serde_json::json!(RestoreShortcut::CtrlAltR)
    );
}

#[gpui::test]
async fn settings_warns_when_the_saved_shortcut_could_not_be_registered_at_startup(
    cx: &mut TestAppContext,
) {
    let folder = TempDir::new().unwrap();
    let before = AppSettings {
        restore_shortcut: Some(RestoreShortcut::CtrlShiftF11),
        ..AppSettings::default()
    };
    std::fs::write(
        folder.path().join("settings.json"),
        serde_json::to_vec(&before).unwrap(),
    )
    .unwrap();
    let screen = open_app(
        folder,
        with_shortcuts(),
        FakeBackend::default(),
        Vec::new(),
        0,
        cx,
    )
    .await;
    let mut view = settings(&screen, cx);
    assert_eq!(view.value("Restore desktop shortcut"), "Ctrl+Shift+F11");
    assert!(
        view.all("Label")
            .iter()
            .any(|text| text == SHORTCUT_UNAVAILABLE)
    );

    view.press("restore-shortcut");
    view.press("restore-shortcut-1");
    assert!(!view.says(SHORTCUT_UNAVAILABLE));
    assert_eq!(view.value("Restore desktop shortcut"), "Ctrl+Alt+R");
}

#[gpui::test]
async fn diagnostics_go_to_the_clipboard(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), Vec::new(), cx).await;
    screen.model.update(cx, |model, cx| {
        model.complain(AppError::backend("odd_failure", "It broke.", None), cx);
    });
    let mut view = settings(&screen, cx);
    assert!(!view.says("Copied"));
    let button = view.place("copy-diagnostics");

    view.press("copy-diagnostics");

    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap();
    let expected = screen.model.read_with(cx, |model, _| {
        diagnostics(model.status().unwrap(), model.displays(), model.problems())
    });
    assert_eq!(copied, expected);
    assert!(copied.contains("odd_failure"));
    let mut view = screen.window(cx);
    assert!(view.says("Copied"));
    assert_eq!(view.place("copy-diagnostics"), button);
}

#[gpui::test]
async fn the_logs_folder_opens(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), Vec::new(), cx).await;

    settings(&screen, cx).press("open-logs");

    assert_eq!(cx.opened_path(), Some(screen.folder.path().join("logs")));
}

#[gpui::test]
async fn the_version_and_the_licences_can_be_read(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), Vec::new(), cx).await;
    let mut view = settings(&screen, cx);
    assert!(view.says_exactly(&format!("Stretched X {}", env!("CARGO_PKG_VERSION"))));

    view.press("licences");

    assert_eq!(view.the("Dialog"), "Third-party licences");
    // Lines that belong together are one paragraph, however wide the file is.
    let archivo = "This Font Software is licensed under the SIL Open Font License, Version 1.1. This license is copied below";
    for text in [
        archivo,
        "Zed Industries, Inc.",
        "Tauri Programme",
        "END OF TERMS AND CONDITIONS",
    ] {
        assert!(view.says(text), "{text}");
    }
    view.keys("enter");
    assert!(!view.has("dialog"));
}

#[gpui::test]
async fn linux_shows_only_what_works_there(cx: &mut TestAppContext) {
    let screen = open(gamescope(Vec::new()), Vec::new(), cx).await;
    let mut view = settings(&screen, cx);

    assert_eq!(view.all("Switch"), [""; 0]);
    assert!(!view.says("Opens in the background"));
    assert!(!view.has("restore-shortcut"));
    assert!(!view.has("ignored-programs"));
    assert!(!view.has("switching-history"));
    assert!(view.says_exactly("If something goes wrong"));
    assert!(view.has("copy-diagnostics") && view.has("licences"));
}

#[gpui::test]
async fn choosing_a_game_leaves_the_settings(cx: &mut TestAppContext) {
    let rust = profile(Uuid::new_v4(), "RustClient.exe");
    let screen = open(FakeBackend::default(), vec![rust], cx).await;
    let mut view = settings(&screen, cx);

    view.cx.update(|window, _| window.activate_window());
    view.press("game-0");

    assert_eq!(view.the("Heading"), "Example Game");
}

#[gpui::test]
async fn switching_history_updates_while_open_and_can_be_cleared(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), Vec::new(), cx).await;
    let mut view = settings(&screen, cx);
    view.press("switching-history");
    assert_eq!(view.the("Heading"), "Switching history");
    assert!(view.says("No switches yet."));
    assert!(!view.has("clear-history"));

    screen
        .model
        .update(cx, |model, cx| model.handle(AppEvent::DesktopRecovered, cx));
    let entry = screen
        .model
        .read_with(cx, |model, _| model.history().front().unwrap().time.clone());
    assert_eq!(
        view.all("ListItem"),
        [format!(
            "{entry}, Restored the desktop after an unexpected exit."
        )]
    );
    view.press("clear-history");
    assert!(view.says("No switches yet."));
    assert!(view.all("ListItem").is_empty());
    view.keys("escape");
    assert_eq!(view.the("Heading"), "Settings");
}

#[gpui::test]
async fn a_full_history_keeps_its_controls_in_reach_in_a_small_window(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), Vec::new(), cx).await;
    screen.model.update(cx, |model, cx| {
        for _ in 0..50 {
            model.handle(AppEvent::DesktopRecovered, cx);
        }
    });
    let mut view = settings(&screen, cx);
    view.press("switching-history");
    view.cx
        .simulate_resize(gpui::size(gpui::px(760.), gpui::px(520.)));
    for id in ["history-back", "clear-history"] {
        let button = view.place(id).unwrap();
        assert!(button.right() < gpui::px(760.) && button.bottom() < gpui::px(520.));
    }
    view.press("history-back");
    assert_eq!(view.the("Heading"), "Settings");
}

async fn long_history(cx: &mut TestAppContext) -> View {
    let screen = open(FakeBackend::default(), Vec::new(), cx).await;
    screen.model.update(cx, |model, cx| {
        for _ in 0..50 {
            model.handle(AppEvent::DesktopRecovered, cx);
        }
    });
    let mut view = settings(&screen, cx);
    view.press("switching-history");
    view
}

#[gpui::test]
async fn the_wheel_scrolls_the_history_with_the_pointer_on_an_entry(cx: &mut TestAppContext) {
    let mut view = long_history(cx).await;
    let before = view.place("history-entry-0").unwrap();
    view.cx.simulate_event(gpui::ScrollEvent {
        position: before.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-200.))),
        ..Default::default()
    });
    let after = view.place("history-entry-0").unwrap();
    assert_eq!(after.top(), before.top() - gpui::px(200.));
}

#[gpui::test]
async fn dragging_the_scroll_bar_scrolls_the_history(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, point, px};
    let mut view = long_history(cx).await;
    let bar = view.place("history-entries-scroll-bar").unwrap();
    let start = view.place("history-entry-0").unwrap().top();
    let none = Modifiers::none();
    let grab = point(bar.center().x, bar.top() + px(5.));

    view.cx.simulate_mouse_down(grab, MouseButton::Left, none);
    assert_eq!(view.place("history-entry-0").unwrap().top(), start);
    // The pointer may leave the bar, also past its end.
    let end = point(bar.left() - px(100.), bar.bottom() + px(50.));
    view.cx.simulate_mouse_move(end, MouseButton::Left, none);
    let last = view.place("history-entry-49").unwrap();
    assert!(last.bottom() <= bar.bottom() + px(4.), "{last:?} {bar:?}");

    // Once let go, it stays.
    view.cx.simulate_mouse_up(end, MouseButton::Left, none);
    view.cx.simulate_mouse_move(grab, None, none);
    assert_eq!(view.place("history-entry-49").unwrap(), last);

    // A press beside the mark goes there.
    view.cx.simulate_click(grab, none);
    assert_eq!(view.place("history-entry-0").unwrap().top(), start);
}

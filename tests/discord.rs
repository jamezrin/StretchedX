//! What Discord is told, by a pretend Discord that listens.

mod support;

use std::{
    cell::RefCell,
    io::{Read, Write},
    rc::Rc,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use gpui::TestAppContext;
use interprocess::local_socket::{ListenerOptions, Name, Stream, prelude::*};
use serde_json::{Value, json};
use stretchedx_lib::{
    integrations::discord::Discord,
    ui::model::{Model, System, Updates},
    words::Presence,
};
use support::{FakeBackend, TestApp, app_in, gamescope, profile, screen, system};
use tempfile::TempDir;
use uuid::Uuid;

type Told = Rc<RefCell<Vec<Option<Presence>>>>;

fn with_discord() -> (System, Told) {
    let told = Told::default();
    let heard = told.clone();
    let system = System {
        show_on_discord: Some(Rc::new(move |presence| heard.borrow_mut().push(presence))),
        ..system()
    };
    (system, told)
}

fn example() -> Presence {
    Presence {
        details: "Example Game with Stretched X".into(),
        state: "1920 × 1440, stretched to 2560 × 1440".into(),
        steam_app_id: Some(252_490),
    }
}

async fn playing(cx: &mut TestAppContext) -> (TestApp, Told, Uuid) {
    let (system, told) = with_discord();
    let id = Uuid::new_v4();
    let games = vec![profile(id, "game.exe")];
    let folder = TempDir::new().unwrap();
    let app = app_in(folder, FakeBackend::default(), games, system, cx);
    app.ready(cx).await;
    app.watch();
    app.programs.start("game.exe");
    app.until(cx, |model| model.running().contains(&id)).await;
    (app, told, id)
}

fn turn(app: &TestApp, on: bool, cx: &mut TestAppContext) {
    app.model.update(cx, |model, cx| {
        model.change_settings(|settings| settings.show_on_discord = on, cx);
    });
}

#[gpui::test]
async fn discord_is_told_nothing_until_someone_asks_for_it(cx: &mut TestAppContext) {
    let (app, told, _) = playing(cx).await;
    assert!(told.borrow().is_empty());

    turn(&app, true, cx);
    assert_eq!(*told.borrow(), [Some(example())]);

    turn(&app, false, cx);
    assert_eq!(*told.borrow(), [Some(example()), None]);
}

#[gpui::test]
async fn a_game_leaves_discord_when_it_ends(cx: &mut TestAppContext) {
    let (app, told, id) = playing(cx).await;
    turn(&app, true, cx);

    app.programs.stop("game.exe");
    app.until(cx, |model| !model.locked(id)).await;

    assert_eq!(*told.borrow(), [Some(example()), None]);
}

#[gpui::test]
async fn a_test_is_not_shown_as_a_game(cx: &mut TestAppContext) {
    let (system, told) = with_discord();
    let id = Uuid::new_v4();
    let games = vec![profile(id, "game.exe")];
    let folder = TempDir::new().unwrap();
    let app = app_in(folder, FakeBackend::default(), games, system, cx);
    app.ready(cx).await;
    turn(&app, true, cx);

    app.model.update(cx, Model::test);
    app.until(cx, |model| model.locked(id)).await;

    assert!(told.borrow().is_empty());
}

#[gpui::test]
async fn the_setting_is_off_at_first_and_is_saved(cx: &mut TestAppContext) {
    let (system, _) = with_discord();
    let screen = screen::open_with(system, FakeBackend::default(), Vec::new(), cx).await;
    let mut view = screen.window(cx);
    view.press("settings");
    assert!(view.says("others see its name"));

    view.press("show-on-discord");

    screen.until(cx, |model| !model.saving()).await;
    let file = std::fs::read(screen.folder.path().join("settings.json")).unwrap();
    let saved: Value = serde_json::from_slice(&file).unwrap();
    assert_eq!(saved["showOnDiscord"], true);
}

/// A message at the bottom of the window can cover what is further down.
#[gpui::test]
async fn the_setting_does_not_push_the_updates_down(cx: &mut TestAppContext) {
    let (system, _) = with_discord();
    let system = System {
        updates: Some(Updates {
            look: Arc::new(|_| Ok(None)),
            download: Arc::new(|_| Ok(())),
        }),
        ..system
    };
    let screen = screen::open_with(system, FakeBackend::default(), Vec::new(), cx).await;
    let mut view = screen.window(cx);
    view.press("settings");

    let updates = view.place("check-updates").unwrap();
    let discord = view.place("show-on-discord").unwrap();
    assert!(updates.bottom() < discord.top());
}

#[gpui::test]
async fn the_setting_is_only_there_where_it_works(cx: &mut TestAppContext) {
    let screen = screen::open(FakeBackend::default(), Vec::new(), cx).await;
    let mut view = screen.window(cx);
    view.press("settings");
    assert!(!view.has("show-on-discord"));
}

#[gpui::test]
async fn the_setting_is_not_there_where_games_only_get_launch_options(cx: &mut TestAppContext) {
    let (system, _) = with_discord();
    let screen = screen::open_with(system, gamescope(Vec::new()), Vec::new(), cx).await;
    let mut view = screen.window(cx);
    view.press("settings");
    assert!(!view.has("show-on-discord"));
}

#[test]
fn a_long_name_still_fits_discord() {
    let mut game = profile(Uuid::new_v4(), "game.exe");
    game.game.name = "é".repeat(300);
    let presence = stretchedx_lib::words::presence(&game);
    assert!(presence.details.chars().count() <= 128);
    assert!(presence.details.ends_with(" with Stretched X"));
}

#[cfg(windows)]
fn place() -> Vec<Name<'static>> {
    use interprocess::local_socket::GenericNamespaced;
    let name = format!("stretchedx-test-discord-{}", std::process::id());
    vec![name.to_ns_name::<GenericNamespaced>().unwrap()]
}

#[cfg(not(windows))]
fn place() -> Vec<Name<'static>> {
    use interprocess::local_socket::GenericFilePath;
    let name = format!("stretchedx-test-discord-{}", std::process::id());
    let path = std::env::temp_dir().join(name);
    vec![path.to_fs_name::<GenericFilePath>().unwrap()]
}

fn hear(stream: &mut Stream) -> Option<(u32, Value)> {
    let mut head = [0; 8];
    stream.read_exact(&mut head).ok()?;
    let kind = u32::from_le_bytes(head[..4].try_into().unwrap());
    let length = u32::from_le_bytes(head[4..].try_into().unwrap());
    let mut message = vec![0; length as usize];
    stream.read_exact(&mut message).ok()?;
    Some((kind, serde_json::from_slice(&message).unwrap()))
}

fn say(stream: &mut Stream, kind: u32, message: &Value) {
    let message = message.to_string();
    let mut frame = kind.to_le_bytes().to_vec();
    frame.extend((message.len() as u32).to_le_bytes());
    frame.extend(message.as_bytes());
    stream.write_all(&frame).unwrap();
}

#[test]
fn discord_hears_about_the_game_and_the_connection_ends_with_it() {
    let listener = ListenerOptions::new()
        .name(place().remove(0))
        .create_sync()
        .unwrap();
    let (heard, messages) = mpsc::channel();
    thread::spawn(move || {
        let mut stream = listener.accept().unwrap();
        heard.send(hear(&mut stream)).unwrap();
        say(
            &mut stream,
            1,
            &json!({ "cmd": "DISPATCH", "evt": "READY" }),
        );
        let told = hear(&mut stream);
        let nonce = told.as_ref().unwrap().1["nonce"].clone();
        heard.send(told).unwrap();
        // Discord may ask in between whether anyone is still there.
        say(&mut stream, 3, &json!({ "still": "there" }));
        heard.send(hear(&mut stream)).unwrap();
        say(&mut stream, 1, &json!({ "evt": null, "nonce": nonce }));
        while let Some((kind, told)) = hear(&mut stream) {
            let nonce = told["nonce"].clone();
            heard.send(Some((kind, told))).unwrap();
            say(&mut stream, 1, &json!({ "evt": null, "nonce": nonce }));
        }
        heard.send(None).unwrap();
    });
    let next = || messages.recv_timeout(Duration::from_secs(20)).unwrap();
    let discord = Discord::new("123", place, |app_id| {
        (app_id == 7).then(|| "https://example.com/cover.jpg".into())
    });

    discord.show(Some(Presence {
        steam_app_id: Some(7),
        ..example()
    }));

    assert_eq!(next(), Some((0, json!({ "v": 1, "client_id": "123" }))));
    let (kind, told) = next().unwrap();
    assert_eq!((kind, &told["cmd"]), (1, &json!("SET_ACTIVITY")));
    assert_eq!(told["args"]["pid"], std::process::id());
    let activity = &told["args"]["activity"];
    assert_eq!(activity["details"], example().details);
    assert_eq!(activity["state"], example().state);
    let picture = |told: &Value| told["args"]["activity"]["assets"]["large_image"].clone();
    assert_eq!(picture(&told), "https://example.com/cover.jpg");
    assert_eq!(next(), Some((4, json!({ "still": "there" }))));

    // Neither a Steam game without a cover nor any other game is left with a question mark.
    for steam_app_id in [Some(8), None] {
        discord.show(Some(Presence {
            steam_app_id,
            ..example()
        }));
        let (_, told) = next().unwrap();
        let picture = picture(&told);
        assert!(picture.as_str().unwrap().ends_with("/assets/icon.png"));
    }

    discord.show(None);
    assert_eq!(next(), None);
}

#[gpui::test]
async fn discord_only_sees_play_between_preparation_and_another_launch(cx: &mut TestAppContext) {
    let (system, told) = with_discord();
    let id = Uuid::new_v4();
    let mut game = profile(id, "game.exe");
    game.automation_rules.switch_before_launching = true;
    game.automation_rules.restore_on_final_process_exit = false;
    let app = app_in(
        TempDir::new().unwrap(),
        FakeBackend::default(),
        vec![game],
        system,
        cx,
    );
    app.ready(cx).await;
    app.watch();
    turn(&app, true, cx);
    app.model.update(cx, |m, cx| m.launch_game(id, None, cx));
    app.wait(cx, |cx| cx.opened_url().is_some()).await;
    assert!(told.borrow().is_empty());
    app.programs.start("game.exe");
    app.until(cx, |m| m.playing(id) && !m.launching(id)).await;
    assert_eq!(*told.borrow(), [Some(example())]);
    app.programs.stop("game.exe");
    app.until(cx, |m| !m.playing(id) && m.locked(id)).await;
    app.model.update(cx, |m, cx| m.launch_game(id, None, cx));
    app.until(cx, |m| m.status().unwrap().pending_launch == Some(id))
        .await;
    assert_eq!(*told.borrow(), [Some(example()), None]);
    app.model.update(cx, |m, _| m.cancel_launch(id));
    app.until(cx, |m| !m.locked(id)).await;
}

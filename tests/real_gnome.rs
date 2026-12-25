//! The real backend on a real GNOME, which `tests/lab/run.sh` starts in a container or a virtual machine.
//! It changes that GNOME's monitors, so it must never meet the one that somebody is using.
#![cfg(target_os = "linux")]

mod support;

use std::{
    collections::BTreeSet,
    io::Read as _,
    process::{Child, Command, Stdio},
    sync::Arc,
    time::Duration,
};

use stretchedx_lib::{
    app::{AppPaths, AppService, NoopEventSink},
    backend::{
        DisplayBackend,
        gnome::{DisplayConfig, GnomeBackend, SessionBus, layout::Desktop},
    },
    domain::Resolution,
    settings::{AppSettings, SettingsStore},
    storage::{AppConfigV1, ProfileStore},
};
use uuid::Uuid;

/// The lab sets this for its own GNOME. Nobody else does.
fn only_in_the_lab() {
    assert!(
        std::env::var_os("STRETCHEDX_LAB").is_some(),
        "this changes the monitors, so it only runs through tests/lab/run.sh"
    );
}

async fn now() -> Desktop {
    SessionBus.desktop().await.unwrap()
}

#[tokio::test]
#[ignore = "changes the monitors of a real GNOME; tests/lab/run.sh starts one"]
async fn every_size_of_every_monitor_is_switched_to_and_put_back() {
    only_in_the_lab();
    assert!(SessionBus::is_there().await);
    let backend = GnomeBackend::new(SessionBus);
    let desk = now().await.layout;
    let displays = backend.list_displays().await.unwrap();
    assert!(!displays.is_empty());
    let mut switched = 0;

    for display in &displays {
        let sizes: BTreeSet<_> = display
            .available_modes
            .iter()
            .map(|mode| (mode.resolution.width, mode.resolution.height))
            .collect();
        println!("{} has {} sizes", display.name, sizes.len());
        for (width, height) in sizes {
            let size = Resolution::new(width, height).unwrap();
            let mut game = support::profile(Uuid::new_v4(), "game.exe");
            game.target_display_id = display.id.clone();
            game.display_settings.game_resolution = size;
            game.display_settings.output_resolution = display.native_resolution;
            game.display_settings.refresh_rate_millihertz = None;

            let before = backend.snapshot(&game).await.unwrap();
            backend
                .apply(&game, &before)
                .await
                .unwrap_or_else(|error| panic!("{width}x{height}: {error}"));
            let displays = backend.list_displays().await.unwrap();
            let shown = displays.iter().find(|shown| shown.id == display.id);
            assert_eq!(shown.unwrap().current_mode.resolution, size);

            backend.restore(&before).await.unwrap();
            let back = now().await.layout;
            assert!(back.same_as(&desk), "{width}x{height}: {back:#?}");
            switched += 1;
        }
    }
    println!("switched {switched} times on {} monitors", displays.len());
}

/// Without a window: the service, as the app starts it.
#[tokio::test]
#[ignore = "changes the monitors of a real GNOME; tests/lab/run.sh starts one"]
async fn what_someone_chooses_counts_without_a_restart() {
    only_in_the_lab();
    let desk = now().await;
    // The first monitor at 200 %, and the others in a row beside it.
    let mut scaled = desk.layout.clone();
    let mut left = 0;
    for (index, area) in scaled.areas.iter_mut().enumerate() {
        area.scale = if index == 0 { 2. } else { 1. };
        (area.x, area.y) = (left, 0);
        // Places are in scaled pixels or in the monitors' own, depending on the desktop.
        let across = if desk.layout.mode == 1 {
            area.scale
        } else {
            1.
        };
        left += (f64::from(area.outputs[0].mode.resolution.width) / across) as i32;
    }
    SessionBus.apply(&desk, &scaled).await.unwrap();
    let scaled = now().await;
    let display = GnomeBackend::new(SessionBus).list_displays().await.unwrap()[0].clone();
    let output = &scaled.layout.areas[0].outputs[0];
    let monitor = scaled.monitors.iter().find(|it| it.id == output.monitor);
    let mode = monitor
        .unwrap()
        .modes
        .iter()
        .find(|mode| mode.id.resolution != output.mode.resolution && mode.scales.contains(&2.))
        .expect("no other size can be shown at 200 %");

    let folder = tempfile::tempdir().unwrap();
    let paths = AppPaths::in_directory(folder.path());
    let service = AppService::from_platform(paths, Arc::new(NoopEventSink))
        .await
        .unwrap();
    assert!(!service.runs_in_background());
    let choose = async |on| {
        let settings = AppSettings {
            switch_desktop: on,
            ..AppSettings::default()
        };
        service.save_settings(settings).await
    };
    choose(true).await.unwrap();
    assert!(service.runs_in_background());

    let mut game = support::profile(Uuid::new_v4(), GAME);
    game.target_display_id = display.id;
    game.display_settings.game_resolution = mode.id.resolution;
    game.display_settings.refresh_rate_millihertz = None;
    for keep in [true, false] {
        game.display_settings.keep_desktop_scale = keep;
        service.save_profile(game.clone()).await.unwrap();
        service.apply_profile(game.id).await.unwrap();
        let area = now().await.layout.areas[0].clone();
        assert_eq!(area.outputs[0].mode.resolution, mode.id.resolution);
        assert_eq!(area.scale > 1.5, keep, "{}", area.scale);
        // Not while the screen is changed.
        assert!(choose(false).await.is_err());
        service.restore_desktop().await.unwrap();
        assert!(now().await.layout.same_as(&scaled.layout));
    }
    game.display_settings.turn_off_other_monitors = true;
    service.save_profile(game.clone()).await.unwrap();
    service.apply_profile(game.id).await.unwrap();
    let alone = now().await.layout;
    assert_eq!(alone.areas.len(), 1);
    assert_eq!(alone.off.len(), scaled.layout.areas.len() - 1);
    service.restore_desktop().await.unwrap();
    assert!(now().await.layout.same_as(&scaled.layout));

    choose(false).await.unwrap();
    assert!(!service.runs_in_background());
    SessionBus.apply(&now().await, &desk.layout).await.unwrap();
    println!("chose the scale of the desktop and the other monitors, and changed the way twice");
}

const GAME: &str = "stretchedx-lab-game";

/// The app, on its own settings, as somebody would start it.
struct App {
    folder: tempfile::TempDir,
    running: Option<Child>,
}

impl App {
    fn paths(&self) -> AppPaths {
        AppPaths::in_directory(self.folder.path().join("com.jamezrin.stretchedx"))
    }

    fn switches_desktop(&self, on: bool) {
        let settings = AppSettings {
            watcher_poll_interval_ms: 100,
            switch_desktop: on,
            ..AppSettings::default()
        };
        SettingsStore::new(self.paths().settings_path())
            .save(&settings)
            .unwrap();
    }

    fn start(&mut self) {
        let app = std::env::var_os("STRETCHEDX_APP").expect("the lab says where the app is");
        let started = Command::new(app)
            .env("XDG_CONFIG_HOME", self.folder.path())
            .spawn();
        self.running = Some(started.unwrap());
    }

    /// Without any chance to tidy up.
    fn crash(&mut self) {
        let mut running = self.running.take().unwrap();
        running.kill().unwrap();
        running.wait().unwrap();
    }

    fn alive(&mut self) -> bool {
        let running = self.running.as_mut().unwrap();
        running.try_wait().unwrap().is_none()
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if let Some(mut running) = self.running.take() {
            let _ = running.kill();
        }
    }
}

async fn until(what: &str, mut is_so: impl AsyncFnMut() -> bool) {
    for _ in 0..200 {
        if is_so().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("waited 20 seconds in vain until {what}");
}

#[tokio::test]
#[ignore = "runs the whole app on a real GNOME; tests/lab/run.sh starts one"]
async fn the_app_switches_for_a_game_and_puts_the_desktop_back_even_after_a_crash() {
    only_in_the_lab();
    let desk = now().await.layout;
    let displays = GnomeBackend::new(SessionBus).list_displays().await.unwrap();
    let display = displays.iter().find(|display| display.primary).unwrap();
    let size = display
        .available_modes
        .iter()
        .map(|mode| mode.resolution)
        .rfind(|size| *size != display.current_mode.resolution)
        .unwrap();

    let mut app = App {
        folder: tempfile::tempdir().unwrap(),
        running: None,
    };
    let mut profile = support::profile(Uuid::new_v4(), GAME);
    profile.target_display_id = display.id.clone();
    profile.display_settings.game_resolution = size;
    profile.display_settings.output_resolution = display.native_resolution;
    profile.display_settings.refresh_rate_millihertz = None;
    ProfileStore::new(app.paths().profiles_path())
        .save(&AppConfigV1 {
            profiles: vec![profile],
            ..AppConfigV1::default()
        })
        .unwrap();
    app.switches_desktop(true);

    let program = app.folder.path().join(GAME);
    std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    let play = || {
        Command::new(&program)
            .args(["--ignored", "--exact", "plays_until_its_input_closes"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    };
    let stop = |mut game: Child| {
        drop(game.stdin.take());
        game.wait().unwrap();
    };
    let switched = async || {
        let displays = GnomeBackend::new(SessionBus).list_displays().await.unwrap();
        let shown = displays.iter().find(|shown| shown.id == display.id);
        shown.unwrap().current_mode.resolution == size
    };
    let is_back = async || now().await.layout.same_as(&desk);
    let recovery = app.paths().recovery_path().to_owned();

    app.start();
    let game = play();
    until("the game has its size", &switched).await;
    assert!(recovery.exists());
    stop(game);
    until("the desktop is back", &is_back).await;
    until("nothing is left to restore", async || !recovery.exists()).await;
    println!("switched for a game and back");

    let game = play();
    until("the game has its size again", &switched).await;
    app.crash();
    stop(game);
    assert!(switched().await && recovery.exists());
    // What was chosen since does not matter: only GNOME can put back what it changed.
    app.switches_desktop(false);
    app.start();
    until("the next start restores the desktop", &is_back).await;
    until("nothing is left to restore", async || !recovery.exists()).await;
    assert!(app.alive());
    println!("put the desktop back after a crash");

    // As at sign-in, with nothing to watch for.
    app.crash();
    let ended = Command::new(std::env::var_os("STRETCHEDX_APP").unwrap())
        .arg("--minimized")
        .env("XDG_CONFIG_HOME", app.folder.path())
        .status();
    assert!(ended.unwrap().success());
    println!("ended at sign-in without anything to do");
}

#[test]
#[ignore = "started as a separate program by the test above"]
fn plays_until_its_input_closes() {
    std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
}

//! What the interface remembers and does, without a window.

mod support;

use std::{
    sync::{Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

use gpui::TestAppContext;
use stretchedx_lib::{
    app::AppEvent,
    domain::{ExecutableMatcher, GameProfile},
    error::AppError,
    rules::{new_game::NewGame, shapes::Shape},
    ui::model::{Model, System},
};
use support::{FakeBackend, app, app_in, display, profile, size};
use uuid::Uuid;

fn game(name: &str) -> GameProfile {
    let mut profile = profile(Uuid::new_v4(), &format!("{name}.exe"));
    profile.game.name = name.into();
    profile
}

fn name(model: &Model) -> &str {
    &model.selected().unwrap().game.name
}

fn set_rate(rate: u32) -> impl FnOnce(&mut GameProfile) {
    move |profile| profile.display_settings.refresh_rate_millihertz = Some(rate)
}

fn with_autostart(set_autostart: fn(bool) -> Result<(), AppError>) -> System {
    System {
        set_autostart,
        ..System::default()
    }
}

#[gpui::test]
async fn an_edit_shows_at_once_and_is_saved(cx: &mut TestAppContext) {
    let app = app(FakeBackend::default(), vec![game("Rust")], cx);
    app.ready(cx).await;

    app.model.update(cx, |model, cx| {
        model.edit(|profile| profile.game.name = "Rust (4:3)".into(), cx);
        assert_eq!(name(model), "Rust (4:3)");
        assert!(model.saving());
    });
    app.until(cx, |model| !model.saving()).await;

    assert_eq!(app.on_disk()[0].game.name, "Rust (4:3)");
}

#[gpui::test]
async fn quick_edits_end_with_the_last_one_on_disk(cx: &mut TestAppContext) {
    let app = app(FakeBackend::default(), vec![game("Rust")], cx);
    app.ready(cx).await;

    for rate in 1..=20 {
        app.model
            .update(cx, |model, cx| model.edit(set_rate(rate), cx));
        // Some edits arrive while an earlier one is being written.
        cx.executor().tick();
    }
    app.until(cx, |model| !model.saving()).await;

    let saved = &app.on_disk()[0].display_settings;
    assert_eq!(saved.refresh_rate_millihertz, Some(20));
}

#[gpui::test]
async fn quitting_right_after_an_edit_keeps_it(cx: &mut TestAppContext) {
    let app = app(FakeBackend::default(), vec![game("Rust")], cx);
    app.ready(cx).await;

    let quit = app.model.update(cx, |model, cx| {
        model.edit(set_rate(75_000), cx);
        model.quit(cx)
    });
    quit.await.unwrap();

    let saved = &app.on_disk()[0].display_settings;
    assert_eq!(saved.refresh_rate_millihertz, Some(75_000));
    assert!(app.service.shutdown_complete());
}

#[gpui::test]
async fn an_edit_that_loses_to_a_starting_game_is_undone_and_explained(cx: &mut TestAppContext) {
    let rust = game("Rust");
    let id = rust.id;
    let app = app(FakeBackend::default(), vec![rust.clone()], cx);
    app.ready(cx).await;

    // The game starts, and the interface has not heard of it yet when the edit is made.
    app.runtime.block_on(app.service.test_profile(id)).unwrap();
    app.model.update(cx, |model, cx| {
        assert!(!model.locked(id));
        model.edit(set_rate(75_000), cx);
    });
    app.until(cx, |model| !model.saving() && model.locked(id))
        .await;

    app.model.read_with(cx, |model, _| {
        assert_eq!(model.selected(), Some(&rust));
        assert!(model.history().front().unwrap().text.contains("240 Hz"));
        assert_eq!(
            model.problem(),
            Some("Close the game or restore your desktop to change these settings.")
        );
    });
    assert_eq!(app.on_disk(), [rust]);
}

#[gpui::test]
async fn a_locked_game_cannot_be_edited(cx: &mut TestAppContext) {
    let rust = game("Rust");
    let id = rust.id;
    let app = app(FakeBackend::default(), vec![rust.clone()], cx);
    app.ready(cx).await;
    app.model.update(cx, Model::test);
    app.until(cx, |model| model.locked(id)).await;

    app.model.update(cx, |model, cx| {
        model.edit(set_rate(75_000), cx);
        assert_eq!(model.selected(), Some(&rust));
        assert!(!model.saving());
    });
}

#[gpui::test]
async fn testing_uses_the_edit_made_just_before(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let app = app(backend.clone(), vec![game("Rust")], cx);
    app.ready(cx).await;

    app.model.update(cx, |model, cx| {
        model.edit(set_rate(75_000), cx);
        model.test(cx);
        // A double click is not a second request.
        model.test(cx);
    });
    app.until(cx, |model| {
        !model.status().unwrap().active_profile_ids.is_empty()
    })
    .await;

    let applied = backend.applied.lock().unwrap();
    let rates: Vec<_> = applied.iter().map(|s| s.refresh_rate_millihertz).collect();
    assert_eq!(rates, [Some(75_000)]);
    assert_eq!(
        app.model
            .read_with(cx, |model, _| model.problem().map(str::to_owned)),
        None
    );
}

#[gpui::test]
async fn a_game_whose_edit_was_refused_is_not_tested(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let app = app(backend.clone(), vec![game("Rust")], cx);
    app.ready(cx).await;

    app.model.update(cx, |model, cx| {
        model.edit(|profile| profile.game.name.clear(), cx);
        model.test(cx);
    });
    app.until(cx, |model| !model.busy()).await;

    assert!(backend.applied.lock().unwrap().is_empty());
    app.model.read_with(cx, |model, _| {
        assert_eq!(name(model), "Rust");
        assert!(model.problem().is_some());
    });
}

#[gpui::test]
async fn removing_the_last_program_turns_switching_off(cx: &mut TestAppContext) {
    let app = app(FakeBackend::default(), vec![game("Rust")], cx);
    app.ready(cx).await;
    let program = ExecutableMatcher {
        executable_name: "RustClient.exe".into(),
    };

    app.model.update(cx, |model, cx| {
        model.edit(|profile| profile.game.executable_matchers.clear(), cx);
    });
    app.until(cx, |model| !model.saving()).await;
    assert!(!app.on_disk()[0].enabled);

    app.model.update(cx, |model, cx| {
        model.edit(|profile| profile.game.executable_matchers.push(program), cx);
    });
    app.until(cx, |model| !model.saving()).await;
    assert!(app.on_disk()[0].enabled);
}

#[gpui::test]
async fn a_game_that_automation_switched_counts_as_running_and_one_being_tested_does_not(
    cx: &mut TestAppContext,
) {
    let rust = game("Rust");
    let id = rust.id;
    let app = app(FakeBackend::default(), vec![rust], cx);
    app.ready(cx).await;
    app.watch();

    app.model.update(cx, Model::test);
    app.until(cx, |model| model.locked(id)).await;
    app.model
        .read_with(cx, |model, _| assert!(model.running().is_empty()));
    app.model.update(cx, Model::restore);
    app.until(cx, |model| !model.locked(id)).await;

    app.programs.start("Rust.exe");
    app.until(cx, |model| model.locked(id)).await;
    app.model
        .read_with(cx, |model, _| assert!(model.running().contains(&id)));

    app.programs.stop("Rust.exe");
    app.until(cx, |model| !model.locked(id)).await;
    app.model
        .read_with(cx, |model, _| assert!(model.running().is_empty()));
}

#[gpui::test]
async fn removing_a_game_selects_the_next_one(cx: &mut TestAppContext) {
    let games = [game("Apex"), game("Doom"), game("Rust")];
    let app = app(FakeBackend::default(), games.to_vec(), cx);
    app.ready(cx).await;
    assert_eq!(app.model.read_with(cx, |m, _| name(m).to_owned()), "Apex");

    app.model
        .update(cx, |model, cx| model.select(games[1].id, cx));
    for (gone, next) in [(&games[1], "Rust"), (&games[2], "Apex")] {
        app.model
            .update(cx, |model, cx| model.remove(gone.id, cx))
            .await
            .unwrap();
        assert_eq!(app.model.read_with(cx, |m, _| name(m).to_owned()), next);
    }
    app.model
        .update(cx, |model, cx| model.remove(games[0].id, cx))
        .await
        .unwrap();

    assert!(app.model.read_with(cx, |m, _| m.selected().is_none()));
    assert!(app.on_disk().is_empty());
}

#[gpui::test]
async fn an_added_game_is_saved_and_selected(cx: &mut TestAppContext) {
    let app = app(FakeBackend::default(), vec![game("Rust")], cx);
    app.ready(cx).await;
    let doom = NewGame {
        name: "Doom".into(),
        steam_app_id: None,
        programs: vec!["doom.exe".into()],
        shape: Shape::Native,
        switch_on_start: true,
        restore_on_exit: true,
    };

    app.model
        .update(cx, |model, cx| model.add(doom, cx))
        .await
        .unwrap();

    assert_eq!(app.model.read_with(cx, |m, _| name(m).to_owned()), "Doom");
    let on_disk: Vec<_> = app.on_disk().into_iter().map(|p| p.game.name).collect();
    assert_eq!(on_disk, ["Rust", "Doom"]);
}

#[gpui::test]
async fn copying_a_screen_setup_leaves_programs_permissions_and_automation_to_the_new_game(
    cx: &mut TestAppContext,
) {
    let backend = FakeBackend::with_displays(vec![
        display("display-1", "Main", &[(1920, 1080)]),
        display("display-2", "Other", &[(2560, 1440), (1920, 1440)]),
    ]);
    let mut rust = game("Rust");
    rust.ensure_preset_ids();
    rust.target_display_id = "display-2".into();
    rust.automation_rules.apply_on_process_start = false;
    rust.automation_rules.only_in_front = true;
    rust.automation_rules.wait_before_switching = true;
    rust.enabled = false;
    rust.display_settings.refresh_rate_millihertz = Some(144_000);
    let expected = rust.display_settings.clone();
    rust.display_settings.use_driver_scaling = true;
    rust.display_settings.color_vibrance = Some(75);
    rust.display_settings.hdr = Some(true);
    rust.display_settings.keep_desktop_scale = true;
    rust.display_settings.turn_off_other_monitors = true;
    let app = app(backend, vec![rust.clone()], cx);
    app.ready(cx).await;
    let doom = NewGame {
        name: "Doom".into(),
        steam_app_id: Some(379720),
        programs: vec!["doom.exe".into()],
        shape: Shape::Native,
        switch_on_start: true,
        restore_on_exit: false,
    };

    app.model
        .update(cx, |model, cx| {
            model.add_with_settings(doom, Some(rust.id), cx)
        })
        .await
        .unwrap();

    let saved = app.on_disk();
    assert_eq!(saved[0], rust);
    let added = &saved[1];
    assert_ne!(added.id, rust.id);
    assert!(added.preset_id.is_some());
    assert_ne!(added.preset_id, rust.preset_id);
    assert_ne!(added.game.id, rust.game.id);
    assert_eq!(added.game.name, "Doom");
    assert_eq!(added.game.steam_app_id, Some(379720));
    assert_eq!(
        added.game.executable_matchers[0].executable_name,
        "doom.exe"
    );
    assert_eq!(added.target_display_id, rust.target_display_id);
    assert_eq!(added.display_settings, expected);
    assert!(added.enabled && !added.paused());
    assert!(!added.automation_rules.only_in_front);
    assert!(!added.automation_rules.wait_before_switching);
    assert!(!added.automation_rules.restore_on_final_process_exit);

    app.model
        .update(cx, |model, cx| model.edit(set_rate(60_000), cx));
    app.until(cx, |model| !model.saving()).await;
    assert_eq!(app.on_disk()[0], rust);
}

#[gpui::test]
async fn only_setups_that_the_connected_screen_can_use_are_offered_or_copied(
    cx: &mut TestAppContext,
) {
    let mut rust = game("Rust");
    rust.display_settings.game_resolution = size(2560, 1440);
    let mut gone = game("Quake II");
    gone.display_settings.game_resolution = size(2560, 1440);
    gone.target_display_id = "gone".into();
    let mut wrong_rate = game("Doom");
    wrong_rate.display_settings.game_resolution = size(2560, 1440);
    wrong_rate.display_settings.refresh_rate_millihertz = Some(75_000);
    let games = vec![rust.clone(), gone, wrong_rate, game("Apex")];
    let app = app(FakeBackend::default(), games.clone(), cx);
    app.ready(cx).await;

    app.model.read_with(cx, |model, _| {
        // Apex has a size that the monitor does not list, which its player agreed to.
        assert_eq!(model.copy_sources().collect::<Vec<_>>(), [&rust, &games[3]]);
    });
    let new_game = NewGame {
        name: "Quake".into(),
        steam_app_id: None,
        programs: vec!["quake.exe".into()],
        shape: Shape::Native,
        switch_on_start: true,
        restore_on_exit: true,
    };
    let result = app
        .model
        .update(cx, |model, cx| {
            model.add_with_settings(new_game, Some(games[1].id), cx)
        })
        .await;
    assert!(result.is_err());
    assert_eq!(app.on_disk(), games);
}

#[gpui::test]
async fn launch_options_can_copy_a_typed_size_without_a_detected_monitor(cx: &mut TestAppContext) {
    let mut rust = game("Rust");
    rust.target_display_id.clear();
    rust.display_settings.game_resolution = size(1600, 1080);
    let app = app(support::gamescope(Vec::new()), vec![rust.clone()], cx);
    app.ready(cx).await;
    let doom = NewGame {
        name: "Doom".into(),
        steam_app_id: Some(379720),
        programs: Vec::new(),
        shape: Shape::Native,
        switch_on_start: true,
        restore_on_exit: true,
    };
    app.model
        .update(cx, |model, cx| {
            model.add_with_settings(doom, Some(rust.id), cx)
        })
        .await
        .unwrap();
    let saved = app.on_disk();
    assert_eq!(saved[1].display_settings, rust.display_settings);
    assert!(!saved[1].enabled);
    assert!(saved[1].game.executable_matchers.is_empty());
}

#[gpui::test]
async fn a_failed_quit_keeps_the_app_open_and_says_why(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let rust = game("Rust");
    let id = rust.id;
    let app = app(backend.clone(), vec![rust], cx);
    app.ready(cx).await;
    app.model.update(cx, Model::test);
    app.until(cx, |model| model.locked(id)).await;

    backend.fail_restore();
    let quit = app.model.update(cx, |model, cx| model.quit(cx)).await;

    assert!(quit.is_err());
    app.model.read_with(cx, |model, _| {
        assert_eq!(
            model.problem(),
            Some("Stretched X couldn’t put your desktop back, so it’s still open. Restore your desktop, then quit again.")
        );
    });

    backend.allow_restore();
    app.model
        .update(cx, |model, cx| model.quit(cx))
        .await
        .unwrap();
}

#[gpui::test]
async fn a_refused_quit_stays_explained_until_the_desktop_is_back(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let app = app(backend.clone(), vec![game("Rust")], cx);
    app.ready(cx).await;
    app.model.update(cx, |model, cx| model.test(cx));
    app.until(cx, |model| !model.busy()).await;
    backend.fail_restore();
    let still_open = |model: &Model| {
        model
            .problem()
            .is_some_and(|text| text.contains("it’s still open"))
    };
    let quit = app.model.update(cx, |model, cx| model.quit(cx));
    assert!(quit.await.is_err());

    // The reason can arrive after the answer.
    app.model.update(cx, |model, cx| {
        let reason = AppError::recovery("restore_failed", "status 5");
        model.handle(AppEvent::Critical(reason), cx);
        assert!(still_open(model));
    });

    backend.allow_restore();
    app.model.update(cx, |model, cx| model.restore(cx));
    app.until(cx, |model| !still_open(model)).await;
}

#[gpui::test]
async fn an_older_monitor_list_never_replaces_a_newer_one(cx: &mut TestAppContext) {
    let sizes = [(1920, 1080)];
    let backend = FakeBackend::with_displays(vec![display("display-1", "Older", &sizes)]);
    let app = app(backend.clone(), vec![game("Rust")], cx);
    app.ready(cx).await;

    app.until(cx, |model| !model.looking_for_displays()).await;

    let looks = backend.looks.load(Ordering::Acquire);
    app.model.update(cx, Model::refresh_displays);
    // That look gets its answer, but the interface has not handled it when the monitor changes.
    let give_up = Instant::now() + Duration::from_secs(5);
    while backend.looks.load(Ordering::Acquire) == looks {
        assert!(Instant::now() < give_up, "nobody looked");
        std::thread::sleep(Duration::from_millis(1));
    }
    backend.connect(vec![display("display-1", "Newer", &sizes)]);
    app.model.update(cx, Model::refresh_displays);
    app.until(cx, |model| !model.looking_for_displays()).await;

    let shown = app
        .model
        .read_with(cx, |model, _| model.displays()[0].name.clone());
    assert_eq!(shown, "Newer");
}

#[gpui::test]
async fn a_changed_screen_is_looked_at_again(cx: &mut TestAppContext) {
    let sizes = [(1920, 1080), (1440, 1080)];
    let normal = display("display-1", "LG", &sizes);
    let mut stretched = normal.clone();
    stretched.current_mode.resolution = size(1440, 1080);
    let backend = FakeBackend::with_displays(vec![normal]);
    let app = app(backend.clone(), vec![game("Rust")], cx);
    app.ready(cx).await;

    backend.connect(vec![stretched]);
    app.model.update(cx, Model::test);

    app.until(cx, |model| {
        model.displays()[0].current_mode.resolution == size(1440, 1080)
    })
    .await;
}

static AUTOSTART: Mutex<Vec<bool>> = Mutex::new(Vec::new());

#[gpui::test]
async fn a_setting_that_cannot_be_saved_goes_back(cx: &mut TestAppContext) {
    let record = |enabled| {
        AUTOSTART.lock().unwrap().push(enabled);
        Ok(())
    };
    let folder = tempfile::TempDir::new().unwrap();
    let app = app_in(
        folder,
        FakeBackend::default(),
        Vec::new(),
        with_autostart(record),
        cx,
    );
    app.ready(cx).await;
    // Nothing can be written over a folder.
    let file = app.folder.path().join("settings.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("in the way")).unwrap();

    app.model.update(cx, |model, cx| {
        model.change_settings(|settings| settings.start_with_os = true, cx);
        assert!(model.settings().start_with_os);
    });
    app.until(cx, |model| !model.saving()).await;

    assert_eq!(*AUTOSTART.lock().unwrap(), [true, false]);
    app.model.read_with(cx, |model, _| {
        assert!(!model.settings().start_with_os);
        assert!(model.problem().unwrap().contains("couldn’t save"));
    });
}

#[gpui::test]
async fn autostart_that_windows_refuses_is_not_saved(cx: &mut TestAppContext) {
    let refuse = |_| Err(AppError::backend("autostart_update_failed", "No.", Some(5)));
    let folder = tempfile::TempDir::new().unwrap();
    let app = app_in(
        folder,
        FakeBackend::default(),
        Vec::new(),
        with_autostart(refuse),
        cx,
    );
    app.ready(cx).await;

    app.model.update(cx, |model, cx| {
        model.change_settings(|settings| settings.start_with_os = true, cx);
    });
    app.until(cx, |model| !model.saving()).await;

    assert!(
        !app.runtime
            .block_on(app.service.get_settings())
            .start_with_os
    );
    assert!(!app.model.read_with(cx, |m, _| m.settings().start_with_os));
}

#[gpui::test]
async fn a_test_counts_down_until_it_is_ended_or_left_for_later(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let app = app(backend.clone(), vec![game("Rust")], cx);
    app.ready(cx).await;

    app.model.update(cx, Model::test);
    app.until(cx, |model| model.countdown() == Some(15)).await;
    backend.fail_restore();
    app.model.update(cx, Model::end_test);
    app.until(cx, |model| {
        !model.busy() && model.status().unwrap().restore_failed
    })
    .await;
    app.model.update(cx, Model::keep_test);
    app.until(cx, |model| model.countdown().is_none()).await;
    app.model.read_with(cx, |model, _| {
        assert_eq!(model.status().unwrap().active_profile_ids.len(), 1);
    });

    backend.allow_restore();
    app.model.update(cx, Model::restore);
    app.until(cx, |model| {
        model.status().unwrap().active_profile_ids.is_empty()
    })
    .await;
    app.model.update(cx, Model::test);
    app.until(cx, |model| model.countdown().is_some()).await;
    app.model.update(cx, Model::end_test);
    app.until(cx, |model| {
        model.countdown().is_none() && model.status().unwrap().active_profile_ids.is_empty()
    })
    .await;
}

#[gpui::test]
async fn a_failed_restore_is_told_once(cx: &mut TestAppContext) {
    let backend = FakeBackend::default();
    let rust = game("Rust");
    let id = rust.id;
    let app = app(backend.clone(), vec![rust], cx);
    app.ready(cx).await;
    app.model.update(cx, Model::test);
    app.until(cx, |model| model.locked(id)).await;

    backend.fail_restore.store(true, Ordering::Release);
    app.model.update(cx, Model::restore);
    app.until(cx, |model| model.status().unwrap().restore_failed)
        .await;

    // The game's page and the title bar already say it, until it is repaired.
    app.model.read_with(cx, |model, _| {
        assert_eq!(model.problem(), None);
        assert_eq!(model.problems()[0].code(), "fake_restore_failed");
    });
}

#[gpui::test]
async fn a_failed_settings_write_reinstates_the_previous_shortcut(cx: &mut TestAppContext) {
    use std::{cell::RefCell, rc::Rc};
    use stretchedx_lib::settings::RestoreShortcut::{CtrlAltHome, CtrlAltR};
    let keys = Rc::new(RefCell::new(Vec::new()));
    let registered = keys.clone();
    let system = System {
        register_shortcut: Some(Rc::new(move |key, _| {
            registered.borrow_mut().push(key);
            Ok(Box::new(()))
        })),
        ..support::system()
    };
    let folder = tempfile::TempDir::new().unwrap();
    let path = folder.path().join("settings.json");
    let app = app_in(folder, FakeBackend::default(), vec![], system, cx);
    app.ready(cx).await;
    app.model
        .update(cx, |m, cx| m.set_restore_shortcut(Some(CtrlAltR), cx));
    app.until(cx, |m| !m.saving()).await;
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    app.model
        .update(cx, |m, cx| m.set_restore_shortcut(Some(CtrlAltHome), cx));
    app.until(cx, |m| !m.saving()).await;
    assert_eq!(*keys.borrow(), [CtrlAltR, CtrlAltHome, CtrlAltR]);
    assert_eq!(
        app.model
            .read_with(cx, |m, _| m.settings().restore_shortcut),
        Some(CtrlAltR)
    );
}

#[gpui::test]
async fn a_shortcut_stays_registered_until_replaced_or_turned_off(cx: &mut TestAppContext) {
    use std::rc::Rc;
    use stretchedx_lib::settings::RestoreShortcut::{CtrlAltHome, CtrlAltR, CtrlShiftF11};
    let first = Rc::new(());
    let second = Rc::new(());
    let (a, b) = (Rc::downgrade(&first), Rc::downgrade(&second));
    let system = System {
        register_shortcut: Some(Rc::new(move |key, _| match key {
            CtrlAltR => Ok(Box::new(a.upgrade().unwrap())),
            CtrlAltHome => Ok(Box::new(b.upgrade().unwrap())),
            CtrlShiftF11 => Err(AppError::backend("shortcut_unavailable", "Busy", None)),
        })),
        ..support::system()
    };
    let app = app_in(
        tempfile::TempDir::new().unwrap(),
        FakeBackend::default(),
        vec![],
        system,
        cx,
    );
    app.ready(cx).await;
    let mut choose = |choice| {
        app.model
            .update(cx, |m, cx| m.set_restore_shortcut(choice, cx))
    };
    choose(Some(CtrlAltR));
    assert_eq!(Rc::strong_count(&first), 2);
    choose(Some(CtrlShiftF11));
    assert_eq!(Rc::strong_count(&first), 2);
    choose(Some(CtrlAltHome));
    assert_eq!(Rc::strong_count(&first), 1);
    assert_eq!(Rc::strong_count(&second), 2);
    choose(None);
    assert_eq!(Rc::strong_count(&second), 1);
    app.until(cx, |m| !m.saving()).await;
}

#[gpui::test]
async fn history_explains_a_switch_and_restore_even_without_a_window(cx: &mut TestAppContext) {
    let app = app(FakeBackend::default(), vec![game("Rust")], cx);
    app.ready(cx).await;
    app.watch();
    app.programs.start("Rust.exe");
    app.until(cx, |m| !m.running().is_empty()).await;
    app.programs.stop("Rust.exe");
    app.until(cx, |m| m.running().is_empty()).await;
    app.model.read_with(cx, |model, _| {
        let lines: Vec<_> = model
            .history()
            .iter()
            .map(|item| item.text.as_str())
            .collect();
        assert_eq!(
            lines,
            [
                "Restored the previous settings after Rust.",
                "Switched for Rust · 1920 × 1440 · 240 Hz",
                "Detected Rust.",
            ]
        );
        let report = stretchedx_lib::words::diagnostics(
            model.status().unwrap(),
            model.displays(),
            model.problems(),
        );
        assert!(!report.contains("Detected Rust"));
        assert!(!report.contains("Rust.exe"));
    });
}

#[gpui::test]
async fn history_keeps_only_the_last_fifty_events_and_omits_raw_errors(cx: &mut TestAppContext) {
    use stretchedx_lib::{app::Activity, backend::DriverOutcome};
    let app = app(FakeBackend::default(), vec![], cx);
    app.ready(cx).await;
    app.model.update(cx, |model, cx| {
        model.handle(AppEvent::DesktopRecovered, cx);
        for _ in 0..49 {
            model.handle(
                AppEvent::Activity(Activity::Driver(DriverOutcome::ScalingEnabled)),
                cx,
            );
        }
        model.handle(
            AppEvent::Critical(AppError::backend(
                "private_code",
                "secret device path",
                None,
            )),
            cx,
        );
        model.handle(
            AppEvent::TestCountdown {
                profile_id: Uuid::new_v4(),
                seconds_remaining: 8,
            },
            cx,
        );
        let history = model.history();
        assert_eq!(history.len(), 50);
        assert!(history.front().unwrap().text.contains("logs"));
        assert_eq!(
            history.back().unwrap().text,
            "Turned on full-screen scaling."
        );
        assert!(
            history
                .iter()
                .all(|e| !e.text.contains("secret") && !e.text.contains("private_code"))
        );
    });
}

#[gpui::test]
async fn a_display_test_records_its_start_and_restore_without_countdown_noise(
    cx: &mut TestAppContext,
) {
    let app = app(FakeBackend::default(), vec![game("Rust")], cx);
    app.ready(cx).await;
    app.model.update(cx, Model::test);
    app.until(cx, |m| !m.history().is_empty()).await;
    app.model.update(cx, Model::end_test);
    app.until(cx, |m| m.history().len() >= 2).await;
    app.model.read_with(cx, |m, _| {
        assert_eq!(m.history().len(), 2);
        assert_eq!(m.history()[0].text, "Restored the desktop.");
        assert!(m.history()[1].text.starts_with("Testing Rust"));
    });
}

#[gpui::test]
async fn preset_changes_are_saved_without_touching_the_game_or_its_automation(
    cx: &mut TestAppContext,
) {
    use stretchedx_lib::rules::presets::PresetChange;
    let mut rust = game("Rust");
    rust.enabled = false;
    rust.automation_rules.apply_on_process_start = false;
    let app = app(FakeBackend::default(), vec![rust.clone()], cx);
    app.ready(cx).await;
    app.model.update(cx, |model, cx| {
        model
            .change_preset(PresetChange::Create("Casual".into()), cx)
            .unwrap();
        assert_eq!(
            model
                .change_preset(PresetChange::Rename("default".into()), cx)
                .unwrap_err()
                .code(),
            "preset_name_taken"
        );
        model
            .change_preset(PresetChange::Rename("Competitive".into()), cx)
            .unwrap();
        assert!(model.problem().is_none());
    });
    app.until(cx, |m| !m.saving()).await;
    let [saved] = app.on_disk().try_into().unwrap();
    assert_eq!(saved.preset_name, "Competitive");
    assert_eq!(saved.presets[0].name, "Default");
    assert_eq!(saved.game, rust.game);
    assert_eq!(saved.automation_rules, rust.automation_rules);
    assert!(!saved.enabled);
}

#[gpui::test]
async fn a_running_game_cannot_have_its_preset_replaced(cx: &mut TestAppContext) {
    use stretchedx_lib::rules::presets::PresetChange;
    let rust = game("Rust");
    let app = app(FakeBackend::default(), vec![rust.clone()], cx);
    app.ready(cx).await;
    app.watch();
    app.programs.start("Rust.exe");
    app.until(cx, |m| m.locked(rust.id)).await;
    app.model.update(cx, |model, cx| {
        assert!(
            model
                .change_preset(PresetChange::Create("Casual".into()), cx)
                .is_err()
        );
        assert_eq!(model.selected(), Some(&rust));
    });
    assert_eq!(app.on_disk(), [rust]);
}

#[gpui::test]
async fn steam_stays_closed_if_the_pending_edit_cannot_be_saved(cx: &mut TestAppContext) {
    let profile = game("Example");
    let id = profile.id;
    let app = app(FakeBackend::default(), vec![profile], cx);
    app.ready(cx).await;
    app.model.update(cx, |model, cx| {
        model.edit(|profile| profile.game.name.clear(), cx);
        model.launch_game(id, None, cx);
        assert!(model.launching(id));
    });
    app.until(cx, |model| !model.saving() && !model.launching(id))
        .await;
    assert_eq!(cx.opened_url(), None);
    assert_eq!(app.on_disk()[0].game.name, "Example");
}

#[cfg(target_os = "linux")]
#[gpui::test]
async fn a_direct_launch_tracks_the_child_and_ignores_a_second_press(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("game");
    std::os::unix::fs::symlink("/bin/sh", &path).unwrap();
    std::fs::write(
        dir.path().join("wait-for-exit"),
        r#"
echo started >> starts
for i in 1 2 3 4 5; do
    [ -f done ] && exit 0
    /bin/sleep 1
done
"#,
    )
    .unwrap();
    let mut profile = game("Example");
    let id = profile.id;
    profile.game.steam_app_id = None;
    use stretchedx_lib::integrations::launchers::{Launcher, Target};
    profile.game.launcher = Target::new(Launcher::HeroicEpic, "Quail").map(Box::new);
    profile.game.launch = Some(Box::new(stretchedx_lib::domain::profile::LaunchProgram {
        path,
        arguments: vec!["wait-for-exit".into()],
    }));
    let app = app(FakeBackend::default(), vec![profile], cx);
    app.ready(cx).await;
    app.model.update(cx, |model, cx| {
        model.launch_game(id, None, cx);
        model.launch_game(id, None, cx);
    });
    app.until(cx, |model| model.playing(id)).await;
    app.model
        .update(cx, |model, cx| model.launch_game(id, None, cx));
    std::fs::write(dir.path().join("done"), "").unwrap();
    app.until(cx, |model| !model.playing(id) && !model.launching(id))
        .await;
    assert_eq!(
        std::fs::read_to_string(dir.path().join("starts")).unwrap(),
        "started\n"
    );
}

#[gpui::test]
async fn launching_by_id_uses_the_requested_game_and_can_be_cancelled_before_dispatch(
    cx: &mut TestAppContext,
) {
    let first = game("First");
    let mut second = game("Second");
    second.game.steam_app_id = Some(42);
    second.automation_rules.switch_before_launching = true;
    let id = second.id;
    let backend = FakeBackend::default();
    let app = app(backend.clone(), vec![first, second], cx);
    app.ready(cx).await;
    app.watch();
    app.model.update(cx, |model, cx| {
        assert_eq!(name(model), "First");
        model.launch_game(id, None, cx);
        assert!(model.locked(id));
        model.cancel_launch(id);
    });
    app.until(cx, |model| !model.launching(id)).await;
    assert_eq!(cx.opened_url(), None);
    assert!(backend.calls().is_empty());
    app.model
        .update(cx, |model, cx| model.launch_game(id, None, cx));
    app.wait(cx, |cx| cx.opened_url().is_some()).await;
    assert_eq!(cx.opened_url().as_deref(), Some("steam://rungameid/42"));
    assert_eq!(backend.count(&format!("apply:{id}")), 1);
    app.model.update(cx, |model, _| model.cancel_launch(id));
    app.until(cx, |model| !model.locked(id)).await;
}

use stretchedx_lib::{
    rules::presets::{PresetChange, change},
    system::single_instance::LaunchPreset,
};

fn shortcut_game() -> (GameProfile, LaunchPreset) {
    let mut profile = game("Example");
    profile.ensure_preset_ids();
    let launch = LaunchPreset::new(profile.id, profile.preset_id.unwrap());
    change(&mut profile, PresetChange::Create("Other".into())).unwrap();
    (profile, launch)
}

#[gpui::test]
async fn a_cold_shortcut_waits_for_loading_and_holds_the_selection_for_steam(
    cx: &mut TestAppContext,
) {
    let (profile, launch) = shortcut_game();
    let other = LaunchPreset::new(profile.id, profile.preset_id.unwrap());
    let mut unrelated = game("Unrelated");
    unrelated.game.steam_app_id = Some(42);
    let app = app(FakeBackend::default(), vec![unrelated, profile], cx);
    app.model.update(cx, |model, cx| {
        model.launch_preset(launch, cx);
        model.launch_preset(launch, cx);
        model.launch_preset(other, cx);
    });
    app.wait(cx, |cx| cx.opened_url().is_some()).await;
    assert_eq!(app.on_disk()[1].preset_id, Some(launch.preset));
    app.model.update(cx, |model, cx| {
        assert_eq!(model.selected().unwrap().id, launch.profile);
        assert!(
            model
                .change_preset(PresetChange::Select("Other".into()), cx)
                .is_err()
        );
    });
}

#[gpui::test]
async fn stale_missing_or_ambiguous_shortcuts_leave_the_selection_alone(cx: &mut TestAppContext) {
    let (profile, launch) = shortcut_game();
    let mut expired = launch;
    expired.expires = 0;
    for (games, request) in [
        (vec![profile.clone()], expired),
        (
            vec![profile.clone()],
            LaunchPreset::new(profile.id, Uuid::new_v4()),
        ),
        (vec![profile.clone(), game("Same Steam game")], launch),
        (vec![profile.clone(), profile.clone()], launch),
    ] {
        let app = app(FakeBackend::default(), games.clone(), cx);
        app.ready(cx).await;
        app.model
            .update(cx, |model, cx| model.launch_preset(request, cx));
        app.until(cx, |m| {
            m.problem().is_some() && !m.launching(request.profile)
        })
        .await;
        assert_eq!(cx.opened_url(), None);
        assert_eq!(app.on_disk(), games);
    }
}

#[gpui::test]
async fn a_shortcut_checks_for_external_games_even_when_switching_is_paused(
    cx: &mut TestAppContext,
) {
    let (mut profile, launch) = shortcut_game();
    profile.automation_rules.apply_on_process_start = false;
    let app = app(FakeBackend::default(), vec![profile.clone()], cx);
    app.programs.start("Example.exe");
    app.runtime
        .block_on(app.service.start_automation(app.programs.clone()))
        .unwrap();
    app.ready(cx).await;
    app.model
        .update(cx, |model, cx| model.launch_preset(launch, cx));
    app.until(cx, |m| {
        m.problem().is_some() && !m.launching(launch.profile)
    })
    .await;
    assert_eq!(cx.opened_url(), None);
    assert_eq!(app.on_disk(), [profile]);
}

#[gpui::test]
async fn a_shortcut_does_not_launch_after_a_refused_save(cx: &mut TestAppContext) {
    let (profile, launch) = shortcut_game();
    let app = app(FakeBackend::default(), vec![profile.clone()], cx);
    app.ready(cx).await;
    app.model.update(cx, |model, cx| {
        model.edit(|game| game.game.name.clear(), cx);
        model.launch_preset(launch, cx);
    });
    app.until(cx, |m| !m.saving() && !m.launching(launch.profile))
        .await;
    assert_eq!(cx.opened_url(), None);
    assert_eq!(app.on_disk(), [profile]);
}

#[gpui::test]
async fn a_failed_startup_restore_blocks_a_preset_launch(cx: &mut TestAppContext) {
    use stretchedx_lib::{app::AppPaths, storage::RecoveryJournal};
    let folder = tempfile::tempdir().unwrap();
    let paths = AppPaths::in_directory(folder.path());
    RecoveryJournal::new(paths.recovery_path())
        .write(&support::snapshot("Desktop"))
        .unwrap();
    let backend = FakeBackend::default();
    backend.fail_restore();
    let (game, launch) = shortcut_game();
    let app = app_in(folder, backend, vec![game.clone()], support::system(), cx);
    app.runtime.block_on(app.service.recover_at_startup());
    app.model
        .update(cx, |model, cx| model.launch_preset(launch, cx));
    app.until(cx, |m| {
        m.ready()
            && !m.launching(launch.profile)
            && m.problems()
                .iter()
                .any(|e| e.code() == "display_change_active")
    })
    .await;
    assert!(paths.recovery_path().exists());
    assert_eq!(cx.opened_url(), None);
    assert_eq!(app.on_disk(), [game]);
}

#[cfg(target_os = "linux")]
#[gpui::test]
async fn a_warm_shortcut_passes_saved_arguments_once_after_the_preset_is_on_disk(
    cx: &mut TestAppContext,
) {
    use stretchedx_lib::{app::AppPaths, domain::profile::LaunchProgram};
    let (mut game, launch) = shortcut_game();
    let folder = tempfile::tempdir().unwrap();
    let paths = AppPaths::in_directory(folder.path());
    let path = folder.path().join("game");
    std::os::unix::fs::symlink("/bin/sh", &path).unwrap();
    std::fs::write(
        folder.path().join("record"),
        r#"
cp profiles.json at-launch
printf '%s\n' "$@" >> starts
"#,
    )
    .unwrap();
    game.game.steam_app_id = None;
    game.game.launch = Some(Box::new(LaunchProgram {
        path,
        arguments: vec!["record".into(), "two words".into(), "--updated".into()],
    }));
    let app = app_in(
        folder,
        FakeBackend::default(),
        vec![game],
        support::system(),
        cx,
    );
    app.ready(cx).await;
    app.model.update(cx, |m, cx| {
        m.launch_preset(launch, cx);
        m.launch_preset(LaunchPreset::new(launch.profile, launch.preset), cx);
    });
    app.until(cx, |m| {
        !m.launching(launch.profile) && !m.playing(launch.profile)
    })
    .await;
    app.model.update(cx, |m, cx| {
        m.launch_preset(launch, cx);
        assert!(!m.launching(launch.profile));
    });
    assert_eq!(
        std::fs::read_to_string(app.folder.path().join("starts")).unwrap(),
        "two words\n--updated\n"
    );
    assert_eq!(
        std::fs::read(app.folder.path().join("at-launch")).unwrap(),
        std::fs::read(paths.profiles_path()).unwrap()
    );
    assert_eq!(app.on_disk()[0].preset_id, Some(launch.preset));
}

#[gpui::test]
async fn an_open_launcher_does_not_count_as_the_game_it_starts(cx: &mut TestAppContext) {
    let mut profile = game("Example");
    profile.game.steam_app_id = None;
    profile.game.launch = Some(Box::new(stretchedx_lib::domain::profile::LaunchProgram {
        path: "launcher".into(),
        arguments: vec!["Example".into()],
    }));
    let app = app(FakeBackend::default(), vec![profile], cx);
    app.programs.start("launcher");
    app.watch();
    app.ready(cx).await;
    app.model.update(cx, Model::launch);
    app.until(cx, |m| m.problem().is_some()).await;
    // The deliberately invalid path must reach the standalone dispatcher.
    assert_eq!(
        app.model
            .read_with(cx, |m, _| m.problems().last().unwrap().code().to_owned()),
        "launch_failed"
    );
}

#[gpui::test]
async fn launch_game_explains_a_changed_save_without_suggesting_a_shortcut(
    cx: &mut TestAppContext,
) {
    let mut profile = game("Example");
    let app = app(FakeBackend::default(), vec![profile.clone()], cx);
    app.ready(cx).await;
    profile.preset_name = "Different".into();
    app.runtime
        .block_on(app.service.save_profile(profile))
        .unwrap();
    app.model.update(cx, Model::launch);
    app.until(cx, |m| m.problem().is_some()).await;
    assert_eq!(cx.opened_url(), None);
    assert_eq!(
        app.model
            .read_with(cx, |m, _| m.problem().unwrap().to_owned()),
        "The game’s settings changed. Check them and launch the game again."
    );
}

#[gpui::test]
async fn a_shortcut_saves_the_preset_before_switching_for_launch(cx: &mut TestAppContext) {
    let (mut game, shortcut) = shortcut_game();
    game.automation_rules.switch_before_launching = true;
    let id = game.id;
    let backend = FakeBackend::default();
    let app = app(backend.clone(), vec![game], cx);
    app.ready(cx).await;
    app.watch();
    app.model.update(cx, |m, cx| m.launch_preset(shortcut, cx));
    app.wait(cx, |cx| cx.opened_url().is_some()).await;
    assert_eq!(app.on_disk()[0].preset_id, Some(shortcut.preset));
    assert_eq!(backend.count(&format!("apply:{id}")), 1);
    app.model.update(cx, |m, _| m.cancel_launch(id));
    app.until(cx, |m| !m.locked(id)).await;
}

#[gpui::test]
async fn a_failed_launcher_restores_the_desktop_after_a_shortcut_switch(cx: &mut TestAppContext) {
    use stretchedx_lib::integrations::launchers::{Launcher, Target, unavailable};
    let (mut game, shortcut) = shortcut_game();
    game.game.steam_app_id = None;
    let target = Target::new(Launcher::Lutris, "123").unwrap();
    game.game.launcher = Some(Box::new(target.clone()));
    game.automation_rules.switch_before_launching = true;
    let id = game.id;
    let backend = FakeBackend::default();
    let display = backend.clone();
    let mut system = support::system();
    system.open_launcher = std::sync::Arc::new(move |actual, _| {
        assert_eq!(actual, &target);
        assert_eq!(display.count(&format!("apply:{id}")), 1);
        Err(unavailable())
    });
    let app = app_in(
        tempfile::tempdir().unwrap(),
        backend.clone(),
        vec![game],
        system,
        cx,
    );
    app.ready(cx).await;
    app.watch();
    app.model.update(cx, |m, cx| m.launch_preset(shortcut, cx));
    app.until(cx, |m| {
        m.problem().is_some() && !m.locked(id) && !m.launching(id)
    })
    .await;
    assert_eq!(app.on_disk()[0].preset_id, Some(shortcut.preset));
    assert!(
        backend
            .calls()
            .iter()
            .any(|call| call.starts_with("restore:"))
    );
    assert!(!app.folder.path().join("recovery.json").exists());
}

#[gpui::test]
async fn deferred_plasma_recovery_leaves_gamescope_shortcuts_available(cx: &mut TestAppContext) {
    use stretchedx_lib::{app::AppPaths, backend::choice::PERSISTENT_ID, storage::RecoveryJournal};
    let folder = tempfile::tempdir().unwrap();
    let paths = AppPaths::in_directory(folder.path());
    let mut desktop = support::snapshot("Desktop");
    desktop.backend_id = PERSISTENT_ID.into();
    let journal = RecoveryJournal::new(paths.recovery_path());
    journal.write(&desktop).unwrap();
    let (mut game, launch) = shortcut_game();
    game.automation_rules.switch_before_launching = true;
    let app = app_in(
        folder,
        support::gamescope(vec![]),
        vec![game],
        support::system(),
        cx,
    );
    app.runtime.block_on(app.service.recover_at_startup());
    let status = app.runtime.block_on(app.service.get_status());
    assert!(status.launch_only() && status.recovery_issue.is_some());
    app.ready(cx).await;
    app.model.update(cx, |m, cx| m.launch_preset(launch, cx));
    app.wait(cx, |cx| cx.opened_url().is_some()).await;
    assert_eq!(app.on_disk()[0].preset_id, Some(launch.preset));
    assert_eq!(journal.load().unwrap(), Some(desktop));
}

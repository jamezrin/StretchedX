//! What the window says in each state.

use std::collections::BTreeSet;

use stretchedx_lib::{
    app::{AppStatus, BackendDescriptor, BackendKind, RecoveryState},
    domain::{
        AutomationRules, BackendCapabilities, Display, DisplayMode, DisplaySettings,
        ExecutableMatcher, Game, GameProfile, GpuVendor, Resolution, SCHEMA_VERSION, ScalingMode,
    },
    error::AppError,
    rules::choices::VibranceProblem,
    switching::DESKTOP_NOT_BACK,
    words::{
        Picture, RestoreAction, StatusLine, Tone, diagnostics, explain, game_detail, page_notice,
        picture, preview_rows, restore_action, status_line, test_question, vibrance_problem,
    },
};
use uuid::Uuid;

fn size(text: &str) -> Resolution {
    let (width, height) = text.split_once('x').unwrap();
    Resolution::new(width.parse().unwrap(), height.parse().unwrap()).unwrap()
}

fn settings(game: &str, output: &str, scaling_mode: ScalingMode) -> DisplaySettings {
    DisplaySettings {
        game_resolution: size(game),
        output_resolution: size(output),
        refresh_rate_millihertz: Some(144_000),
        scaling_mode,
        fullscreen: true,
        use_driver_scaling: false,
        color_vibrance: None,
        hdr: None,
        vrr: None,
        keep_desktop_scale: false,
        turn_off_other_monitors: false,
    }
}

fn game(name: &str) -> GameProfile {
    GameProfile {
        preset_id: None,
        preset_name: "Default".into(),
        presets: Vec::new(),
        schema_version: SCHEMA_VERSION,
        id: Uuid::new_v4(),
        game: Game {
            id: Uuid::new_v4(),
            name: name.into(),
            steam_app_id: None,
            executable_matchers: vec![ExecutableMatcher {
                executable_name: "game.exe".into(),
            }],
            launcher: None,
            launch: None,
            artwork: None,
        },
        target_display_id: "main".into(),
        display_settings: settings("1440x1080", "1920x1080", ScalingMode::Stretch),
        automation_rules: AutomationRules {
            apply_on_process_start: true,
            restore_on_final_process_exit: true,
            only_in_front: false,
            wait_before_switching: false,
            switch_before_launching: false,
        },
        enabled: true,
    }
}

fn windows() -> AppStatus {
    AppStatus {
        backend: BackendDescriptor {
            kind: BackendKind::WindowsNative,
            name: "Windows DisplayConfig".into(),
        },
        capabilities: BackendCapabilities {
            launch_wrapping: false,
            ..BackendCapabilities::all()
        },
        switching: None,
        recovery_issue: None,
        automation_paused: false,
        user_pause: None,
        running_profile_ids: BTreeSet::new(),
        pending_launch: None,
        active_profile_ids: BTreeSet::new(),
        recovery: RecoveryState::None,
        restore_failed: false,
        does_not_fit: false,
        startup_errors: Vec::new(),
        test_seconds_remaining: None,
        shutting_down: false,
    }
}

fn gamescope() -> AppStatus {
    AppStatus {
        capabilities: BackendCapabilities {
            physical_switching: false,
            snapshot_restoration: false,
            ..BackendCapabilities::all()
        },
        ..windows()
    }
}

fn recovering(recovery: RecoveryState) -> AppStatus {
    AppStatus {
        automation_paused: true,
        recovery,
        ..windows()
    }
}

fn pending() -> AppStatus {
    recovering(RecoveryState::Pending {
        summary: "snapshot with 2 active path(s)".into(),
    })
}

fn damaged() -> AppStatus {
    recovering(RecoveryState::Failed {
        error: AppError::recovery("invalid_recovery_journal", "line 1"),
    })
}

/// A profile whose settings are on. Automation also reports the ones it switched for.
fn active(profile: &GameProfile) -> AppStatus {
    AppStatus {
        active_profile_ids: BTreeSet::from([profile.id]),
        recovery: RecoveryState::Active {
            summary: "snapshot with 2 active path(s)".into(),
        },
        ..windows()
    }
}

fn display(id: &str) -> Display {
    let mode = |text, rate| DisplayMode::new(size(text), rate).unwrap();
    Display {
        id: id.into(),
        name: "LG UltraGear".into(),
        native_resolution: size("1920x1080"),
        current_mode: mode("1920x1080", 144_000),
        available_modes: vec![mode("1440x1080", 144_000), mode("1920x1080", 144_000)],
        primary: true,
        position: None,
        scaling_driver: None,
        scaling_on: false,
        vibrance_driver: None,
        size_driver: None,
        hdr: None,
        vrr: None,
    }
}

fn quiet(text: &str) -> StatusLine {
    line(text, Tone::Quiet)
}
fn live(text: &str) -> StatusLine {
    line(text, Tone::Live)
}
fn bad(text: &str) -> StatusLine {
    line(text, Tone::Bad)
}
fn line(text: &str, tone: Tone) -> StatusLine {
    StatusLine {
        text: text.into(),
        tone,
    }
}

const NOBODY: BTreeSet<Uuid> = BTreeSet::new();

// The title bar

#[test]
fn the_title_counts_the_games_that_would_switch() {
    let rust = game("Rust");
    let mut off = game("Apex Legends");
    off.automation_rules.apply_on_process_start = false;
    let mut without_program = game("Doom");
    without_program.enabled = false;
    let title = |profiles: &[GameProfile]| status_line(&windows(), profiles, &NOBODY);

    assert_eq!(
        title(&[rust.clone(), game("Counter-Strike 2"), off.clone()]),
        Some(quiet("Watching for 2 games"))
    );
    assert_eq!(
        title(&[rust, off.clone()]),
        Some(quiet("Watching for 1 game"))
    );
    assert_eq!(
        title(&[off, without_program]),
        Some(quiet("No games to watch"))
    );
}

#[test]
fn the_title_names_what_changed_the_screen() {
    let rust = game("Rust");
    let doom = game("Doom");
    let profiles = [rust.clone(), doom.clone()];

    let status = active(&rust);
    assert_eq!(
        status_line(&status, &profiles, &BTreeSet::from([rust.id])),
        Some(live("Rust is running"))
    );
    assert_eq!(
        status_line(&status, &profiles, &NOBODY),
        Some(live("Rust’s settings are on"))
    );

    let both = BTreeSet::from([rust.id, doom.id]);
    let status = AppStatus {
        active_profile_ids: both.clone(),
        ..status
    };
    assert_eq!(
        status_line(&status, &profiles, &both),
        Some(live("2 games are running"))
    );
}

#[test]
fn an_unrestored_desktop_comes_before_everything_else() {
    let rust = game("Rust");
    let profiles = [rust.clone()];
    let failed = AppStatus {
        automation_paused: true,
        restore_failed: true,
        ..active(&rust)
    };

    for status in [&failed, &pending(), &damaged()] {
        assert_eq!(
            status_line(status, &profiles, &BTreeSet::from([rust.id])),
            Some(bad("Desktop not restored"))
        );
    }
}

#[test]
fn nothing_is_claimed_where_no_game_is_watched() {
    assert_eq!(status_line(&gamescope(), &[game("Rust")], &NOBODY), None);
}

#[test]
fn restoring_is_offered_only_when_it_does_something() {
    let rust = game("Rust");

    assert_eq!(restore_action(&windows()), None);
    assert_eq!(restore_action(&gamescope()), None);
    assert_eq!(restore_action(&active(&rust)), Some(RestoreAction::Restore));
    assert_eq!(restore_action(&pending()), Some(RestoreAction::Restore));
    assert_eq!(
        restore_action(&damaged()),
        Some(RestoreAction::StartWatchingAgain)
    );
    // Restoring worked, but starting to watch again did not. Restoring once more retries it.
    let stuck = AppStatus {
        automation_paused: true,
        ..windows()
    };
    assert_eq!(restore_action(&stuck), Some(RestoreAction::Restore));
    assert_eq!(
        status_line(&stuck, std::slice::from_ref(&rust), &NOBODY),
        Some(bad("Not watching for games"))
    );
    assert_eq!(
        page_notice(&rust, &stuck, &[display("main")], &NOBODY),
        Some(bad(
            "Automatic switching has stopped. Restore your desktop to start it again."
        ))
    );
}

// The game list

#[test]
fn the_list_says_what_a_game_will_do() {
    let rust = game("Rust");
    let mut off = rust.clone();
    off.automation_rules.apply_on_process_start = false;
    let mut without_program = rust.clone();
    without_program.enabled = false;

    assert_eq!(
        game_detail(&rust, &windows(), &NOBODY),
        quiet("1440 × 1080")
    );
    assert_eq!(game_detail(&off, &windows(), &NOBODY), quiet("Paused"));
    // Nobody paused this one, but it cannot switch either.
    assert_eq!(
        game_detail(&without_program, &windows(), &NOBODY),
        quiet("Off")
    );
    // Where games are never watched for, there is nothing to pause.
    let without_gamescope = AppStatus {
        capabilities: BackendCapabilities::none(),
        ..windows()
    };
    for linux in [gamescope(), without_gamescope] {
        assert_eq!(game_detail(&off, &linux, &NOBODY), quiet("1440 × 1080"));
    }
    assert_eq!(
        game_detail(&rust, &active(&rust), &BTreeSet::from([rust.id])),
        live("Running")
    );
}

// The game's page

#[test]
fn a_locked_page_says_how_to_unlock_it() {
    let rust = game("Rust");
    let displays = [display("main")];
    let status = active(&rust);

    assert_eq!(
        page_notice(&rust, &status, &displays, &BTreeSet::from([rust.id])),
        Some(live(
            "Close Rust or restore your desktop to change these settings."
        ))
    );
    assert_eq!(
        page_notice(&rust, &status, &displays, &NOBODY),
        Some(live("Restore your desktop to change these settings."))
    );
    assert_eq!(
        page_notice(&game("Doom"), &status, &displays, &NOBODY),
        None
    );
    assert_eq!(page_notice(&rust, &windows(), &displays, &NOBODY), None);
}

#[test]
fn a_failed_restore_is_explained_on_every_page() {
    let displays = [display("main")];
    let notice = |status: &AppStatus| page_notice(&game("Rust"), status, &displays, &NOBODY);

    let unrestored = bad(
        "Stretched X couldn’t put your desktop back, so automatic switching has stopped. Restore your desktop to start it again.",
    );
    assert_eq!(notice(&pending()), Some(unrestored));
    assert_eq!(
        notice(&damaged()),
        Some(bad(
            "Stretched X can’t read the desktop it saved, so it can’t put it back. Check your screen in your system’s display settings, then start watching again."
        ))
    );
}

#[test]
fn a_page_says_what_keeps_the_game_from_switching() {
    let rust = game("Rust");
    let notice = |profile: &GameProfile, displays: &[Display]| {
        page_notice(profile, &windows(), displays, &NOBODY)
    };

    assert_eq!(
        notice(&rust, &[display("other")]),
        Some(bad(
            "This game’s monitor isn’t connected. Connect it, or choose another one below."
        ))
    );
    assert_eq!(
        notice(&rust, &[]),
        Some(bad("This game’s monitor isn’t connected."))
    );

    let mut odd = rust.clone();
    odd.display_settings.game_resolution = size("1234x1000");
    // The player was told when choosing it.
    assert_eq!(notice(&odd, &[display("main")]), None);
    let cannot_show = Some(bad(
        "LG UltraGear can’t show 1234 × 1000. Choose another size.",
    ));
    // Nothing can be added where the monitor itself changes to the game's size.
    let mut gnome = windows();
    gnome.capabilities.signal_follows_game = true;
    assert_eq!(
        page_notice(&odd, &gnome, &[display("main")], &NOBODY),
        cannot_show
    );
    let mut screen = rust.clone();
    screen.display_settings.output_resolution = size("1234x1000");
    assert_eq!(notice(&screen, &[display("main")]), cannot_show);

    let mut cropped = rust.clone();
    cropped.display_settings.scaling_mode = ScalingMode::Fill;
    assert_eq!(notice(&cropped, &[display("main")]), None);
    let mut status = windows();
    status.capabilities.scaling_fill = false;
    assert_eq!(
        page_notice(&cropped, &status, &[display("main")], &NOBODY),
        Some(bad(
            "This game’s scaling isn’t available here. Choose another one."
        ))
    );

    let mut without_program = rust.clone();
    without_program.game.executable_matchers.clear();
    assert_eq!(
        notice(&without_program, &[display("main")]),
        Some(bad("Choose the program that starts when you play Rust."))
    );
}

#[test]
fn a_launch_profile_needs_neither_a_program_nor_a_listed_size() {
    let mut rust = game("Rust");
    rust.game.executable_matchers.clear();
    rust.target_display_id = "gone".into();
    rust.display_settings.game_resolution = size("1234x1000");

    assert_eq!(
        page_notice(&rust, &gamescope(), &[display("main")], &NOBODY),
        Some(quiet(
            "The saved monitor wasn’t detected. Launch options still use the saved sizes."
        ))
    );
}

// The picture

fn shown(game: &str, output: &str, scaling: ScalingMode) -> Picture {
    picture(&settings(game, output, scaling))
}

#[test]
fn an_unscaled_picture_is_the_same_as_the_monitor() {
    let picture = shown("1920x1080", "1920x1080", ScalingMode::Stretch);

    assert_eq!(picture.sentence, "1920 × 1080, the same as your monitor");
    assert_eq!(picture.facts, ["Nothing is scaled"]);
    assert_eq!(picture.frame, (1., 1.));
}

#[test]
fn a_stretched_picture_says_how_much_everything_grows() {
    let wide = shown("1440x1080", "1920x1080", ScalingMode::Stretch);
    assert_eq!(wide.sentence, "1440 × 1080, stretched to fill 1920 × 1080");
    assert_eq!(
        wide.facts,
        ["Everything looks 1.33× wider", "25% fewer pixels to draw"]
    );
    assert_eq!(wide.frame, (1., 1.));

    let tall = shown("1920x1080", "1920x1200", ScalingMode::Stretch);
    assert_eq!(
        tall.facts,
        ["Everything looks 1.11× taller", "10% fewer pixels to draw"]
    );

    let same_shape = shown("1280x720", "2560x1440", ScalingMode::Stretch);
    assert_eq!(
        same_shape.facts,
        ["Nothing is distorted", "75% fewer pixels to draw"]
    );
}

#[test]
fn a_fitted_picture_says_where_the_bars_are() {
    let sides = shown("1440x1080", "1920x1080", ScalingMode::Fit);
    assert_eq!(sides.sentence, "1440 × 1080, with black bars at the sides");
    assert_eq!(
        sides.facts,
        ["Nothing is distorted", "25% fewer pixels to draw"]
    );
    assert_eq!(sides.frame, (0.75, 1.));

    let above = shown("1920x1080", "1920x1200", ScalingMode::Fit);
    assert_eq!(
        above.sentence,
        "1920 × 1080, with black bars above and below"
    );
    assert_eq!(above.frame, (1., 0.9));

    let none = shown("1280x720", "2560x1440", ScalingMode::Fit);
    assert_eq!(none.sentence, "1280 × 720, enlarged to 2560 × 1440");
    assert_eq!(none.frame, (1., 1.));
}

#[test]
fn a_filled_picture_says_what_is_cut_off() {
    let top = shown("1440x1080", "1920x1080", ScalingMode::Fill);
    assert_eq!(
        top.sentence,
        "1440 × 1080, zoomed in until it fills the screen"
    );
    assert_eq!(top.facts[0], "The top and bottom are cut off");
    assert_eq!(top.frame.0, 1.);
    assert!((top.frame.1 - 4. / 3.).abs() < 0.001);

    let sides = shown("1920x1080", "1920x1200", ScalingMode::Fill);
    assert_eq!(sides.facts[0], "The sides are cut off");
}

#[test]
fn an_integer_picture_says_how_large_each_pixel_gets() {
    let exact = shown("1280x720", "2560x1440", ScalingMode::Integer);
    assert_eq!(exact.sentence, "1280 × 720, shown pixel for pixel");
    assert_eq!(exact.facts[0], "Each pixel is drawn 2 × 2");
    assert_eq!(exact.frame, (1., 1.));

    let bordered = shown("1440x1080", "1920x1080", ScalingMode::Integer);
    assert_eq!(bordered.facts[0], "Black borders around the picture");
    assert_eq!(bordered.frame, (0.75, 1.));
}

#[test]
fn drawing_more_pixels_than_the_screen_has_is_said_too() {
    let larger = shown("3840x2160", "1920x1080", ScalingMode::Fit);

    assert_eq!(larger.sentence, "3840 × 2160, shrunk to 1920 × 1080");
    assert_eq!(larger.facts[1], "300% more pixels to draw");
}

// Problems

#[test]
fn problems_are_told_without_internal_terms() {
    let backend = |code: &str| AppError::backend(code, "SetDisplayConfig status 87", Some(87));
    for (error, text) in [
        (
            AppError::validation("profile_in_use", "in use"),
            "Close the game or restore your desktop to change these settings.",
        ),
        (
            AppError::validation("display_change_active", "active"),
            "Restore your desktop first, then try again.",
        ),
        (
            backend("windows_refused_display_mode"),
            "Your monitor doesn’t accept this size and refresh rate. Choose another one.",
        ),
        (
            backend("unsupported_display_mode"),
            "Your monitor doesn’t accept this size and refresh rate. Choose another one.",
        ),
        (
            backend("unlisted_game_size"),
            "Your graphics driver doesn’t accept this game size for your monitor. Choose another one.",
        ),
        (
            backend("display_target_not_found"),
            "This game’s monitor isn’t connected.",
        ),
        (
            AppError::validation("unsafe_windows_restore_topology", "ambiguous"),
            "The desktop that Stretched X saved doesn’t fit the monitors that are connected now.",
        ),
        (
            AppError::validation("invalid_target_display", "no target"),
            "Choose the monitor this game is for.",
        ),
        (
            AppError::unsupported("unsupported_scaling", "no such mode"),
            "This game’s scaling isn’t available here. Choose another one.",
        ),
        (
            backend("windows_display_config_failed"),
            "Windows couldn’t change the screen.",
        ),
        (
            backend(DESKTOP_NOT_BACK),
            "Stretched X couldn’t put your desktop back.",
        ),
        (
            backend("process_list_failed"),
            "Stretched X can’t see which games are running. It keeps trying.",
        ),
        (
            AppError::storage("write_profile_document_failed", "Access denied"),
            "Stretched X couldn’t save this change. Check that your disk isn’t full.",
        ),
        (
            AppError::storage("invalid_profile_document", "line 1"),
            "Stretched X couldn’t read your saved games, so the list is empty. The old file was kept.",
        ),
        (
            AppError::storage("read_profile_document_failed", "Access is denied."),
            "Stretched X couldn’t open your saved games. They’re still on your disk: quit, then open Stretched X again.",
        ),
        (
            AppError::storage("read_settings_failed", "Access is denied."),
            "Stretched X couldn’t open its settings, so it uses the standard ones for now.",
        ),
        (
            AppError::storage("invalid_settings_document", "line 1"),
            "Stretched X couldn’t read its settings, so it uses the standard ones. The old file was kept.",
        ),
        (
            AppError::storage("invalid_steam_manifest", "Could not parse x.acf"),
            "Stretched X couldn’t read Steam’s list of games.",
        ),
    ] {
        assert_eq!(explain(&error), text, "for {}", error.code());
    }
}

fn home() -> String {
    std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap()
}

#[test]
fn any_other_problem_is_shown_as_it_is_without_the_home_folder() {
    let error = AppError::validation("odd", format!("Could not use {}/games.", home()));

    assert_eq!(explain(&error), "Could not use ~/games.");
}

#[test]
fn diagnostics_carry_the_codes_but_nothing_personal() {
    let error = AppError::storage(
        "write_settings_failed",
        format!("Could not access {}/x", home()),
    );
    let refused = AppError::backend("windows_refused_display_mode", "refused", Some(87));
    let displays = [display(r"\\?\DISPLAY#GSM5B08#serial")];

    let text = diagnostics(&windows(), &displays, &[error, refused]);

    assert!(text.contains(env!("CARGO_PKG_VERSION")));
    assert!(text.contains("LG UltraGear: 1920 × 1080 at 144 Hz, native 1920 × 1080"));
    assert!(text.contains("write_settings_failed · Stretched X couldn’t save this change."));
    assert!(
        text.contains("windows_refused_display_mode · 87 · Your monitor doesn’t accept this size")
    );
    assert!(!text.contains(&home()) && !text.contains("GSM5B08"));
}

#[test]
fn a_test_asks_until_when_or_what_to_do_when_it_cannot_end() {
    let testing = |seconds, restore_failed| AppStatus {
        test_seconds_remaining: seconds,
        restore_failed,
        ..windows()
    };

    assert_eq!(test_question(&testing(None, true)), None);
    assert_eq!(
        test_question(&testing(Some(2), false)).unwrap(),
        "Your desktop comes back in 2 seconds."
    );
    assert_eq!(
        test_question(&testing(Some(1), false)).unwrap(),
        "Your desktop comes back in 1 second."
    );
    assert_eq!(
        test_question(&testing(Some(9), true)).unwrap(),
        "Stretched X couldn’t put your desktop back. Try again, or keep it as it is."
    );
}

#[test]
fn picture_and_diagnostics_mention_color_vibrance_when_present() {
    let mut native = settings("1920x1080", "1920x1080", ScalingMode::Native);
    native.color_vibrance = Some(75);
    assert!(
        picture(&native)
            .facts
            .contains(&"Color vibrance at 75%".to_owned())
    );

    let mut stretched = settings("1440x1080", "1920x1080", ScalingMode::Stretch);
    stretched.color_vibrance = Some(90);
    assert!(
        picture(&stretched)
            .facts
            .contains(&"Color vibrance at 90%".to_owned())
    );

    assert_eq!(
        vibrance_problem(VibranceProblem::Unclear),
        "Type a percentage, such as 75%."
    );
    assert_eq!(
        vibrance_problem(VibranceProblem::OutOfRange),
        "Type a percentage from 0% to 100%."
    );

    let mut monitor = display("display-1");
    monitor.vibrance_driver = Some(GpuVendor::Nvidia);
    let report = diagnostics(&windows(), &[monitor], &[]);
    assert!(report.contains("vibrance by NVIDIA"));
}

#[test]
fn the_pause_deadline_is_local_and_never_hides_a_failed_restore() {
    use stretchedx_lib::settings::Pause;
    let end = chrono::Utc::now() + chrono::TimeDelta::hours(1);
    let status = AppStatus {
        user_pause: Some(Pause::Until(end)),
        ..windows()
    };
    let line = |s: &AppStatus| status_line(s, &[], &BTreeSet::new()).unwrap().text;
    assert_eq!(
        line(&status),
        format!(
            "Paused until {}",
            end.with_timezone(&chrono::Local).format("%H:%M")
        )
    );
    assert_eq!(restore_action(&status), None);
    assert_eq!(
        line(&AppStatus {
            restore_failed: true,
            ..status
        }),
        "Desktop not restored"
    );
}

#[test]
fn copying_diagnostics_never_includes_raw_error_details_from_switching() {
    let error = AppError::backend(
        "display_target_not_found",
        r"Example Game on \\?\DISPLAY#secret",
        Some(87),
    );
    let unknown = AppError::backend("another_error", "Example Game on private monitor", None);
    let text = diagnostics(&windows(), &[], &[error, unknown]);
    assert!(text.contains("display_target_not_found · 87"));
    assert!(text.contains("another_error"));
    assert!(!text.contains("Example Game"));
    assert!(!text.contains("DISPLAY#secret"));
}

#[test]
fn matching_monitor_names_use_desktop_positions_and_never_device_paths() {
    use stretchedx_lib::words::monitor_label;
    let mut main = display("secret-main");
    main.position = Some((1920, 1080));
    let other = |id, position| Display {
        primary: false,
        position,
        ..display(id)
    };
    let left = other("private-left", Some((0, 1200)));
    let above = other("private-above", Some((1920, 0)));
    let below = other("private-below", Some((1920, 2160)));
    let screens = [main, left, above, below];
    assert_eq!(
        screens.each_ref().map(|d| monitor_label(d, &screens)),
        [
            "Main · LG UltraGear",
            "Left · LG UltraGear",
            "Above · LG UltraGear",
            "Below · LG UltraGear"
        ]
    );
    let mut unknown = [other("private-b", None), other("private-a", None)];
    assert_eq!(
        monitor_label(&unknown[0], &unknown),
        "Monitor 2 · LG UltraGear"
    );
    unknown.reverse();
    assert_eq!(
        monitor_label(&unknown[1], &unknown),
        "Monitor 2 · LG UltraGear"
    );
    assert_eq!(
        monitor_label(&unknown[0], &unknown),
        "Monitor 1 · LG UltraGear"
    );
}

#[test]
fn the_preview_separates_the_game_size_from_the_signal_and_reports_known_driver_settings() {
    let mut rust = game("Rust");
    let mut monitor = display("main");
    monitor.current_mode.refresh_rate_millihertz = 59_940;
    monitor.hdr = Some(false);
    monitor.scaling_driver = Some(GpuVendor::Nvidia);
    monitor.vibrance_driver = Some(GpuVendor::Nvidia);
    rust.display_settings.hdr = Some(true);
    rust.display_settings.use_driver_scaling = true;
    rust.display_settings.color_vibrance = Some(75);
    let rows = preview_rows(&rust, &monitor, &windows().capabilities);
    assert_eq!(
        rows,
        [
            ("Screen size", "1920 × 1080".into(), "1920 × 1080".into()),
            ("Game size", "—".into(), "1440 × 1080".into()),
            ("Refresh rate", "59.94 Hz".into(), "144 Hz".into()),
            ("Scaling", "—".into(), "Stretch".into()),
            ("HDR", "Off".into(), "On".into()),
            ("Driver scaling", "Off".into(), "On".into()),
            ("Vibrance", "—".into(), "75%".into()),
        ]
    );
}

#[test]
fn the_preview_does_not_guess_a_default_rate_or_a_change_to_hdr() {
    let mut rust = game("Rust");
    let mut monitor = display("main");
    monitor.hdr = Some(true);
    rust.display_settings.refresh_rate_millihertz = None;
    rust.display_settings.game_resolution = rust.display_settings.output_resolution;
    let rows = preview_rows(&rust, &monitor, &windows().capabilities);
    assert!(rows.contains(&("Refresh rate", "144 Hz".into(), "System default".into())));
    assert!(rows.contains(&("HDR", "On".into(), "Unchanged".into())));
    assert!(rows.contains(&("Scaling", "—".into(), "None".into())));
}

#[test]
fn when_the_monitor_follows_the_game_the_preview_shows_one_size_and_the_desktop_choices() {
    let mut rust = game("Rust");
    rust.display_settings.turn_off_other_monitors = true;
    rust.display_settings.hdr = Some(true);
    rust.display_settings.color_vibrance = Some(75);
    let can = BackendCapabilities {
        signal_follows_game: true,
        desktop_scale: true,
        other_monitors_off: true,
        ..windows().capabilities
    };
    let rows = preview_rows(&rust, &display("main"), &can);
    assert_eq!(
        rows,
        [
            ("Screen size", "1920 × 1080".into(), "1440 × 1080".into()),
            ("Refresh rate", "144 Hz".into(), "144 Hz".into()),
            ("Scaling", "—".into(), "Monitor decides".into()),
            ("Desktop scale", "—".into(), "100%".into()),
            ("Other monitors", "—".into(), "Off".into()),
        ]
    );
}

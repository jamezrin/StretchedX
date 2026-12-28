//! The rules behind the interface: which shapes a monitor can show, and what a new game gets.

use std::collections::BTreeSet;

use stretchedx_lib::{
    app::{AppStatus, BackendDescriptor, BackendKind, RecoveryState},
    domain::{
        AutomationRules, BackendCapabilities, Display, DisplayMode, DisplaySettings,
        ExecutableMatcher, Game, GameProfile, Resolution, SCHEMA_VERSION, ScalingMode,
    },
    process::ExecutableCaseSensitivity::{Insensitive, Sensitive},
    programs::{same_program, typed_program_name},
    rules::{
        choices::{
            RateChoice, SizeProblem, VibranceChoice, VibranceProblem, default_display,
            derive_vibrance_choice, game_size_choices, rate_choices, screen_for, screen_of,
            size_choices, typed_game_size, typed_size, typed_vibrance,
        },
        new_game::{
            NewGame, added_profile, added_profile_with_case, new_game_problem, new_game_profile,
            new_game_shapes, program_conflict,
        },
        presets::{PresetChange, change},
        shapes::{
            AspectShape::{self, R4x3, R5x4, R16x9, R16x10, R145x100},
            Screen, Shape, apply_shape, available_shapes, derive_shape, move_to_screen,
            popular_sizes, shape_resolution, with_sizes,
        },
    },
};
use uuid::Uuid;

const SMALL: &str = "800x600 1024x768 1152x864 1280x720 1280x768 1280x800 1280x960 1280x1024 1360x768 1366x768 1600x900 1680x1050";

fn size(text: &str) -> Resolution {
    let (width, height) = text.split_once('x').unwrap();
    Resolution::new(width.parse().unwrap(), height.parse().unwrap()).unwrap()
}

fn mode(text: &str, millihertz: u32) -> DisplayMode {
    DisplayMode::new(size(text), millihertz).unwrap()
}

/// A monitor Windows switches, limited to the modes its driver lists.
fn monitor(native: &str, list: &str) -> Screen {
    Screen {
        native: size(native),
        modes: format!("{list} {native}")
            .split_whitespace()
            .map(|text| mode(text, 60_000))
            .collect(),
        any_game_size: false,
        unlisted_sizes: false,
        signal_follows_game: false,
    }
}

/// Gamescope can draw a game at any size, so only the native size matters.
fn wrapped(native: &str) -> Screen {
    Screen {
        native: size(native),
        modes: Vec::new(),
        any_game_size: true,
        unlisted_sizes: false,
        signal_follows_game: false,
    }
}

fn full_hd() -> Screen {
    monitor("1920x1080", SMALL)
}
fn quad_hd() -> Screen {
    monitor(
        "2560x1440",
        &format!("{SMALL} 1920x1080 1920x1200 1920x1440 1600x1200"),
    )
}
fn ultra_hd() -> Screen {
    monitor(
        "3840x2160",
        &format!("{SMALL} 1920x1080 1920x1200 1920x1440 1600x1200 2560x1440 2560x1600 2048x1536"),
    )
}
fn ultrawide() -> Screen {
    monitor(
        "3440x1440",
        &format!("{SMALL} 1920x1080 1920x1200 1920x1440 1600x1200 2560x1080 2560x1440"),
    )
}
fn laptop() -> Screen {
    monitor(
        "2560x1600",
        &format!("{SMALL} 1920x1080 1920x1200 1920x1440 1600x1200 2560x1440"),
    )
}

/// What the Windows backend can do.
fn windows() -> BackendCapabilities {
    BackendCapabilities {
        scaling_fill: false,
        scaling_integer: false,
        launch_wrapping: false,
        ..BackendCapabilities::all()
    }
}

/// What the GNOME backend can do.
fn gnome() -> BackendCapabilities {
    BackendCapabilities {
        scaling_fit: false,
        signal_follows_game: true,
        ..windows()
    }
}

/// What the Gamescope backend can do.
fn gamescope() -> BackendCapabilities {
    BackendCapabilities {
        physical_switching: false,
        snapshot_restoration: false,
        ..BackendCapabilities::all()
    }
}

fn native_settings(native: &str, hertz: Option<u32>) -> DisplaySettings {
    DisplaySettings {
        game_resolution: size(native),
        output_resolution: size(native),
        refresh_rate_millihertz: hertz.map(|hertz| hertz * 1000),
        scaling_mode: ScalingMode::Native,
        fullscreen: true,
        use_driver_scaling: false,
        color_vibrance: None,
        hdr: None,
        vrr: None,
        keep_desktop_scale: false,
        turn_off_other_monitors: false,
    }
}

fn offered(screen: &Screen) -> Vec<(AspectShape, Resolution)> {
    available_shapes(screen)
        .into_iter()
        .map(|shape| (shape, shape_resolution(shape, screen).unwrap()))
        .collect()
}

fn shapes(list: &[(AspectShape, &str)]) -> Vec<(AspectShape, Resolution)> {
    list.iter()
        .map(|(shape, text)| (*shape, size(text)))
        .collect()
}

fn display(id: &str, native: &str, modes: &[DisplayMode], current: DisplayMode) -> Display {
    Display {
        id: id.into(),
        name: format!("Monitor {id}"),
        native_resolution: size(native),
        current_mode: current,
        available_modes: modes.to_vec(),
        primary: false,
        position: None,
        scaling_driver: None,
        scaling_on: false,
        vibrance_driver: None,
        size_driver: None,
        hdr: None,
        vrr: None,
    }
}

fn status(capabilities: BackendCapabilities) -> AppStatus {
    AppStatus {
        backend: BackendDescriptor {
            kind: BackendKind::Test,
            name: "Test".into(),
        },
        capabilities,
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

fn new_game(name: &str, programs: &[&str], shape: Shape) -> NewGame {
    NewGame {
        name: name.into(),
        steam_app_id: None,
        programs: programs.iter().map(|&program| program.into()).collect(),
        shape,
        switch_on_start: true,
        restore_on_exit: true,
    }
}

fn quad_hd_display(id: &str, hertz: u32) -> Display {
    let modes: Vec<_> = quad_hd()
        .modes
        .iter()
        .flat_map(|mode| {
            [60_000, 240_000].map(|rate| DisplayMode::new(mode.resolution, rate).unwrap())
        })
        .collect();
    display(id, "2560x1440", &modes, mode("2560x1440", hertz * 1000))
}

fn profile(name: &str, steam_app_id: Option<u32>, programs: &[&str]) -> GameProfile {
    GameProfile {
        preset_id: None,
        preset_name: "Default".into(),
        presets: Vec::new(),
        schema_version: SCHEMA_VERSION,
        id: Uuid::new_v4(),
        game: Game {
            id: Uuid::new_v4(),
            name: name.into(),
            steam_app_id,
            executable_matchers: programs
                .iter()
                .map(|&name| ExecutableMatcher {
                    executable_name: name.into(),
                })
                .collect(),
            launcher: None,
            launch: None,
            artwork: None,
        },
        target_display_id: "main".into(),
        display_settings: native_settings("2560x1440", Some(240)),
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

// Shapes on a monitor with fixed modes

#[test]
fn the_largest_real_mode_of_each_narrower_shape_is_offered() {
    assert_eq!(
        offered(&full_hd()),
        shapes(&[
            (R16x10, "1680x1050"),
            (R4x3, "1280x960"),
            (R5x4, "1280x1024")
        ])
    );
    assert_eq!(
        offered(&quad_hd()),
        shapes(&[
            (R16x10, "1920x1200"),
            (R4x3, "1920x1440"),
            (R5x4, "1280x1024")
        ])
    );
    assert_eq!(
        offered(&ultra_hd()),
        shapes(&[
            (R16x10, "2560x1600"),
            (R4x3, "2048x1536"),
            (R5x4, "1280x1024")
        ])
    );
    assert_eq!(
        offered(&ultrawide()),
        shapes(&[
            (R16x9, "2560x1440"),
            (R16x10, "1920x1200"),
            (R4x3, "1920x1440"),
            (R5x4, "1280x1024")
        ])
    );
    assert_eq!(
        offered(&laptop()),
        shapes(&[(R4x3, "1920x1440"), (R5x4, "1280x1024")])
    );
}

#[test]
fn a_shape_the_monitor_has_no_mode_for_is_left_out() {
    assert_eq!(
        available_shapes(&monitor("1920x1080", "1280x720 1680x1050")),
        [R16x10]
    );
}

#[test]
fn a_virtual_mode_larger_than_the_monitor_is_never_offered() {
    let super_sampled = monitor("1920x1080", "1280x960 2880x2160");

    assert_eq!(
        shape_resolution(R4x3, &super_sampled),
        Some(size("1280x960"))
    );
}

// Shapes in a launch wrapper

#[test]
fn a_launch_wrapper_fills_the_monitors_height() {
    assert_eq!(
        offered(&wrapped("1920x1080")),
        shapes(&[
            (R16x10, "1728x1080"),
            (R145x100, "1566x1080"),
            (R4x3, "1440x1080"),
            (R5x4, "1350x1080")
        ])
    );
    assert_eq!(
        offered(&wrapped("2560x1440")),
        shapes(&[
            (R16x10, "2304x1440"),
            (R145x100, "2088x1440"),
            (R4x3, "1920x1440"),
            (R5x4, "1800x1440")
        ])
    );
    assert_eq!(
        offered(&wrapped("3840x2160")),
        shapes(&[
            (R16x10, "3456x2160"),
            (R145x100, "3132x2160"),
            (R4x3, "2880x2160"),
            (R5x4, "2700x2160")
        ])
    );
    assert_eq!(
        offered(&wrapped("3440x1440")),
        shapes(&[
            (R16x9, "2560x1440"),
            (R16x10, "2304x1440"),
            (R145x100, "2088x1440"),
            (R4x3, "1920x1440"),
            (R5x4, "1800x1440")
        ])
    );
    assert_eq!(
        offered(&wrapped("2560x1600")),
        shapes(&[
            (R145x100, "2320x1600"),
            (R4x3, "2134x1600"),
            (R5x4, "2000x1600")
        ])
    );
}

// Choosing a shape

#[test]
fn a_shape_stays_selected_after_it_is_applied() {
    for screen in [
        full_hd(),
        quad_hd(),
        ultra_hd(),
        ultrawide(),
        laptop(),
        wrapped("1920x1080"),
    ] {
        let native = format!("{}x{}", screen.native.width, screen.native.height);
        assert!(!available_shapes(&screen).is_empty());
        for shape in available_shapes(&screen) {
            let shape = Shape::Aspect(shape);
            let applied = apply_shape(
                shape,
                &native_settings(&native, Some(60)),
                &screen,
                &windows(),
            );

            assert_eq!(applied.output_resolution, screen.native);
            assert_eq!(derive_shape(&applied, &screen), shape, "at {native}");
        }
    }
}

#[test]
fn a_new_shape_stretches_because_native_scaling_cannot_change_it() {
    let native = native_settings("2560x1440", Some(60));

    let applied = apply_shape(Shape::Aspect(R4x3), &native, &quad_hd(), &windows());
    assert_eq!(applied.scaling_mode, ScalingMode::Stretch);

    let without_stretch = BackendCapabilities {
        scaling_stretch: false,
        ..windows()
    };
    let applied = apply_shape(Shape::Aspect(R4x3), &native, &quad_hd(), &without_stretch);
    assert_eq!(applied.scaling_mode, ScalingMode::Fit);
}

#[test]
fn a_new_shape_keeps_the_scaling_the_user_chose() {
    let settings = DisplaySettings {
        scaling_mode: ScalingMode::Fit,
        ..native_settings("2560x1440", Some(60))
    };

    let applied = apply_shape(Shape::Aspect(R4x3), &settings, &quad_hd(), &windows());
    assert_eq!(applied.scaling_mode, ScalingMode::Fit);
}

#[test]
fn native_goes_back_to_the_monitors_own_size_and_scaling() {
    let original = native_settings("2560x1440", Some(60));
    let stretched = apply_shape(Shape::Aspect(R4x3), &original, &quad_hd(), &windows());

    let native = apply_shape(Shape::Native, &stretched, &quad_hd(), &windows());

    assert_eq!(native, original);
    assert_eq!(derive_shape(&native, &quad_hd()), Shape::Native);
}

#[test]
fn a_shape_drops_a_refresh_rate_the_monitor_cannot_use() {
    let settings = native_settings("1920x1080", Some(240));

    let applied = apply_shape(Shape::Aspect(R4x3), &settings, &quad_hd(), &windows());
    assert_eq!(applied.refresh_rate_millihertz, None);

    // Without a list of modes nothing says the rate is wrong.
    let applied = apply_shape(
        Shape::Aspect(R4x3),
        &settings,
        &wrapped("1920x1080"),
        &windows(),
    );
    assert_eq!(applied.refresh_rate_millihertz, Some(240_000));
}

#[test]
fn a_shape_that_is_not_available_changes_nothing() {
    let settings = native_settings("1920x1080", Some(60));

    for shape in [Shape::Aspect(R16x9), Shape::Custom] {
        assert_eq!(
            apply_shape(shape, &settings, &full_hd(), &windows()),
            settings
        );
    }
}

#[test]
fn any_other_combination_is_custom() {
    let smaller_game = DisplaySettings {
        game_resolution: size("1600x1200"),
        ..native_settings("2560x1440", Some(60))
    };
    assert_eq!(derive_shape(&smaller_game, &quad_hd()), Shape::Custom);

    let smaller_output = native_settings("1920x1080", Some(60));
    assert_eq!(derive_shape(&smaller_output, &quad_hd()), Shape::Custom);
}

// Moving a profile to another monitor

#[test]
fn another_monitor_keeps_the_shape_at_its_own_size() {
    let settings = apply_shape(
        Shape::Aspect(R4x3),
        &native_settings("2560x1440", Some(60)),
        &quad_hd(),
        &windows(),
    );

    let moved = move_to_screen(Shape::Aspect(R4x3), &settings, &full_hd(), &windows());

    assert_eq!(moved.game_resolution, size("1280x960"));
    assert_eq!(moved.output_resolution, size("1920x1080"));
    assert_eq!(moved.scaling_mode, ScalingMode::Stretch);
}

#[test]
fn another_monitor_without_the_shape_uses_its_native_size() {
    let settings = apply_shape(
        Shape::Aspect(R16x9),
        &native_settings("3440x1440", Some(60)),
        &ultrawide(),
        &windows(),
    );

    let moved = move_to_screen(Shape::Aspect(R16x9), &settings, &full_hd(), &windows());

    assert_eq!(derive_shape(&moved, &full_hd()), Shape::Native);
}

#[test]
fn another_monitor_keeps_the_custom_sizes_it_supports() {
    let settings = DisplaySettings {
        game_resolution: size("1280x960"),
        scaling_mode: ScalingMode::Stretch,
        ..native_settings("2560x1440", Some(240))
    };

    let moved = move_to_screen(Shape::Custom, &settings, &full_hd(), &windows());

    assert_eq!(moved.game_resolution, size("1280x960"));
    assert_eq!(moved.output_resolution, size("1920x1080"));
    assert_eq!(moved.refresh_rate_millihertz, None);
    assert_eq!(moved.scaling_mode, ScalingMode::Stretch);
}

#[test]
fn two_different_sizes_always_get_a_scaling() {
    let native = DisplaySettings {
        scaling_mode: ScalingMode::Native,
        ..native_settings("2560x1440", Some(60))
    };
    let sizes =
        |game, output| with_sizes(&native, size(game), size(output), &quad_hd(), &windows());

    let smaller = sizes("1280x960", "2560x1440");
    assert_eq!(smaller.game_resolution, size("1280x960"));
    // Windows refuses to show two sizes without one.
    assert_eq!(smaller.scaling_mode, ScalingMode::Stretch);
    let same = sizes("1920x1080", "1920x1080");
    assert_eq!(same.scaling_mode, ScalingMode::Native);

    // A monitor that cannot show the old size gets its own instead.
    let moved = move_to_screen(Shape::Custom, &same, &quad_hd(), &windows());
    assert_eq!(moved.scaling_mode, ScalingMode::Native);
    let moved = move_to_screen(
        Shape::Custom,
        &sizes("1280x960", "1280x960"),
        &Screen {
            modes: vec![mode("1280x960", 60_000)],
            native: size("1920x1200"),
            any_game_size: true,
            unlisted_sizes: false,
            signal_follows_game: false,
        },
        &windows(),
    );
    assert_eq!(moved.game_resolution, moved.output_resolution);
}

#[test]
fn a_scaling_that_is_not_there_gives_way_when_the_monitor_is_chosen() {
    let gnomes = Screen {
        signal_follows_game: true,
        ..quad_hd()
    };
    for scaling_mode in [ScalingMode::Fit, ScalingMode::Fill, ScalingMode::Integer] {
        let settings = DisplaySettings {
            game_resolution: size("1920x1440"),
            scaling_mode,
            ..native_settings("2560x1440", None)
        };
        for shape in [Shape::Aspect(R4x3), Shape::Custom] {
            let moved = move_to_screen(shape, &settings, &gnomes, &gnome());
            assert_eq!(moved.scaling_mode, ScalingMode::Stretch);

            // Where it is there, it stays what someone chose.
            let moved = move_to_screen(shape, &settings, &wrapped("2560x1440"), &gamescope());
            assert_eq!(moved.scaling_mode, scaling_mode);
        }

        let unscaled = DisplaySettings {
            scaling_mode,
            ..native_settings("1920x1440", None)
        };
        let moved = move_to_screen(Shape::Custom, &unscaled, &gnomes, &gnome());
        assert_eq!(moved.game_resolution, moved.output_resolution);
        assert_eq!(moved.scaling_mode, ScalingMode::Native);
    }
}

#[test]
fn a_launch_wrapper_keeps_any_custom_game_size() {
    let settings = DisplaySettings {
        game_resolution: size("1111x999"),
        ..native_settings("2560x1440", Some(60))
    };
    let screen = Screen {
        any_game_size: true,
        unlisted_sizes: false,
        ..full_hd()
    };

    let moved = move_to_screen(Shape::Custom, &settings, &screen, &windows());
    assert_eq!(moved.game_resolution, size("1111x999"));
}

#[test]
fn a_size_is_read_as_people_write_it() {
    for text in [
        "1600x1080",
        "1600X1080",
        " 1600 × 1080 ",
        "1600*1080",
        "1600 1080",
    ] {
        assert_eq!(typed_size(text), Ok(size("1600x1080")), "{text}");
    }
    for text in [
        "",
        "1600",
        "1600x",
        "x1080",
        "wide",
        "1600x1080x60",
        "-1600x1080",
        "1,600x1080",
        "1600.5x1080",
    ] {
        assert_eq!(typed_size(text), Err(SizeProblem::Unclear), "{text}");
    }
}

#[test]
fn a_typed_shape_becomes_the_largest_size_that_fits() {
    for (native, text, expected) in [
        ("1920x1080", "1.45:1", "1566x1080"),
        ("2560x1440", "1.45:1", "2088x1440"),
        ("1920x1080", "1.45", "1566x1080"),
        ("1920x1080", "1,45", "1566x1080"),
        ("1920x1080", " 4 : 3 ", "1440x1080"),
        ("1920x1080", "16/10", "1728x1080"),
        ("1920x1080", "16:9", "1920x1080"),
        // Wider than the monitor.
        ("2560x1440", "21:9", "2560x1098"),
        // A size is still a size.
        ("1920x1080", "1600x1080", "1600x1080"),
    ] {
        assert_eq!(
            typed_game_size(text, size(native)),
            Ok(size(expected)),
            "{text}"
        );
    }
    for text in [
        "", "1600", "1.45:", ":1", "wide", "-1.45:1", "1.4.5", "1:2:3", "1e3:1",
    ] {
        let typed = typed_game_size(text, size("1920x1080"));
        assert_eq!(typed, Err(SizeProblem::UnclearGame), "{text}");
    }
    for text in ["0:1", "1:0", "0:0", "1:100", "100:1", "0.0"] {
        let typed = typed_game_size(text, size("1920x1080"));
        assert_eq!(typed, Err(SizeProblem::OutOfRange), "{text}");
    }
}

#[test]
fn popular_stretched_sizes_follow_the_monitors_height() {
    let popular = |screen: &Screen| -> Vec<String> {
        let sizes = popular_sizes(screen).into_iter();
        sizes
            .map(|size| format!("{}x{}", size.width, size.height))
            .collect()
    };
    let any = |screen: Screen| Screen {
        unlisted_sizes: true,
        ..screen
    };
    let on_full_hd = [
        "1728x1080",
        "1680x1050",
        "1566x1080",
        "1440x1080",
        "1280x960",
    ];
    assert_eq!(popular(&any(full_hd())), on_full_hd);
    assert_eq!(popular(&wrapped("1920x1080")), on_full_hd);
    assert_eq!(
        popular(&any(quad_hd())),
        [
            "2304x1440",
            "2240x1400",
            "2088x1440",
            "1920x1440",
            "1706x1280"
        ]
    );
    // They are only offered where a game may have them, and where they are a stretch.
    assert!(popular(&full_hd()).is_empty());
    assert_eq!(
        popular(&wrapped("1920x1200")),
        ["1740x1200", "1600x1200", "1422x1066"]
    );
}

#[test]
fn shapes_without_a_listed_size_are_offered_where_one_can_be_asked_for() {
    let screen = Screen {
        unlisted_sizes: true,
        ..full_hd()
    };

    assert_eq!(shape_resolution(R145x100, &full_hd()), None);
    assert_eq!(shape_resolution(R145x100, &screen), Some(size("1566x1080")));
    // One that the monitor lists comes first.
    assert_eq!(shape_resolution(R16x10, &screen), Some(size("1680x1050")));
    assert!(!screen.may_refuse(size("1680x1050")));
    assert!(screen.may_refuse(size("1566x1080")));
    assert!(!full_hd().may_refuse(size("1566x1080")));
}

#[test]
fn a_typed_size_has_to_be_one_a_screen_could_have() {
    for text in ["320x200", "15360x8640", "1080x1920"] {
        assert_eq!(typed_size(text), Ok(size(text)));
    }
    for text in [
        "0x0",
        "319x200",
        "320x199",
        "15361x8640",
        "19200x10800",
        "99999999999x1080",
    ] {
        assert_eq!(typed_size(text), Err(SizeProblem::OutOfRange), "{text}");
    }
}

// What the lists offer

fn at(resolution: &str, rates: &[u32]) -> Vec<DisplayMode> {
    rates.iter().map(|rate| mode(resolution, *rate)).collect()
}

fn labels(choices: &[RateChoice]) -> Vec<&str> {
    choices.iter().map(|choice| choice.label.as_str()).collect()
}

#[test]
fn refresh_rates_that_look_the_same_are_offered_once() {
    let modes = at(
        "2560x1440",
        &[59_940, 60_000, 119_982, 120_000, 143_981, 144_000],
    );

    let choices = rate_choices(&modes, size("2560x1440"), Some(144_000));

    assert_eq!(
        labels(&choices),
        ["60 Hz", "120 Hz", "144 Hz", "System default"]
    );
    let values: Vec<_> = choices.iter().map(|choice| choice.value).collect();
    assert_eq!(values, [Some(60_000), Some(120_000), Some(144_000), None]);
}

#[test]
fn a_saved_rate_stays_selectable_even_when_it_would_be_merged() {
    let modes = at("2560x1440", &[143_981, 144_000]);

    let choices = rate_choices(&modes, size("2560x1440"), Some(143_981));

    assert_eq!(labels(&choices), ["143.98 Hz", "144 Hz", "System default"]);
}

#[test]
fn a_monitors_only_near_whole_rate_is_named_like_the_box_says() {
    let modes = at("2560x1440", &[59_951, 239_970]);

    let choices = rate_choices(&modes, size("2560x1440"), None);

    assert_eq!(labels(&choices), ["60 Hz", "240 Hz", "System default"]);
}

#[test]
fn only_rates_of_the_chosen_screen_size_are_offered() {
    let mut modes = at("2560x1440", &[60_000, 240_000]);
    modes.extend(at("1920x1440", &[75_000]));

    let choices = rate_choices(&modes, size("1920x1440"), None);

    assert_eq!(labels(&choices), ["75 Hz", "System default"]);
}

#[test]
fn common_rates_and_sizes_are_offered_without_a_detected_monitor() {
    let rates = rate_choices(&[], size("2560x1440"), None);
    assert_eq!(
        rates.first().map(|choice| choice.label.as_str()),
        Some("60 Hz")
    );
    assert!(rates.iter().any(|choice| choice.value == Some(144_000)));

    let screen = wrapped("2560x1440");
    let sizes = size_choices(size("1111x999"), &screen);
    assert!(sizes.contains(&size("1111x999")), "the current size stays");
    assert!(sizes.contains(&size("1920x1080")));
    assert!(
        sizes.contains(&size("1920x1440")),
        "the 4:3 size of this screen"
    );
}

#[test]
fn a_monitors_sizes_are_listed_once_and_in_order() {
    let screen = Screen {
        native: size("1920x1080"),
        modes: [
            at("1920x1080", &[60_000, 144_000]),
            at("1280x960", &[60_000]),
        ]
        .concat(),
        any_game_size: false,
        unlisted_sizes: false,
        signal_follows_game: false,
    };

    assert_eq!(
        size_choices(size("1920x1080"), &screen),
        [size("1280x960"), size("1920x1080")]
    );
}

#[test]
fn only_a_game_can_get_a_size_that_the_monitor_does_not_list() {
    let screen = Screen {
        native: size("1920x1080"),
        modes: at("1920x1080", &[60_000]),
        any_game_size: false,
        unlisted_sizes: true,
        signal_follows_game: false,
    };
    let current = size("1920x1080");

    assert_eq!(size_choices(current, &screen), [current]);
    let game = game_size_choices(current, &screen);
    for popular in [
        "1728x1080",
        "1680x1050",
        "1566x1080",
        "1440x1080",
        "1280x960",
    ] {
        assert!(game.contains(&size(popular)), "{popular}");
    }
}

#[test]
fn a_game_whose_monitor_is_gone_is_measured_by_what_it_was_set_to() {
    let profile = profile("Rust", None, &["RustClient.exe"]);
    let other = display("other", "1920x1080", &[], mode("1920x1080", 60_000));

    let screen = screen_for(&profile, &[other], &windows());

    assert_eq!(screen.native, size("2560x1440"));
    let sizes: Vec<Resolution> = screen.modes.iter().map(|mode| mode.resolution).collect();
    let settings = &profile.display_settings;
    assert_eq!(
        sizes,
        [settings.game_resolution, settings.output_resolution]
    );
}

#[test]
fn a_launch_profile_without_any_monitor_may_use_every_common_size() {
    let profile = profile("Rust", None, &[]);

    let screen = screen_for(&profile, &[], &gamescope());

    assert!(screen.modes.is_empty());
    assert!(size_choices(size("1280x960"), &screen).contains(&size("3440x1440")));
}

#[test]
fn a_launch_profile_without_a_monitor_follows_the_main_one() {
    let profile = GameProfile {
        target_display_id: String::new(),
        ..profile("Rust", None, &[])
    };
    let mut main = display("main", "3440x1440", &[], mode("3440x1440", 175_000));
    main.primary = true;
    let side = display("side", "1920x1080", &[], mode("1920x1080", 60_000));

    let screen = screen_for(&profile, &[side, main], &gamescope());

    assert_eq!(screen.native, size("3440x1440"));
    assert!(screen.any_game_size);
}

#[test]
fn refresh_rates_are_those_of_the_size_the_monitor_gets() {
    let modes = [
        mode("2560x1440", 240_000),
        mode("1920x1440", 120_000),
        mode("1920x1440", 60_000),
    ];
    let display = display("main", "2560x1440", &modes, modes[0]);
    let four_to_three = |can: &BackendCapabilities, rate| {
        let settings = DisplaySettings {
            refresh_rate_millihertz: Some(rate),
            ..native_settings("2560x1440", None)
        };
        let shape = Shape::Aspect(AspectShape::R4x3);
        let screen = screen_of(&display, can);
        let settings = apply_shape(shape, &settings, &screen, can);
        assert_eq!(settings.game_resolution, size("1920x1440"));
        (settings.refresh_rate_millihertz, screen.signal(&settings))
    };

    // Windows scales, so the monitor goes on at its own size.
    assert_eq!(
        four_to_three(&windows(), 240_000),
        (Some(240_000), size("2560x1440"))
    );
    // GNOME does not, and at the game's size this monitor is slower.
    assert_eq!(four_to_three(&gnome(), 240_000), (None, size("1920x1440")));
    assert_eq!(four_to_three(&gnome(), 120_000).0, Some(120_000));
}

// New games

#[test]
fn a_new_game_starts_stretched_and_automatic_on_the_main_monitor() {
    let displays = [
        quad_hd_display("side", 240),
        Display {
            primary: true,
            ..quad_hd_display("main", 240)
        },
    ];
    let game = new_game(" Diablo IV ", &["Diablo IV.exe"], Shape::Aspect(R4x3));

    let profile = new_game_profile(&game, &status(windows()), &displays).unwrap();

    assert_eq!(profile.game.name, "Diablo IV");
    assert_eq!(
        profile.game.executable_matchers[0].executable_name,
        "Diablo IV.exe"
    );
    assert_eq!(profile.target_display_id, "main");
    assert_eq!(profile.display_settings.game_resolution, size("1920x1440"));
    assert_eq!(
        profile.display_settings.output_resolution,
        size("2560x1440")
    );
    assert_eq!(
        profile.display_settings.refresh_rate_millihertz,
        Some(240_000)
    );
    assert_eq!(profile.display_settings.scaling_mode, ScalingMode::Stretch);
    assert!(profile.automation_rules.apply_on_process_start);
    assert!(profile.automation_rules.restore_on_final_process_exit);
    assert!(profile.enabled);
    profile.validate(&windows()).unwrap();
}

#[test]
fn a_new_game_uses_the_native_size_of_a_monitor_that_is_set_lower() {
    let lowered = Display {
        current_mode: mode("1920x1080", 75_000),
        ..quad_hd_display("main", 240)
    };

    let game = new_game("Diablo IV", &["Diablo IV.exe"], Shape::Native);
    let profile = new_game_profile(&game, &status(windows()), &[lowered]).unwrap();

    assert_eq!(
        profile.display_settings.output_resolution,
        size("2560x1440")
    );
    assert_eq!(profile.display_settings.refresh_rate_millihertz, None);
    assert_eq!(profile.display_settings.scaling_mode, ScalingMode::Native);
}

#[test]
fn a_new_game_keeps_the_switches_the_user_set() {
    let game = NewGame {
        restore_on_exit: false,
        ..new_game("Diablo", &["Diablo IV.exe"], Shape::Native)
    };

    let profile =
        new_game_profile(&game, &status(windows()), &[quad_hd_display("main", 240)]).unwrap();

    assert!(profile.automation_rules.apply_on_process_start);
    assert!(!profile.automation_rules.restore_on_final_process_exit);
}

#[test]
fn a_new_launch_profile_never_asks_for_automation() {
    let modes = at("3440x1440", &[60_000, 175_000]);
    let display = display("DP-1", "3440x1440", &modes, mode("3440x1440", 175_000));

    let game = NewGame {
        steam_app_id: Some(730),
        ..new_game("Counter-Strike 2", &[], Shape::Aspect(R4x3))
    };
    let profile = new_game_profile(&game, &status(gamescope()), &[display]).unwrap();

    assert_eq!(profile.target_display_id, "DP-1");
    assert_eq!(profile.game.steam_app_id, Some(730));
    assert_eq!(
        profile.display_settings.output_resolution,
        size("3440x1440")
    );
    assert_eq!(
        profile.display_settings.refresh_rate_millihertz,
        Some(175_000)
    );
    // They count if someone has the monitor switched instead some day.
    assert!(profile.automation_rules.apply_on_process_start);
    assert!(profile.automation_rules.restore_on_final_process_exit);
    assert!(!profile.enabled);
}

#[test]
fn a_new_game_uses_the_first_scaling_that_works_here() {
    let capabilities = BackendCapabilities {
        scaling_native: false,
        ..gamescope()
    };

    let game = new_game("Counter-Strike 2", &[], Shape::Native);
    let profile = new_game_profile(&game, &status(capabilities), &[]).unwrap();

    assert_eq!(profile.display_settings.scaling_mode, ScalingMode::Stretch);
    assert_eq!(profile.target_display_id, "");
}

#[test]
fn a_game_cannot_be_added_without_a_monitor_or_any_scaling() {
    let no_monitor = new_game_problem(&status(windows()), &[]).unwrap();
    assert_eq!(no_monitor.code(), "display_required");
    assert_eq!(
        no_monitor.message,
        "Connect a monitor before adding a game."
    );
    assert_eq!(new_game_problem(&status(gamescope()), &[]), None);

    let no_scaling = status(BackendCapabilities::none());
    let game = new_game("Rust", &[], Shape::Native);
    assert_eq!(
        new_game_profile(&game, &no_scaling, &[])
            .unwrap_err()
            .code(),
        "unsupported_scaling_mode"
    );
}

#[test]
fn shapes_are_only_offered_where_they_can_be_shown() {
    let displays = [quad_hd_display("main", 240)];
    assert_eq!(
        new_game_shapes(&status(windows()), &displays),
        [R16x10, R4x3, R5x4]
    );

    let cannot_scale = BackendCapabilities {
        scaling_stretch: false,
        scaling_fit: false,
        ..windows()
    };
    assert!(new_game_shapes(&status(cannot_scale), &displays).is_empty());
}

#[test]
fn a_game_that_was_already_added_is_recognised() {
    let rust = profile("Rust", Some(252_490), &["RustClient.exe"]);
    let diablo = profile("Diablo IV", None, &["Diablo IV.exe"]);
    let profiles = [rust.clone(), diablo.clone()];

    assert_eq!(added_profile(&profiles, Some(252_490), None), Some(rust.id));
    assert_eq!(
        added_profile(&profiles, None, Some("diablo iv.EXE")),
        Some(diablo.id)
    );
    // Not having a Steam number is not something two games share.
    assert_eq!(added_profile(&profiles, None, Some("other.exe")), None);
    assert_eq!(added_profile(&profiles, Some(730), None), None);
}

#[test]
fn conflicts_use_the_same_file_names_and_case_rules_as_the_watcher() {
    let games = [profile("Rust", None, &["launcher.exe", "RustClient.exe"])];
    assert_eq!(
        program_conflict(&games, None, r"C:\Games\rustclient.EXE", Insensitive),
        Some(&games[0])
    );
    assert_eq!(
        program_conflict(&games, None, "rustclient.exe", Sensitive),
        None
    );
    assert_eq!(
        program_conflict(&games, None, "/games/RustClient.exe", Sensitive),
        Some(&games[0])
    );
    assert_eq!(
        added_profile_with_case(&games, None, Some("rustclient.exe"), Sensitive),
        None
    );
}

#[test]
fn editing_a_game_ignores_its_own_programs_but_finds_other_saved_matches() {
    let games = [
        profile("One", None, &["play.exe", "one.exe"]),
        profile("Two", None, &["play.exe"]),
    ];
    let editing = Some(games[0].id);
    assert_eq!(
        program_conflict(&games, editing, "one.exe", Insensitive),
        None
    );
    assert_eq!(
        program_conflict(&games, editing, "play.exe", Insensitive),
        Some(&games[1])
    );
}

#[test]
fn steam_identity_takes_priority_over_a_shared_program() {
    let games = [
        profile("One", Some(1), &["play.exe"]),
        profile("Two", Some(2), &["other.exe"]),
    ];
    let lookup = |app| added_profile_with_case(&games, Some(app), Some("play.exe"), Insensitive);
    assert_eq!(lookup(2), Some(games[1].id));
    assert_eq!(lookup(3), None);
    assert_eq!(
        added_profile_with_case(&games, None, Some("play.exe"), Sensitive),
        Some(games[0].id)
    );
}

#[test]
fn the_main_monitor_is_the_default_one() {
    let side = display("side", "1920x1080", &[], mode("1920x1080", 60_000));
    let main = Display {
        primary: true,
        ..display("main", "1920x1080", &[], mode("1920x1080", 60_000))
    };

    assert_eq!(default_display(&[side.clone(), main.clone()]), Some(&main));
    assert_eq!(default_display(std::slice::from_ref(&side)), Some(&side));
    assert_eq!(default_display(&[]), None);
}

// Program names

#[test]
fn typed_program_names_become_file_names() {
    let on_windows = |typed| typed_program_name(typed, true);
    assert_eq!(
        on_windows(r#""D:\Games\Diablo IV.exe""#).as_deref(),
        Some("Diablo IV.exe")
    );
    assert_eq!(
        on_windows("D:/Games/Diablo IV.EXE").as_deref(),
        Some("Diablo IV.EXE")
    );
    assert_eq!(
        on_windows(" RustClient ").as_deref(),
        Some("RustClient.exe")
    );
    assert_eq!(
        typed_program_name("RustClient", false).as_deref(),
        Some("RustClient")
    );
    assert_eq!(on_windows("  "), None);
    assert_eq!(on_windows(r"D:\Games\"), None);
}

#[test]
fn program_names_ignore_case_beyond_ascii() {
    assert!(same_program("RustClient.exe", "rustclient.EXE"));
    assert!(same_program("ÉLAN.exe", "élan.exe"));
    assert!(!same_program("Rust.exe", "RustClient.exe"));
}

// Color vibrance choices

#[test]
fn typed_vibrance_accepts_percentages_from_zero_to_one_hundred() {
    assert_eq!(typed_vibrance("0"), Ok(0));
    assert_eq!(typed_vibrance("50%"), Ok(50));
    assert_eq!(typed_vibrance(" 82 % "), Ok(82));
    assert_eq!(typed_vibrance("100%"), Ok(100));
    assert_eq!(typed_vibrance("101"), Err(VibranceProblem::OutOfRange));
    assert_eq!(typed_vibrance("99999%"), Err(VibranceProblem::OutOfRange));
    assert_eq!(typed_vibrance("-5"), Err(VibranceProblem::Unclear));
    assert_eq!(typed_vibrance("vivid"), Err(VibranceProblem::Unclear));
    assert_eq!(typed_vibrance("%"), Err(VibranceProblem::Unclear));
}

#[test]
fn vibrance_choice_distinguishes_unchanged_presets_and_custom_levels() {
    assert_eq!(derive_vibrance_choice(None), VibranceChoice::Unchanged);
    assert_eq!(derive_vibrance_choice(Some(75)), VibranceChoice::Preset(75));
    assert_eq!(derive_vibrance_choice(Some(82)), VibranceChoice::Custom);
}

#[test]
fn switching_presets_restores_each_monitor_and_its_settings_but_keeps_game_rules() {
    let mut game = profile("Rust", Some(252_490), &["RustClient.exe"]);
    let original = game.clone();
    change(&mut game, PresetChange::Create("  Wide  ".into())).unwrap();
    assert_eq!(game.preset_name, "Wide");
    assert_eq!(game.display_settings, original.display_settings);
    assert_eq!(game.target_display_id, original.target_display_id);

    game.target_display_id = "side".into();
    game.display_settings.game_resolution = size("1280x960");
    game.display_settings.color_vibrance = Some(80);
    game.display_settings.turn_off_other_monitors = true;
    game.automation_rules.only_in_front = true;
    change(&mut game, PresetChange::Rename("WIDE".into())).unwrap();
    let wide = game.clone();

    change(&mut game, PresetChange::Select("Default".into())).unwrap();
    assert_eq!(game.display_settings, original.display_settings);
    assert_eq!(game.target_display_id, original.target_display_id);
    assert!(game.automation_rules.only_in_front);
    change(&mut game, PresetChange::Select("WIDE".into())).unwrap();
    assert_eq!(game, wide);
}

#[test]
fn removing_a_preset_activates_the_first_remaining_one_and_keeps_at_least_one() {
    let mut game = profile("Rust", None, &[]);
    let original = game.clone();
    change(&mut game, PresetChange::Create("Side".into())).unwrap();
    game.target_display_id = "side".into();
    change(&mut game, PresetChange::Create("Third".into())).unwrap();
    change(&mut game, PresetChange::Remove).unwrap();
    assert_eq!(game.preset_name, "Default");
    assert_eq!(game.target_display_id, original.target_display_id);
    change(&mut game, PresetChange::Remove).unwrap();
    assert_eq!(game.preset_name, "Side");
    assert_eq!(game.target_display_id, "side");
    let last = game.clone();
    assert_eq!(
        change(&mut game, PresetChange::Remove).unwrap_err().code(),
        "last_preset"
    );
    assert_eq!(game, last);
}

#[test]
fn invalid_preset_choices_leave_the_game_untouched() {
    let mut game = profile("Rust", None, &[]);
    change(&mut game, PresetChange::Create("Écran".into())).unwrap();
    let before = game.clone();
    for (action, code) in [
        (PresetChange::Create(" écran ".into()), "preset_name_taken"),
        (PresetChange::Create("default".into()), "preset_name_taken"),
        (PresetChange::Rename("DEFAULT".into()), "preset_name_taken"),
        (PresetChange::Rename(" \t".into()), "preset_name_empty"),
        (
            PresetChange::Create("界".repeat(41)),
            "preset_name_too_long",
        ),
        (PresetChange::Select("Missing".into()), "preset_not_found"),
    ] {
        assert_eq!(change(&mut game, action).unwrap_err().code(), code);
        assert_eq!(game, before);
    }
    change(&mut game, PresetChange::Rename("界".repeat(40))).unwrap();
}

#[test]
fn legacy_presets_get_permanent_ids_only_when_requested() {
    let mut game = profile("Game", None, &[]);
    change(&mut game, PresetChange::Create("Wide".into())).unwrap();
    let mut legacy = serde_json::to_value(&game).unwrap();
    legacy.as_object_mut().unwrap().remove("presetId");
    legacy["presets"][0].as_object_mut().unwrap().remove("id");
    let mut game: GameProfile = serde_json::from_value(legacy).unwrap();
    assert_eq!(game.preset_id, None);
    assert_eq!(game.presets[0].id, None);
    game.ensure_preset_ids();
    let wide = game.preset_id.unwrap();
    let default = game.presets[0].id.unwrap();
    assert_ne!(wide, default);
    change(&mut game, PresetChange::Rename("Tall".into())).unwrap();
    game = serde_json::from_value(serde_json::to_value(game).unwrap()).unwrap();
    assert_eq!(game.preset_id, Some(wide));
    change(&mut game, PresetChange::Select("Default".into())).unwrap();
    assert_eq!(game.preset_id, Some(default));
    change(&mut game, PresetChange::Remove).unwrap();
    assert_eq!(game.preset_id, Some(wide));
    change(&mut game, PresetChange::Create("Default".into())).unwrap();
    assert!(![default, wide].contains(&game.preset_id.unwrap()));
    game.preset_id = Some(wide);
    assert!(serde_json::from_value::<GameProfile>(serde_json::to_value(game).unwrap()).is_err());
}

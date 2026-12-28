//! Switching on GNOME, with a pretend GNOME. `tests/real_gnome.rs` asks a real one.

mod support;

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use stretchedx_lib::{
    backend::{
        DisplayBackend, does_not_fit,
        gnome::{
            DisplayConfig, GnomeBackend,
            layout::{Area, Desktop, Layout, Mode, ModeId, Monitor, MonitorId, Output, Picture},
        },
    },
    domain::{GameProfile, Resolution, ScalingMode},
    error::AppError,
};
use support::size;
use uuid::Uuid;

const PHYSICAL: u32 = 2;

/// Remembers what it was asked for, and refuses plans for another moment like GNOME does.
#[derive(Clone)]
struct Gnome(Arc<Mutex<State>>);

struct State {
    desktop: Desktop,
    applied: Vec<Layout>,
    /// Happens right before the next change arrives.
    meanwhile: Option<Desktop>,
    ignores_changes: bool,
    reject_variable: bool,
}

impl Gnome {
    fn new(desktop: Desktop) -> Self {
        Self(Arc::new(Mutex::new(State {
            desktop,
            applied: Vec::new(),
            meanwhile: None,
            ignores_changes: false,
            reject_variable: false,
        })))
    }

    fn backend(&self) -> GnomeBackend<Self> {
        GnomeBackend::new(self.clone())
    }

    fn layout(&self) -> Layout {
        self.0.lock().unwrap().desktop.layout.clone()
    }

    fn becomes(&self, desktop: Desktop) {
        self.0.lock().unwrap().desktop = desktop;
    }

    fn changes(&self) -> usize {
        self.0.lock().unwrap().applied.len()
    }
}

#[async_trait]
impl DisplayConfig for Gnome {
    async fn desktop(&self) -> Result<Desktop, AppError> {
        Ok(self.0.lock().unwrap().desktop.clone())
    }

    async fn apply(&self, planned_for: &Desktop, layout: &Layout) -> Result<(), AppError> {
        let mut state = self.0.lock().unwrap();
        if let Some(desktop) = state.meanwhile.take() {
            state.desktop = desktop;
        }
        if planned_for.serial != state.desktop.serial {
            return Err(AppError::backend("stale", "Stale information.", None));
        }
        if state.reject_variable && layout.areas[0].outputs[0].mode.variable {
            return Err(AppError::backend("refused", "Variable mode refused", None));
        }
        state.applied.push(layout.clone());
        if !state.ignores_changes {
            state.desktop.layout = layout.clone();
            state.desktop.serial += 1;
        }
        Ok(())
    }
}

fn mode((width, height): (u32, u32), millihertz: u32) -> Mode {
    Mode {
        id: ModeId {
            id: format!("{width}x{height}@{millihertz}"),
            resolution: size(width, height),
            refresh_rate_millihertz: millihertz,
            variable: false,
        },
        scales: vec![1., 1.25, 2.],
        preferred: false,
        interlaced: false,
    }
}

/// A 1440p monitor that is slower at some sizes.
fn monitor(connector: &str, product: &str) -> Monitor {
    let mut native = mode((2560, 1440), 239_970);
    native.preferred = true;
    Monitor {
        id: MonitorId {
            connector: connector.into(),
            vendor: "GSM".into(),
            product: product.into(),
            serial: format!("serial of {product}"),
        },
        name: format!("The {product}"),
        modes: vec![
            native,
            mode((2560, 1440), 59_951),
            mode((1920, 1440), 239_970),
            mode((1920, 1440), 60_000),
            mode((1280, 960), 75_000),
        ],
    }
}

fn area(monitor: &Monitor, x: i32, y: i32) -> Area {
    Area {
        x,
        y,
        scale: 1.,
        transform: 0,
        primary: false,
        outputs: vec![Output {
            monitor: monitor.id.clone(),
            mode: monitor.modes[0].id.clone(),
            picture: Picture::default(),
        }],
    }
}

/// Monitors with their places. The first one is the main one.
fn desktop(monitors: &[(Monitor, i32, i32)]) -> Desktop {
    let mut areas: Vec<Area> = monitors
        .iter()
        .map(|(monitor, x, y)| area(monitor, *x, *y))
        .collect();
    areas[0].primary = true;
    Desktop {
        serial: 1,
        monitors: monitors
            .iter()
            .map(|(monitor, ..)| monitor.clone())
            .collect(),
        layout: Layout {
            mode: 1,
            areas,
            off: Vec::new(),
            for_lease: Vec::new(),
        },
        can_set_layout_mode: true,
        one_scale_for_all: false,
    }
}

fn game(display_id: &str, resolution: Resolution, rate: Option<u32>) -> GameProfile {
    let mut game = support::profile(Uuid::new_v4(), "game.exe");
    game.target_display_id = display_id.into();
    game.display_settings.game_resolution = resolution;
    game.display_settings.refresh_rate_millihertz = rate;
    game
}

const MAIN: &str = "GSM|main|serial of main";

fn four_to_three() -> GameProfile {
    game(MAIN, size(1920, 1440), Some(239_970))
}

async fn switch(gnome: &Gnome, game: &GameProfile) -> Result<(), AppError> {
    let backend = gnome.backend();
    let before = backend.snapshot(game).await?;
    backend.apply(game, &before).await
}

fn places(layout: &Layout) -> Vec<(i32, i32)> {
    layout.areas.iter().map(|area| (area.x, area.y)).collect()
}

#[tokio::test]
async fn a_game_gets_its_size_and_the_desktop_comes_back_exactly() {
    let mut desk = desktop(&[
        (monitor("DP-1", "main"), 0, 0),
        (monitor("DP-2", "side"), 2048, 0),
    ]);
    desk.layout.areas[0].scale = 1.25;
    desk.layout.areas[0].outputs[0].picture = Picture {
        underscanning: Some(false),
        color_mode: Some(1),
        rgb_range: Some(2),
    };
    let gnome = Gnome::new(desk.clone());
    let backend = gnome.backend();
    let game = four_to_three();

    let before = backend.snapshot(&game).await.unwrap();
    backend.apply(&game, &before).await.unwrap();

    let main = &gnome.layout().areas[0];
    assert_eq!(main.outputs[0].mode.id, "1920x1440@239970");
    // A scaled desktop would give the game fewer pixels.
    assert!((main.scale - 1.).abs() < f64::EPSILON);
    // Colours and the like would be lost if they were not sent along.
    assert_eq!(
        main.outputs[0].picture,
        desk.layout.areas[0].outputs[0].picture
    );
    assert_eq!(places(&gnome.layout()), [(0, 0), (1920, 0)]);

    // As it is read back from the recovery file.
    let saved = serde_json::from_str(&serde_json::to_string(&before).unwrap()).unwrap();
    backend.restore(&saved).await.unwrap();
    assert_eq!(gnome.layout(), desk.layout);
    backend.restore(&saved).await.unwrap();
    assert_eq!(gnome.changes(), 2, "nothing is left to put back");
}

#[tokio::test]
async fn monitors_stay_in_touch_when_one_shrinks() {
    let [main, side, low] = ["main", "side", "low"].map(|name| monitor(name, name));
    let small = || game(MAIN, size(1280, 960), None);
    for (monitors, expected) in [
        (
            vec![(main.clone(), 0, 0), (side.clone(), 2560, 0)],
            vec![(0, 0), (1280, 0)],
        ),
        (
            vec![(main.clone(), 0, 0), (low.clone(), 0, 1440)],
            vec![(0, 0), (0, 960)],
        ),
        // On the other sides nothing has to move.
        (
            vec![
                (main.clone(), 2560, 1440),
                (side.clone(), 0, 1440),
                (low.clone(), 2560, 0),
            ],
            vec![(2560, 1440), (0, 1440), (2560, 0)],
        ),
        // Only the lower part of the edge was shared, so what is left is a row.
        (
            vec![(main.clone(), 0, 0), (side.clone(), 2560, 1200)],
            vec![(0, 0), (1280, 0)],
        ),
        // Around the smaller corner the other two would overlap, so they become a row too.
        (
            vec![
                (main.clone(), 0, 0),
                (side.clone(), 2560, 0),
                (low.clone(), 0, 1440),
            ],
            vec![(0, 0), (3840, 0), (1280, 0)],
        ),
    ] {
        let gnome = Gnome::new(desktop(&monitors));

        switch(&gnome, &small()).await.unwrap();

        assert_eq!(places(&gnome.layout()), expected);
    }
}

#[tokio::test]
async fn a_turned_monitor_takes_the_place_of_its_turned_size() {
    let mut desk = desktop(&[
        (monitor("DP-1", "main"), 0, 0),
        (monitor("DP-2", "side"), 1440, 0),
    ]);
    desk.layout.areas[0].transform = 1;
    let gnome = Gnome::new(desk);

    switch(&gnome, &game(MAIN, size(1280, 960), None))
        .await
        .unwrap();

    assert_eq!(places(&gnome.layout()), [(0, 0), (960, 0)]);
}

#[tokio::test]
async fn a_scale_that_all_monitors_share_changes_for_all_or_none() {
    let mut desk = desktop(&[
        (monitor("DP-1", "main"), 0, 0),
        (monitor("DP-2", "side"), 2560, 0),
    ]);
    desk.layout.mode = PHYSICAL;
    desk.one_scale_for_all = true;
    for area in &mut desk.layout.areas {
        area.scale = 2.;
    }
    let gnome = Gnome::new(desk.clone());
    switch(&gnome, &four_to_three()).await.unwrap();
    let scales = |gnome: &Gnome| {
        gnome
            .layout()
            .areas
            .iter()
            .map(|area| area.scale)
            .collect::<Vec<_>>()
    };
    assert_eq!(scales(&gnome), [2., 2.]);
    assert_eq!(places(&gnome.layout()), [(0, 0), (1920, 0)]);

    // A small size cannot be scaled that much.
    for mode in &mut desk.monitors[0].modes[2..] {
        mode.scales = vec![1.];
    }
    let gnome = Gnome::new(desk);
    switch(&gnome, &four_to_three()).await.unwrap();
    assert_eq!(scales(&gnome), [1., 1.]);
}

#[tokio::test]
async fn a_game_can_keep_the_scale_of_the_desktop() {
    let mut desk = desktop(&[
        (monitor("DP-1", "main"), 0, 0),
        (monitor("DP-2", "side"), 1280, 0),
    ]);
    desk.layout.areas[0].scale = 2.;
    let mut game = four_to_three();
    game.display_settings.keep_desktop_scale = true;
    let gnome = Gnome::new(desk.clone());

    switch(&gnome, &game).await.unwrap();

    let same = |scale: f64, expected: f64| (scale - expected).abs() < f64::EPSILON;
    assert!(same(gnome.layout().areas[0].scale, 2.));
    assert_eq!(places(&gnome.layout()), [(0, 0), (960, 0)]);

    // Not every size has every scale.
    desk.monitors[0].modes[2].scales = vec![1., 1.5];
    let gnome = Gnome::new(desk);
    switch(&gnome, &game).await.unwrap();
    assert!(same(gnome.layout().areas[0].scale, 1.5));
}

#[tokio::test]
async fn the_other_monitors_go_off_and_come_back() {
    let names = ["main", "side", "tv"];
    let [main, side, tv] = names.map(|name| monitor(name, name));
    let mut desk = desktop(&[(side.clone(), 0, 0), (main.clone(), 2560, 0)]);
    // This one was off before, and has to stay off.
    desk.monitors.push(tv.clone());
    desk.layout.off.push(tv.id.clone());
    let gnome = Gnome::new(desk.clone());
    let backend = gnome.backend();
    let mut game = four_to_three();
    game.display_settings.turn_off_other_monitors = true;

    let before = backend.snapshot(&game).await.unwrap();
    backend.apply(&game, &before).await.unwrap();

    let layout = gnome.layout();
    assert_eq!(places(&layout), [(0, 0)]);
    assert_eq!(layout.areas[0].outputs[0].monitor, main.id);
    // GNOME wants one main monitor.
    assert!(layout.areas[0].primary);
    assert_eq!(layout.off, [tv.id, side.id]);

    backend.restore(&before).await.unwrap();
    assert!(gnome.layout().same_as(&desk.layout));
}

#[tokio::test]
async fn the_refresh_rate_is_one_the_monitor_has_at_that_size() {
    let chosen = async |resolution, rate| {
        let gnome = Gnome::new(desktop(&[(monitor("DP-1", "main"), 0, 0)]));
        switch(&gnome, &game(MAIN, resolution, rate)).await?;
        Ok::<_, AppError>(
            gnome.layout().areas[0].outputs[0]
                .mode
                .refresh_rate_millihertz,
        )
    };

    assert_eq!(chosen(size(1920, 1440), Some(60_000)).await, Ok(60_000));
    // The system's choice stays as near to the desktop's as it can.
    assert_eq!(chosen(size(1920, 1440), None).await, Ok(239_970));
    assert_eq!(chosen(size(1280, 960), None).await, Ok(75_000));
    let refused = chosen(size(1280, 960), Some(239_970)).await.unwrap_err();
    assert_eq!(refused.code(), "unsupported_display_mode");
}

#[tokio::test]
async fn a_variable_refresh_rate_stays_on() {
    let mut main = monitor("DP-1", "main");
    for index in [0, 2] {
        let mut variable = main.modes[index].clone();
        variable.id.id += "+vrr";
        variable.id.variable = true;
        main.modes.push(variable);
    }
    let mut desk = desktop(&[(main.clone(), 0, 0)]);
    desk.layout.areas[0].outputs[0].mode = main.modes[5].id.clone();
    let gnome = Gnome::new(desk);

    switch(&gnome, &four_to_three()).await.unwrap();

    let mode = &gnome.layout().areas[0].outputs[0].mode;
    assert_eq!(mode.id, "1920x1440@239970+vrr");
}

#[tokio::test]
async fn what_cannot_be_switched_is_refused_without_a_change() {
    let [main, side] = ["main", "side"].map(|name| monitor(name, name));
    let mut mirrored = desktop(&[(main.clone(), 0, 0)]);
    mirrored.monitors.push(side.clone());
    let same = area(&side, 0, 0).outputs;
    mirrored.layout.areas[0].outputs.extend(same);
    let mut off = desktop(&[(side, 0, 0)]);
    off.layout.off.push(main.id.clone());
    off.monitors.push(main);

    for (desk, code) in [
        (mirrored, "mirrored_monitor"),
        (off, "display_target_not_found"),
    ] {
        let gnome = Gnome::new(desk);
        let error = switch(&gnome, &four_to_three()).await.unwrap_err();
        assert_eq!(error.code(), code);
        assert_eq!(gnome.changes(), 0);
    }
}

#[tokio::test]
async fn a_scaling_that_gnome_knows_nothing_of_is_refused() {
    let gnome = Gnome::new(desktop(&[(monitor("DP-1", "main"), 0, 0)]));
    let mut game = four_to_three();
    game.display_settings.scaling_mode = ScalingMode::Fit;

    let error = switch(&gnome, &game).await.unwrap_err();

    assert_eq!(error.code(), "unsupported_scaling");
    assert_eq!(gnome.changes(), 0);
}

#[tokio::test]
async fn monitors_that_change_meanwhile_are_planned_for_again() {
    let desk = desktop(&[
        (monitor("DP-1", "main"), 0, 0),
        (monitor("DP-2", "side"), 2560, 0),
    ]);
    let gnome = Gnome::new(desk.clone());
    let mut moved = desk;
    moved.serial = 7;
    moved.layout.areas[1].y = 100;
    gnome.0.lock().unwrap().meanwhile = Some(moved);

    switch(&gnome, &four_to_three()).await.unwrap();

    assert_eq!(places(&gnome.layout()), [(0, 0), (1920, 100)]);
    assert_eq!(gnome.changes(), 1);
}

#[tokio::test]
async fn a_monitor_plugged_in_after_saving_stops_the_switch() {
    let main = monitor("DP-1", "main");
    let gnome = Gnome::new(desktop(&[(main.clone(), 0, 0)]));
    let backend = gnome.backend();
    let before = backend.snapshot(&four_to_three()).await.unwrap();
    gnome.becomes(desktop(&[(main, 0, 0), (monitor("DP-2", "side"), 2560, 0)]));

    let error = backend.apply(&four_to_three(), &before).await.unwrap_err();

    assert!(does_not_fit(&error));
    assert_eq!(gnome.changes(), 0);
}

#[tokio::test]
async fn a_change_that_did_not_happen_is_a_failure() {
    let gnome = Gnome::new(desktop(&[(monitor("DP-1", "main"), 0, 0)]));
    gnome.0.lock().unwrap().ignores_changes = true;

    let error = switch(&gnome, &four_to_three()).await.unwrap_err();

    assert_eq!(error.code(), "display_topology_verification_failed");
}

#[tokio::test]
async fn the_desktop_comes_back_on_other_connectors_but_not_on_other_monitors() {
    let [main, side] = ["main", "side"].map(|name| monitor(name, name));
    let gnome = Gnome::new(desktop(&[(main.clone(), 0, 0), (side.clone(), 2560, 0)]));
    let backend = gnome.backend();
    let before = backend.snapshot(&four_to_three()).await.unwrap();

    let docked = |name: &str| monitor(&format!("dock-{name}"), name);
    gnome.becomes(desktop(&[
        (docked("side"), 0, 0),
        (docked("main"), 2560, 0),
    ]));
    backend.restore(&before).await.unwrap();
    let main_area = &gnome.layout().areas[0];
    assert_eq!(main_area.outputs[0].monitor.connector, "dock-main");
    assert_eq!(places(&gnome.layout()), [(0, 0), (2560, 0)]);

    for others in [
        vec![(main.clone(), 0, 0)],
        vec![(main.clone(), 0, 0), (monitor("side", "another"), 2560, 0)],
        vec![
            (main, 0, 0),
            (side, 2560, 0),
            (monitor("tv", "tv"), 5120, 0),
        ],
    ] {
        gnome.becomes(desktop(&others));
        let changes = gnome.changes();
        assert!(does_not_fit(&backend.restore(&before).await.unwrap_err()));
        assert_eq!(gnome.changes(), changes);
    }
}

#[tokio::test]
async fn a_desktop_saved_by_something_else_is_left_alone() {
    let gnome = Gnome::new(desktop(&[(monitor("DP-1", "main"), 0, 0)]));

    let error = gnome.backend().restore(&support::snapshot("Windows")).await;

    assert!(does_not_fit(&error.unwrap_err()));
    assert_eq!(gnome.changes(), 0);
}

#[tokio::test]
async fn monitors_with_the_same_name_report_their_places_on_the_desktop() {
    let gnome = Gnome::new(desktop(&[
        (monitor("DP-1", "twin"), 2560, 0),
        (monitor("DP-2", "twin"), 0, 120),
    ]));
    let displays = gnome.backend().list_displays().await.unwrap();

    assert_eq!(displays[0].name, displays[1].name);
    assert_eq!(displays[0].position, Some((2560, 0)));
    assert_eq!(displays[1].position, Some((0, 120)));
}

#[tokio::test]
async fn monitors_keep_their_name_on_another_connector_unless_they_are_twins() {
    let named = async |monitors: &[(Monitor, i32, i32)]| {
        let displays = Gnome::new(desktop(monitors))
            .backend()
            .list_displays()
            .await;
        let ids = displays.unwrap().into_iter().map(|display| display.id);
        ids.collect::<Vec<_>>()
    };
    assert_eq!(named(&[(monitor("DP-1", "main"), 0, 0)]).await, [MAIN]);
    assert_eq!(named(&[(monitor("DP-9", "main"), 0, 0)]).await, [MAIN]);

    let twins = [
        (monitor("DP-1", "main"), 0, 0),
        (monitor("DP-2", "main"), 2560, 0),
    ];
    assert_eq!(
        named(&twins).await,
        [format!("{MAIN}|DP-1"), format!("{MAIN}|DP-2")]
    );
    let gnome = Gnome::new(desktop(&twins));
    let second = game(&format!("{MAIN}|DP-2"), size(1280, 960), None);
    switch(&gnome, &second).await.unwrap();
    let sizes = gnome.layout().areas;
    let sizes = sizes.iter().map(|area| area.outputs[0].mode.resolution);
    assert_eq!(
        sizes.collect::<Vec<_>>(),
        [size(2560, 1440), size(1280, 960)]
    );
}

#[tokio::test]
async fn the_requested_variant_comes_before_the_nearest_rate_and_a_missing_variant_only_warns() {
    let mut main = monitor("DP-1", "main");
    for index in [0, 3] {
        let mut mode = main.modes[index].clone();
        mode.id.variable = true;
        mode.id.id += "+vrr";
        main.modes.push(mode);
    }
    let gnome = Gnome::new(desktop(&[(main, 0, 0)]));
    let warnings = Arc::new(Mutex::new(Vec::new()));
    let record = warnings.clone();
    let backend = gnome
        .backend()
        .with_report(move |error| record.lock().unwrap().push(error.code().to_owned()));
    let mut game = game(MAIN, size(1920, 1440), None);
    game.display_settings.vrr = Some(true);
    let before = backend.snapshot(&game).await.unwrap();
    let before = serde_json::from_slice(&serde_json::to_vec(&before).unwrap()).unwrap();
    backend.apply(&game, &before).await.unwrap();
    assert_eq!(
        gnome.layout().areas[0].outputs[0].mode.id,
        "1920x1440@60000+vrr"
    );
    game.display_settings.refresh_rate_millihertz = Some(60_000);
    game.display_settings.vrr = Some(false);
    backend.apply(&game, &before).await.unwrap();
    assert_eq!(
        gnome.layout().areas[0].outputs[0].mode.id,
        "1920x1440@60000"
    );
    {
        let mut state = gnome.0.lock().unwrap();
        let modes = &mut state.desktop.monitors[0].modes;
        modes[0].id.id = "renamed".into();
        modes.reverse();
    }
    backend.restore(&before).await.unwrap();
    assert_eq!(gnome.layout().areas[0].outputs[0].mode.id, "renamed");
    backend.apply(&game, &before).await.unwrap();
    gnome.0.lock().unwrap().desktop.monitors[0].modes.pop();
    backend.restore(&before).await.unwrap();
    assert_eq!(
        gnome.layout().areas[0].outputs[0].mode.id,
        "2560x1440@239970+vrr"
    );
    assert_eq!(
        *warnings.lock().unwrap(),
        [stretchedx_lib::backend::vrr::NOT_PUT_BACK]
    );
    gnome.0.lock().unwrap().desktop.monitors[0]
        .modes
        .retain(|m| m.id.resolution != size(2560, 1440));
    assert!(does_not_fit(&backend.restore(&before).await.unwrap_err()));
}

#[tokio::test]
async fn a_refused_variable_mode_does_not_prevent_the_size_change() {
    let mut main = monitor("DP-1", "main");
    let mut variable = main.modes[2].clone();
    variable.id.variable = true;
    variable.id.id += "+vrr";
    main.modes.push(variable);
    let gnome = Gnome::new(desktop(&[(main, 0, 0)]));
    gnome.0.lock().unwrap().reject_variable = true;
    let mut game = four_to_three();
    game.display_settings.vrr = Some(true);
    let backend = gnome.backend();
    let display = backend.list_displays().await.unwrap().remove(0);
    let can = backend.capabilities().await.unwrap();
    let rows = |game: &GameProfile| stretchedx_lib::words::preview_rows(game, &display, &can);
    assert!(rows(&game).contains(&("Variable refresh rate", "Off".into(), "On".into())));
    switch(&gnome, &game).await.unwrap();
    assert_eq!(
        gnome.layout().areas[0].outputs[0].mode.id,
        "1920x1440@239970"
    );
    game.display_settings.refresh_rate_millihertz = Some(60_000);
    assert!(rows(&game).iter().any(|row| row.2 == "On (unavailable)"));
}

fn native_vrr() -> (Gnome, GameProfile) {
    let mut main = monitor("DP-1", "main");
    let mut variable = main.modes[0].clone();
    variable.id.variable = true;
    variable.id.id += "+vrr";
    main.modes.push(variable);
    let mut game = game(MAIN, size(2560, 1440), Some(239_970));
    game.display_settings.vrr = Some(true);
    (Gnome::new(desktop(&[(main, 0, 0)])), game)
}

fn advance_serial_on_next_change(gnome: &Gnome) {
    let mut state = gnome.0.lock().unwrap();
    let mut newer = state.desktop.clone();
    newer.serial += 1;
    state.meanwhile = Some(newer);
}

#[tokio::test]
async fn a_stale_serial_retries_a_variant_only_switch() {
    let (gnome, game) = native_vrr();
    let backend = gnome.backend().with_report(|error| panic!("{error}"));
    let before = backend.snapshot(&game).await.unwrap();
    advance_serial_on_next_change(&gnome);
    backend.apply(&game, &before).await.unwrap();
    assert!(gnome.layout().areas[0].outputs[0].mode.variable);
}

#[tokio::test]
async fn a_stale_serial_retries_a_variant_only_restore() {
    let (gnome, game) = native_vrr();
    let backend = gnome.backend().with_report(|error| panic!("{error}"));
    let before = backend.snapshot(&game).await.unwrap();
    backend.apply(&game, &before).await.unwrap();
    advance_serial_on_next_change(&gnome);
    backend.restore(&before).await.unwrap();
    assert!(!gnome.layout().areas[0].outputs[0].mode.variable);
}

#[tokio::test]
async fn a_fixed_only_size_can_honour_a_saved_off_request() {
    let (gnome, mut game) = native_vrr();
    let backend = gnome.backend();
    let display = backend.list_displays().await.unwrap().remove(0);
    let can = backend.capabilities().await.unwrap();
    game.display_settings.game_resolution = size(1920, 1440);
    game.display_settings.vrr = Some(false);
    let choices =
        stretchedx_lib::rules::choices::vrr_choices(Some(&display), &game.display_settings, &can);
    assert!(choices.off && !choices.on);
    assert!(stretchedx_lib::words::vrr_note(choices, Some(false)).is_none());
    assert!(
        stretchedx_lib::words::preview_rows(&game, &display, &can).contains(&(
            "Variable refresh rate",
            "Off".into(),
            "Off".into()
        ))
    );
}

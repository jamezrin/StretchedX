//! Turning what the user picked in "Add game" into a profile.

use uuid::Uuid;

use crate::{
    app::AppStatus,
    domain::{
        AutomationRules, Display, DisplaySettings, ExecutableMatcher, Game, GameProfile,
        Resolution, SCHEMA_VERSION, ScalingMode,
    },
    error::AppError,
    process::{ExecutableCaseSensitivity, executable_matches},
    rules::{
        choices::{default_display, target_display},
        shapes::{
            AspectShape, Screen, Shape, apply_shape, available_shapes, preferred_scaling,
            with_supported_refresh,
        },
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewGame {
    pub name: String,
    pub steam_app_id: Option<u32>,
    pub programs: Vec<String>,
    pub shape: Shape,
    pub switch_on_start: bool,
    pub restore_on_exit: bool,
}

/// Why no game can be added right now, or `None` when one can.
pub fn new_game_problem(status: &AppStatus, displays: &[Display]) -> Option<AppError> {
    if preferred_scaling(&status.capabilities).is_none() {
        return Some(AppError::unsupported(
            "unsupported_scaling_mode",
            "This computer cannot change how a game fills the screen.",
        ));
    }
    if status.capabilities.physical_switching && displays.is_empty() {
        return Some(AppError::validation(
            "display_required",
            "Connect a monitor before adding a game.",
        ));
    }
    None
}

/// The main monitor, or a common one when it could not be detected.
fn new_game_screen(status: &AppStatus, displays: &[Display]) -> Screen {
    let display = default_display(displays);
    Screen {
        native: display.map_or(
            Resolution {
                width: 1920,
                height: 1080,
            },
            |display| display.native_resolution,
        ),
        modes: display.map_or_else(Vec::new, |display| display.available_modes.clone()),
        any_game_size: status.launch_only(),
        // Only the game's page explains what an unlisted size means.
        unlisted_sizes: false,
        signal_follows_game: status.capabilities.signal_follows_game,
    }
}

pub fn new_game_shapes(status: &AppStatus, displays: &[Display]) -> Vec<AspectShape> {
    if status.capabilities.can_change_shape() {
        available_shapes(&new_game_screen(status, displays))
    } else {
        Vec::new()
    }
}

pub fn new_game_profile(
    game: &NewGame,
    status: &AppStatus,
    displays: &[Display],
) -> Result<GameProfile, AppError> {
    if let Some(problem) = new_game_problem(status, displays) {
        return Err(problem);
    }
    let display = default_display(displays);
    let screen = new_game_screen(status, displays);
    let at_native_size = with_supported_refresh(
        DisplaySettings {
            game_resolution: screen.native,
            output_resolution: screen.native,
            refresh_rate_millihertz: display
                .map(|display| display.current_mode.refresh_rate_millihertz),
            scaling_mode: preferred_scaling(&status.capabilities).unwrap_or(ScalingMode::Native),
            fullscreen: true,
            use_driver_scaling: false,
            color_vibrance: None,
            hdr: None,
            vrr: None,
            keep_desktop_scale: false,
            turn_off_other_monitors: false,
        },
        &screen,
    );
    Ok(GameProfile {
        preset_id: Some(Uuid::new_v4()),
        preset_name: "Default".into(),
        presets: Vec::new(),
        schema_version: SCHEMA_VERSION,
        id: Uuid::new_v4(),
        game: Game {
            id: Uuid::new_v4(),
            name: game.name.trim().to_owned(),
            steam_app_id: game.steam_app_id,
            executable_matchers: game
                .programs
                .iter()
                .map(|program| ExecutableMatcher {
                    executable_name: program.clone(),
                })
                .collect(),
            launcher: None,
            launch: None,
            artwork: None,
        },
        target_display_id: display.map_or_else(String::new, |display| display.id.clone()),
        display_settings: apply_shape(game.shape, &at_native_size, &screen, &status.capabilities),
        automation_rules: AutomationRules {
            apply_on_process_start: game.switch_on_start,
            restore_on_final_process_exit: game.restore_on_exit,
            only_in_front: false,
            wait_before_switching: false,
            switch_before_launching: false,
        },
        // Kept where only launch options are prepared too, for when someone changes to switching.
        enabled: !game.programs.is_empty(),
    })
}

/// Launch options can use a typed size even when no monitor was detected. A switch
/// needs both sizes and the refresh rate to still work on the chosen monitor.
pub fn can_copy_settings(source: &GameProfile, status: &AppStatus, displays: &[Display]) -> bool {
    let can = &status.capabilities;
    if source.validate(can).is_err() {
        return false;
    }
    if status.launch_only() {
        return true;
    }
    let Some(display) = target_display(source, displays, false) else {
        return false;
    };
    let settings = &source.display_settings;
    let (signal, other) = if can.signal_follows_game {
        (settings.game_resolution, settings.output_resolution)
    } else {
        (settings.output_resolution, settings.game_resolution)
    };
    let modes = &display.available_modes;
    // Someone already agreed to a game size that this monitor does not list.
    (can.takes_unlisted_game_sizes() || modes.iter().any(|mode| mode.resolution == other))
        && modes.iter().any(|mode| {
            mode.resolution == signal
                && settings
                    .refresh_rate_millihertz
                    .is_none_or(|rate| rate == mode.refresh_rate_millihertz)
        })
}

/// Driver and desktop changes need a separate choice for each game.
pub fn copy_settings(profile: &mut GameProfile, source: &GameProfile) {
    profile
        .target_display_id
        .clone_from(&source.target_display_id);
    let from = &source.display_settings;
    let to = &mut profile.display_settings;
    to.game_resolution = from.game_resolution;
    to.output_resolution = from.output_resolution;
    to.refresh_rate_millihertz = from.refresh_rate_millihertz;
    to.scaling_mode = from.scaling_mode;
    to.fullscreen = from.fullscreen;
    to.vrr = from.vrr;
}

fn matches_program(profile: &GameProfile, program: &str, case: ExecutableCaseSensitivity) -> bool {
    profile
        .game
        .executable_matchers
        .iter()
        .any(|matcher| executable_matches(program, &matcher.executable_name, case))
}

/// The other game whose settings would be applied for the same program.
pub fn program_conflict<'a>(
    profiles: &'a [GameProfile],
    except: Option<Uuid>,
    program: &str,
    case: ExecutableCaseSensitivity,
) -> Option<&'a GameProfile> {
    profiles
        .iter()
        .find(|profile| Some(profile.id) != except && matches_program(profile, program, case))
}

/// A shared launcher is not proof that two different Steam games are the same game.
pub fn added_profile_with_case(
    profiles: &[GameProfile],
    steam_app_id: Option<u32>,
    program: Option<&str>,
    case: ExecutableCaseSensitivity,
) -> Option<Uuid> {
    if let Some(app) = steam_app_id {
        return profiles
            .iter()
            .find(|profile| profile.game.steam_app_id == Some(app))
            .map(|game| game.id);
    }
    program_conflict(profiles, None, program?, case).map(|game| game.id)
}

/// The profile that already covers a Steam game or a program on Windows.
pub fn added_profile(
    profiles: &[GameProfile],
    steam_app_id: Option<u32>,
    program: Option<&str>,
) -> Option<Uuid> {
    added_profile_with_case(
        profiles,
        steam_app_id,
        program,
        ExecutableCaseSensitivity::Insensitive,
    )
}

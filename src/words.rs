//! Everything the window says about a state, a picture or a problem.

use std::collections::BTreeSet;

use uuid::Uuid;

use crate::{
    app::{AppStatus, BackendKind, RecoveryState},
    backend::{
        scaling::{NOT_PUT_BACK, NOT_TURNED_ON},
        sizes::NOT_REMOVED as SIZE_NOT_REMOVED,
        vibrance::{
            DISCOVERY_FAILED as VIBRANCE_DISCOVERY_FAILED, NOT_APPLIED as VIBRANCE_NOT_APPLIED,
            NOT_PUT_BACK as VIBRANCE_NOT_PUT_BACK,
        },
    },
    domain::{
        BackendCapabilities, Display, DisplaySettings, GameProfile, GpuVendor, Resolution,
        ScalingMode,
    },
    error::{AppError, ErrorCategory},
    process::system_name,
    rules::choices::{
        LARGEST_SIZE, SMALLEST_SIZE, SizeProblem, VibranceProblem, screen_for, target_display,
    },
    settings::{Pause, PauseChoice},
    storage::RecoveryJournal,
    switching::DESKTOP_NOT_BACK,
    update::{ChangeKind, Release, Update, running_version},
};

/// Real modes are rounded, so sizes within one percent of a shape count as that shape.
const SAME_SHAPE: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Quiet,
    Live,
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusLine {
    pub text: String,
    pub tone: Tone,
}

impl StatusLine {
    fn new(tone: Tone, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone,
        }
    }
}

/// How to get a changed or stuck desktop going again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreAction {
    Restore,
    /// The saved desktop is unreadable, so all that is left is to forget it.
    StartWatchingAgain,
}

pub fn restore_action(status: &AppStatus) -> Option<RestoreAction> {
    match &status.recovery {
        RecoveryState::Failed { error } if RecoveryJournal::is_unreadable(error) => {
            Some(RestoreAction::StartWatchingAgain)
        }
        RecoveryState::None if !status.automation_paused => None,
        _ => Some(RestoreAction::Restore),
    }
}

pub fn desktop_not_restored(status: &AppStatus) -> bool {
    status.restore_failed
        || matches!(
            status.recovery,
            RecoveryState::Pending { .. } | RecoveryState::Failed { .. }
        )
}

pub fn vrr_note(
    choices: crate::rules::choices::VrrChoices,
    requested: Option<bool>,
) -> Option<&'static str> {
    match requested {
        Some(on) if !choices.offers(on) => Some(if on {
            "Variable refresh rate is unavailable here. This preset still asks for On."
        } else {
            "Variable refresh rate is unavailable here. This preset still asks for Off."
        }),
        _ if choices.preference => Some(
            "Experimental FreeSync preference. Your game may still run at a fixed refresh rate.",
        ),
        _ => None,
    }
}

/// What is known now and what the preset asks for. A dash means there is no
/// desktop equivalent or the current value is not available from the display.
pub fn preview_rows(
    game: &GameProfile,
    display: &Display,
    can: &BackendCapabilities,
) -> Vec<(&'static str, String, String)> {
    let settings = &game.display_settings;
    let current = &display.current_mode;
    let on_off = |enabled| if enabled { "On" } else { "Off" };
    let rate = |value| format!("{} Hz", f64::from(value) / 1000.);
    let signal = if can.signal_follows_game {
        settings.game_resolution
    } else {
        settings.output_resolution
    };
    let mut rows = vec![("Screen size", size(current.resolution), size(signal))];
    if can.game_resolution && !can.signal_follows_game {
        rows.push(("Game size", "—".into(), size(settings.game_resolution)));
    }
    if can.refresh_rate {
        rows.push((
            "Refresh rate",
            rate(current.refresh_rate_millihertz),
            settings
                .refresh_rate_millihertz
                .map_or_else(|| "System default".into(), rate),
        ));
    }
    let scaling = match settings.scaling_mode {
        _ if settings.game_resolution == settings.output_resolution => "None",
        _ if can.signal_follows_game => "Monitor decides",
        ScalingMode::Stretch => "Stretch",
        ScalingMode::Fit => "Fit",
        ScalingMode::Fill => "Fill",
        ScalingMode::Integer => "Integer",
        ScalingMode::Native => "Native",
    };
    rows.push(("Scaling", "—".into(), scaling.into()));
    let vrr = crate::rules::choices::vrr_choices(Some(display), settings, can);
    if can.physical_switching && (vrr.current.is_some() || settings.vrr.is_some()) {
        let label = if vrr.preference {
            "VRR preference"
        } else {
            "Variable refresh rate"
        };
        let request = match settings.vrr {
            Some(on) if !vrr.offers(on) => format!("{} (unavailable)", on_off(on)),
            Some(on) => on_off(on).into(),
            None => "Keep current".into(),
        };
        rows.push((label, vrr.current.map_or("—", on_off).into(), request));
    }
    if let Some(enabled) = display.hdr {
        rows.push((
            "HDR",
            on_off(enabled).into(),
            settings.hdr.map_or("Unchanged", on_off).into(),
        ));
    }
    if settings.stretches() && display.scaling_driver.is_some() {
        let request = if settings.use_driver_scaling {
            "On"
        } else {
            "Unchanged"
        };
        rows.push((
            "Driver scaling",
            on_off(display.scaling_on).into(),
            request.into(),
        ));
    }
    if display.vibrance_driver.is_some()
        && let Some(level) = settings.color_vibrance
    {
        rows.push(("Vibrance", "—".into(), format!("{level}%")));
    }
    if can.desktop_scale {
        let request = if settings.keep_desktop_scale {
            "Keep current"
        } else {
            "100%"
        };
        rows.push(("Desktop scale", "—".into(), request.into()));
    }
    if can.other_monitors_off && settings.turn_off_other_monitors {
        rows.push(("Other monitors", "—".into(), "Off".into()));
    }
    rows
}

/// What a test says, or `None` when there is none.
pub fn test_question(status: &AppStatus) -> Option<String> {
    let seconds = status.test_seconds_remaining?;
    // The test is over, but its screen is still there.
    if status.restore_failed {
        return Some(
            "Stretched X couldn’t put your desktop back. Try again, or keep it as it is.".into(),
        );
    }
    let unit = if seconds == 1 { "second" } else { "seconds" };
    Some(format!("Your desktop comes back in {seconds} {unit}."))
}

/// The desktop is back, but watching for games could not start again.
fn stopped_watching(status: &AppStatus) -> bool {
    status.automation_paused && status.recovery == RecoveryState::None
}

/// Why no game can be set up on this computer, and what to do about it.
pub fn missing(status: &AppStatus) -> Option<(&'static str, &'static str)> {
    if status.capabilities.physical_switching || status.capabilities.launch_wrapping {
        return None;
    }
    if status.switching.is_some() {
        return Some((
            "Gamescope is missing or too old",
            "Install or update it with your package manager, then open Stretched X again. Or let Stretched X switch your monitor instead: turn that on in Settings.",
        ));
    }
    Some(if status.backend.kind == BackendKind::Gamescope {
        (
            "Gamescope is too old",
            "Yours can’t change a game’s shape. Update it with your package manager, then open Stretched X again.",
        )
    } else {
        (
            "Gamescope isn’t installed",
            "Stretched X uses it to change a game’s shape on Linux. Install it with your package manager, then open Stretched X again.",
        )
    })
}

/// The text in the title bar. `running` holds the profiles that automation switched for, as opposed
/// to one that is being tested. `None` where nothing is watched.
pub fn status_line(
    status: &AppStatus,
    profiles: &[GameProfile],
    running: &BTreeSet<Uuid>,
) -> Option<StatusLine> {
    // A desktop can still be changed from before someone went back to launch options.
    if !status.capabilities.physical_switching && !desktop_not_restored(status) {
        return None;
    }
    if desktop_not_restored(status) {
        return Some(StatusLine::new(Tone::Bad, "Desktop not restored"));
    }
    if stopped_watching(status) {
        return Some(StatusLine::new(Tone::Bad, "Not watching for games"));
    }
    if let Some(id) = status.pending_launch
        && let Some(game) = profiles.iter().find(|p| p.id == id)
    {
        return Some(StatusLine::new(
            Tone::Live,
            format!("Launching {}…", game.game.name),
        ));
    }
    if status.active_profile_ids.is_empty()
        && let Some(pause) = status.user_pause
    {
        let text = match pause {
            Pause::Indefinite => "All games paused".to_owned(),
            Pause::Until(end) => format!(
                "Paused until {}",
                end.with_timezone(&chrono::Local).format("%H:%M")
            ),
        };
        return Some(StatusLine::new(Tone::Quiet, text));
    }
    let active: Vec<&GameProfile> = profiles
        .iter()
        .filter(|profile| status.active_profile_ids.contains(&profile.id))
        .collect();
    Some(match active[..] {
        [] => StatusLine::new(
            Tone::Quiet,
            match profiles.iter().filter(|p| switches_on_start(p)).count() {
                0 => "No games to watch".into(),
                1 => "Watching for 1 game".into(),
                count => format!("Watching for {count} games"),
            },
        ),
        [profile] if running.contains(&profile.id) => {
            StatusLine::new(Tone::Live, format!("{} is running", profile.game.name))
        }
        [profile] => StatusLine::new(
            Tone::Live,
            format!("{}’s settings are on", profile.game.name),
        ),
        _ => StatusLine::new(Tone::Live, format!("{} games are running", active.len())),
    })
}

pub fn pause_label_for(choice: Option<PauseChoice>) -> &'static str {
    match choice {
        Some(PauseChoice::QuarterHour) => "Pause for 15 minutes",
        Some(PauseChoice::Hour) => "Pause for 1 hour",
        Some(PauseChoice::Indefinite) => "Pause until resumed",
        None => "Resume all games",
    }
}

fn switches_on_start(profile: &GameProfile) -> bool {
    profile.enabled && !profile.paused()
}

/// What pausing a game, or undoing that, is called.
pub fn pause_label(paused: bool) -> &'static str {
    if paused { "Resume game" } else { "Pause game" }
}

/// The second line of a game in the list.
pub fn game_detail(
    profile: &GameProfile,
    status: &AppStatus,
    running: &BTreeSet<Uuid>,
) -> StatusLine {
    if running.contains(&profile.id) {
        StatusLine::new(Tone::Live, "Running")
    } else if status.capabilities.physical_switching && profile.paused() {
        StatusLine::new(Tone::Quiet, "Paused")
    } else if status.capabilities.physical_switching && !profile.enabled {
        StatusLine::new(Tone::Quiet, "Off")
    } else {
        StatusLine::new(Tone::Quiet, size(profile.display_settings.game_resolution))
    }
}

/// Why a game's page is locked or needs attention.
pub fn page_notice(
    profile: &GameProfile,
    status: &AppStatus,
    displays: &[Display],
    running: &BTreeSet<Uuid>,
) -> Option<StatusLine> {
    if status.launch_only() && !desktop_not_restored(status) {
        return (!profile.target_display_id.is_empty()
            && target_display(profile, displays, true).is_none())
        .then(|| {
            StatusLine::new(
                Tone::Quiet,
                "The saved monitor wasn’t detected. Launch options still use the saved sizes.",
            )
        });
    }
    let bad = |text: String| Some(StatusLine::new(Tone::Bad, text));
    let live = |text: String| Some(StatusLine::new(Tone::Live, text));
    let name = &profile.game.name;

    if let Some(issue) = status.recovery_issue {
        return bad(recovery_help(issue).into());
    }
    if restore_action(status) == Some(RestoreAction::StartWatchingAgain) {
        return bad("Stretched X can’t read the desktop it saved, so it can’t put it back. Check your screen in your system’s display settings, then start watching again.".into());
    }
    if desktop_not_restored(status) {
        return bad("Stretched X couldn’t put your desktop back, so automatic switching has stopped. Restore your desktop to start it again.".into());
    }
    if stopped_watching(status) {
        return bad(
            "Automatic switching has stopped. Restore your desktop to start it again.".into(),
        );
    }
    if status.pending_launch == Some(profile.id) {
        return live(if profile.game.steam_app_id.is_some() {
            "Cancel switch puts your desktop back. Steam may still start the game.".into()
        } else {
            "Cancel switch puts your desktop back without closing the game.".into()
        });
    }
    if status.active_profile_ids.contains(&profile.id) {
        return live(if running.contains(&profile.id) {
            format!("Close {name} or restore your desktop to change these settings.")
        } else {
            "Restore your desktop to change these settings.".into()
        });
    }
    if profile.game.executable_matchers.is_empty() {
        return bad(format!(
            "Choose the program that starts when you play {name}."
        ));
    }
    let Some(display) = target_display(profile, displays, false) else {
        return bad(if displays.is_empty() {
            NOT_CONNECTED.into()
        } else {
            format!("{NOT_CONNECTED} Connect it, or choose another one below.")
        });
    };
    let screen = screen_for(profile, displays, &status.capabilities);
    let settings = &profile.display_settings;
    if !status.capabilities.supports_scaling(settings.scaling_mode) {
        return bad(NO_SUCH_SCALING.into());
    }
    let unlisted = |wanted| !screen.modes.is_empty() && !screen.has_size(wanted);
    [settings.game_resolution, settings.output_resolution]
        .into_iter()
        .filter(|wanted| {
            // The player knows that such a size may not work, and it was their choice.
            !(status.capabilities.takes_unlisted_game_sizes()
                && *wanted == settings.game_resolution)
        })
        .find(|wanted| unlisted(*wanted))
        .and_then(|wanted| {
            bad(format!(
                "{} can’t show {}. Choose another size.",
                monitor_label(display, displays),
                size(wanted)
            ))
        })
}

/// What to know before a game gets a size that its monitor does not list. `driver` is the one that
/// Stretched X can add it to.
pub fn unlisted_size(monitor: &str, driver: Option<GpuVendor>) -> Vec<String> {
    let mut about = vec![format!(
        "{monitor} doesn’t list this size, so it may not work properly or at all."
    )];
    about.push(match driver {
        Some(vendor) => format!(
            "Stretched X adds it to your {} driver when the game’s settings go on, and removes it afterwards. Your screen may go dark for a moment.",
            vendor_name(vendor)
        ),
        None => "Stretched X can’t add sizes to this graphics driver, so it can only ask Windows to try.".into(),
    });
    if driver == Some(GpuVendor::Amd) {
        about.push("This is experimental on AMD: we have no AMD card to try it on.".into());
    }
    about.push("A test puts your desktop back after 15 seconds.".into());
    about
}

const NOT_CONNECTED: &str = "This game’s monitor isn’t connected.";
const NO_SUCH_SCALING: &str = "This game’s scaling isn’t available here. Choose another one.";

/// How a game will look on its monitor.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub sentence: String,
    pub facts: Vec<String>,
    /// The picture's share of the monitor's width and height. Above 1.0 is cut off.
    pub frame: (f32, f32),
}

pub fn picture(settings: &DisplaySettings) -> Picture {
    let (game, output) = (settings.game_resolution, settings.output_resolution);
    if game == output {
        let mut facts = vec!["Nothing is scaled".into()];
        if let Some(level) = settings.color_vibrance {
            facts.push(format!("Color vibrance at {level}%"));
        }
        return Picture {
            sentence: format!("{}, the same as your monitor", size(game)),
            facts,
            frame: (1., 1.),
        };
    }
    let across = f64::from(output.width) / f64::from(game.width);
    let down = f64::from(output.height) / f64::from(game.height);
    let same_shape = (across / down - 1.).abs() <= SAME_SHAPE;
    let resized = if across < 1. { "shrunk" } else { "enlarged" };

    let mut facts = Vec::new();
    let mut undistorted = || facts.push("Nothing is distorted".to_owned());
    let whole = across.min(down).floor();
    let (how, scale) = match settings.scaling_mode {
        ScalingMode::Integer if whole >= 1. => {
            if whole > 1. {
                facts.push(format!("Each pixel is drawn {whole} × {whole}"));
            }
            if whole != across || whole != down {
                facts.push("Black borders around the picture".into());
            }
            ("shown pixel for pixel".into(), (whole, whole))
        }
        _ if same_shape => {
            undistorted();
            (format!("{resized} to {}", size(output)), (across, down))
        }
        ScalingMode::Stretch => {
            facts.push(if across > down {
                format!("Everything looks {:.2}× wider", across / down)
            } else {
                format!("Everything looks {:.2}× taller", down / across)
            });
            (
                format!("stretched to fill {}", size(output)),
                (across, down),
            )
        }
        ScalingMode::Fill => {
            facts.push(
                if across > down {
                    "The top and bottom are cut off"
                } else {
                    "The sides are cut off"
                }
                .into(),
            );
            let scale = across.max(down);
            ("zoomed in until it fills the screen".into(), (scale, scale))
        }
        ScalingMode::Fit | ScalingMode::Integer | ScalingMode::Native => {
            undistorted();
            let place = if across > down {
                "at the sides"
            } else {
                "above and below"
            };
            let scale = across.min(down);
            (format!("with black bars {place}"), (scale, scale))
        }
    };
    facts.extend(pixels_fact(game, output));
    if let Some(level) = settings.color_vibrance {
        facts.push(format!("Color vibrance at {level}%"));
    }

    Picture {
        sentence: format!("{}, {how}", size(game)),
        facts,
        frame: ((scale.0 / across) as f32, (scale.1 / down) as f32),
    }
}

fn pixels_fact(game: Resolution, output: Resolution) -> Option<String> {
    let pixels = |size: Resolution| f64::from(size.width) * f64::from(size.height);
    let more = ((pixels(game) / pixels(output) - 1.) * 100.).round();
    match more {
        0. => None,
        more if more > 0. => Some(format!("{more}% more pixels to draw")),
        fewer => Some(format!("{}% fewer pixels to draw", -fewer)),
    }
}

/// Keep familiar names short. Put the distinguishing part first so it survives truncation.
pub fn monitor_label(display: &Display, displays: &[Display]) -> String {
    let twins = || displays.iter().filter(|other| other.name == display.name);
    if twins().count() < 2 {
        return display.name.clone();
    }
    let main = displays.iter().find(|other| other.primary);
    let place = |screen: &Display| {
        if screen.primary {
            return "Main";
        }
        let (Some((x, y)), Some((left, top))) = (screen.position, main.and_then(|m| m.position))
        else {
            return "Monitor";
        };
        if x.abs_diff(left) > y.abs_diff(top) {
            if x < left { "Left" } else { "Right" }
        } else if y < top {
            "Above"
        } else if y > top {
            "Below"
        } else {
            "Monitor"
        }
    };
    let label = place(display);
    let mut same: Vec<_> = twins().filter(|other| place(other) == label).collect();
    if same.len() == 1 {
        return format!("{label} · {}", display.name);
    }
    // Enumeration order can change when a display sleeps. Never show the device path.
    same.sort_by_key(|other| (other.position, &other.id));
    let number = same
        .iter()
        .position(|other| other.id == display.id)
        .unwrap_or_default()
        + 1;
    format!("{label} {number} · {}", display.name)
}

/// Use only the file name, even for an older profile containing a full path.
pub fn program_conflict(program: &str, other: &str) -> String {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program).trim();
    format!(
        "“{other}” also uses {name}. Choose a different program or remove {name} from one game."
    )
}

pub fn copied_setup(profile: &GameProfile, displays: &[Display], launch_only: bool) -> String {
    let settings = &profile.display_settings;
    let mut detail = size(settings.game_resolution);
    if let Some(rate) = settings.refresh_rate_millihertz {
        detail.push_str(&format!(" · {} Hz", f64::from(rate) / 1000.));
    }
    if let Some(display) = target_display(profile, displays, launch_only) {
        detail.push_str(" · ");
        detail.push_str(&monitor_label(display, displays));
    }
    detail
}

/// `1920 × 1080`
pub fn size(size: Resolution) -> String {
    format!("{} × {}", size.width, size.height)
}

/// What to say about a typed size that is not used.
pub fn size_problem(problem: SizeProblem) -> String {
    match problem {
        SizeProblem::Unclear => "Type a width and a height, such as 1600 × 1080.".into(),
        SizeProblem::UnclearGame => {
            "Type a size such as 1600 × 1080, or a shape such as 1.45:1.".into()
        }
        SizeProblem::OutOfRange => format!(
            "Type a size from {} to {}.",
            size(SMALLEST_SIZE),
            size(LARGEST_SIZE)
        ),
    }
}

/// What to say about a typed color vibrance percentage that is not used.
pub fn vibrance_problem(problem: VibranceProblem) -> String {
    match problem {
        VibranceProblem::Unclear => "Type a percentage, such as 75%.".into(),
        VibranceProblem::OutOfRange => "Type a percentage from 0% to 100%.".into(),
    }
}

pub fn vendor_name(vendor: GpuVendor) -> &'static str {
    match vendor {
        GpuVendor::Nvidia => "NVIDIA",
        GpuVendor::Amd => "AMD",
    }
}

pub const SHORTCUT_UNAVAILABLE: &str =
    "This shortcut isn’t available. Choose another one or turn it off.";

/// What to tell someone about a problem. The full message stays in the log and the diagnostics.
pub fn explain(error: &AppError) -> String {
    known_problem(error).map_or_else(|| error.shown_message(), str::to_owned)
}

pub fn recovery_help(issue: crate::backend::choice::RecoveryIssue) -> &'static str {
    use crate::backend::choice::RecoveryIssue;
    match issue {
        RecoveryIssue::Repaired => MANUAL_REPAIR,
        RecoveryIssue::Unavailable => RETRY_PLASMA,
    }
}

pub const PERSISTENCE_WARNING: &str = "KDE saves display changes to disk. Your game’s resolution may stay after you sign out or the app crashes. Open Stretched X again in Plasma to try to restore your desktop.";
pub const RETRY_PLASMA: &str = "Reconnect your monitors in Plasma Wayland, check that KScreen is installed, then choose Restore desktop. You can still use Gamescope.";
pub const MANUAL_REPAIR: &str = "Your display settings have changed since the game started. Restoring will replace the modes the game changed with the saved ones.";

fn known_problem(error: &AppError) -> Option<&'static str> {
    Some(match error.code() {
        "monitor_overlap" => {
            "This size would overlap another monitor. Choose a smaller size or move the monitors apart in Display Settings."
        }
        "ambiguous_mode" => {
            "This monitor’s current mode can’t be restored exactly. Choose another mode in Display Settings."
        }
        "plasma_unavailable" => RETRY_PLASMA,
        "desktop_repaired" => MANUAL_REPAIR,
        "shortcut_unavailable" | "shortcut_failed" => SHORTCUT_UNAVAILABLE,
        "hdr_read_failed" => {
            "Couldn’t read this monitor’s HDR setting. Check the monitor or leave HDR unchanged."
        }
        "hdr_set_failed" | "hdr_not_changed" => {
            "Couldn’t change HDR on this monitor. Check its HDR settings in Windows."
        }
        "preset_name_empty" => "Enter a name for the preset.",
        "preset_name_too_long" => "Use a preset name of 40 characters or fewer.",
        "preset_name_taken" => {
            "This game already has a preset with that name. Choose another name."
        }
        "shortcut_missing" => {
            "Couldn’t find the saved game or preset. Create the shortcut again from Display presets."
        }
        "launch_changed" => "The game’s settings changed. Check them and launch the game again.",
        "launch_running" => {
            "This game is starting or already running. Close it before trying again."
        }
        "launch_ambiguous" => "More than one game matches. Remove the duplicate before launching.",
        "shortcut_expired" => "The shortcut took too long. Open it again.",
        "launch_program" => "Choose a program on the game’s page before creating a shortcut.",
        "preset_not_found" => "That preset is no longer available.",
        "last_preset" => "Keep at least one preset for this game.",
        "ambiguous_launcher_id" => {
            "A launcher lists the same game in different folders. Remove the old entry there or add the game manually."
        }
        "battle_not_ready" => "Wait for Battle.net to finish opening, sign in and try again.",
        "launcher_unavailable" => {
            "Open the launcher and check that this game is installed, or choose another program."
        }
        "launch_unwatched" => {
            "Stretched X can’t watch for this game. Check its programs or turn off Switch before launching."
        }
        "launch_failed" => {
            "The game couldn’t start. Choose its program again and check that it can run."
        }
        "profile_in_use" => "Close the game or restore your desktop to change these settings.",
        "display_change_active" => "Restore your desktop first, then try again.",
        "windows_refused_display_mode" | "unsupported_display_mode" => {
            "Your monitor doesn’t accept this size and refresh rate. Choose another one."
        }
        "unlisted_game_size" => {
            "Your graphics driver doesn’t accept this game size for your monitor. Choose another one."
        }
        "display_target_not_found" => NOT_CONNECTED,
        "unsafe_windows_restore_topology" | "unsafe_gnome_restore_layout" => {
            "The desktop that Stretched X saved doesn’t fit the monitors that are connected now."
        }
        "invalid_target_display" => "Choose the monitor this game is for.",
        "unsupported_scaling" => NO_SUCH_SCALING,
        "windows_display_config_failed" => "Windows couldn’t change the screen.",
        "gnome_display_config_failed"
        | "gnome_display_config_unclear"
        | "display_topology_verification_failed" => "The screen couldn’t be changed as asked.",
        DESKTOP_NOT_BACK => "Stretched X couldn’t put your desktop back.",
        NOT_TURNED_ON => {
            "Stretched X couldn’t turn on full-screen scaling in your graphics driver, so the picture may have black bars."
        }
        NOT_PUT_BACK => {
            "Your desktop is back, but Stretched X couldn’t put back your graphics driver’s scaling. Check it in NVIDIA Control Panel or AMD Software."
        }
        SIZE_NOT_REMOVED => {
            "Your desktop is back, but Stretched X couldn’t remove the size it added to your graphics driver. You can delete it in NVIDIA Control Panel or AMD Software."
        }
        crate::backend::vrr::NOT_APPLIED => {
            "Couldn’t apply or verify variable refresh rate. Check your display settings."
        }
        crate::backend::vrr::NOT_PUT_BACK => {
            "Couldn’t restore variable refresh rate. Check your display settings."
        }
        VIBRANCE_DISCOVERY_FAILED => {
            "Stretched X couldn’t read color vibrance support from your graphics driver right now."
        }
        VIBRANCE_NOT_APPLIED => {
            "Stretched X couldn’t apply or verify color vibrance in your graphics driver. Check it in NVIDIA Control Panel or AMD Software if colors look off."
        }
        VIBRANCE_NOT_PUT_BACK => {
            "Your desktop is back, but Stretched X couldn’t restore or verify your graphics driver’s color vibrance. Check it in NVIDIA Control Panel or AMD Software."
        }
        "process_list_failed" => "Stretched X can’t see which games are running. It keeps trying.",
        "invalid_profile_document" => {
            "Stretched X couldn’t read your saved games, so the list is empty. The old file was kept."
        }
        "read_profile_document_failed" | "invalid_profile_document_preservation_failed" => {
            "Stretched X couldn’t open your saved games. They’re still on your disk: quit, then open Stretched X again."
        }
        "read_settings_failed" | "invalid_settings_document_preservation_failed" => {
            "Stretched X couldn’t open its settings, so it uses the standard ones for now."
        }
        "invalid_settings_document" => {
            "Stretched X couldn’t read its settings, so it uses the standard ones. The old file was kept."
        }
        "invalid_steam_libraryfolders" | "invalid_steam_manifest" | "invalid_steam_vdf" => {
            "Stretched X couldn’t read Steam’s list of games."
        }
        "update_unreachable" | "update_refused" => {
            "Stretched X couldn’t reach GitHub. Check your connection and try again."
        }
        "update_not_published" => "There is no release on GitHub yet.",
        "update_unreadable" | "update_not_signed" | "update_damaged" => {
            "Something is wrong with this update, so Stretched X didn’t use it. Try again later."
        }
        "update_replaced" => {
            "This pre-release was replaced in the meantime. Check for updates again to get the newer one."
        }
        "update_folder_closed" => {
            "Stretched X can’t replace itself in the folder it is in. Download the new version from its page instead."
        }
        code if error.category == ErrorCategory::Storage && code.starts_with("write_") => {
            "Stretched X couldn’t save this change. Check that your disk isn’t full."
        }
        _ => return None,
    })
}

/// How far an update is, in a sentence. The version that runs is told elsewhere.
pub fn update_line(update: &Update, can_restart: bool) -> String {
    match update {
        Update::Unknown => String::new(),
        Update::Looking => "Looking for a new version…".into(),
        Update::None => "You have the newest version.".into(),
        Update::Available(release) => format!("{} is available.", release_name(release)),
        Update::Downloading(release) if release.prerelease => {
            format!("Downloading pre-release {}…", release.version)
        }
        Update::Downloading(release) => format!("Downloading version {}…", release.version),
        Update::Ready(release) if can_restart => {
            format!(
                "{} is ready. You get it when Stretched X starts again.",
                release_name(release)
            )
        }
        Update::Ready(release) => format!(
            "{} is ready. You can restart once your game is closed and your desktop is back.",
            release_name(release)
        ),
    }
}

/// How a sentence about a release starts.
fn release_name(release: &Release) -> String {
    let kind = if release.prerelease {
        "Pre-release"
    } else {
        "Version"
    };
    format!("{kind} {}", release.version)
}

pub fn change_heading(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::New => "New",
        ChangeKind::Improved => "Improved",
        ChangeKind::Fixed => "Fixed",
    }
}

/// A report to paste into an issue. Game names and device paths stay out of it.
pub fn diagnostics(status: &AppStatus, displays: &[Display], problems: &[AppError]) -> String {
    let mut lines = vec![
        format!("Stretched X {} on {}", running_version(), system_name()),
        format!(
            "Switching: {} ({:?})",
            status.backend.name, status.backend.kind
        ),
        format!("Can: {:?}", status.capabilities),
        format!(
            "State: {} active, recovery {}, restore failed {}, waiting {}",
            status.active_profile_ids.len(),
            match &status.recovery {
                RecoveryState::None => "none".into(),
                RecoveryState::Pending { .. } => "pending".into(),
                RecoveryState::Active { .. } => "active".into(),
                RecoveryState::Failed { error } => format!("failed ({})", error.code()),
            },
            status.restore_failed,
            status.automation_paused,
        ),
    ];
    lines.extend(displays.iter().map(|display| {
        let driver = display.scaling_driver.map_or_else(String::new, |vendor| {
            format!(", scaling by {}", vendor_name(vendor))
        });
        let vibrance = display.vibrance_driver.map_or_else(String::new, |vendor| {
            format!(", vibrance by {}", vendor_name(vendor))
        });
        format!(
            "{}: {} at {} Hz, native {}{driver}{vibrance}",
            display.name,
            size(display.current_mode.resolution),
            f64::from(display.current_mode.refresh_rate_millihertz) / 1000.,
            size(display.native_resolution),
        )
    }));
    lines.extend(problems.iter().map(|problem| {
        let platform = problem
            .platform_code
            .map_or_else(String::new, |code| format!(" · {code}"));
        // Raw messages can contain game names and monitor paths even outside the home folder.
        let mut detail = format!("{}{platform}", problem.code());
        if let Some(reason) = known_problem(problem) {
            detail.push_str(" · ");
            detail.push_str(reason);
        }
        detail
    }));
    lines.join("\n")
}

/// Only player-facing descriptions belong in history. Unknown errors may contain device paths.
pub fn activity(
    event: &crate::app::AppEvent,
    profiles: &[GameProfile],
    before: Option<&AppStatus>,
) -> Option<String> {
    use crate::{
        app::{Activity, AppEvent},
        automation::AutomationEvent,
        backend::DriverOutcome,
    };
    let game = |id: &Uuid| profiles.iter().find(|profile| profile.id == *id);
    let name = |id| game(id).map_or("the game", |profile| profile.game.name.as_str());
    let setup = |id| {
        game(id).map_or_else(
            || "the game".to_string(),
            |profile| {
                format!(
                    "{} · {}",
                    profile.game.name,
                    copied_setup(profile, &[], false)
                )
            },
        )
    };
    let reason =
        |error: &AppError| known_problem(error).unwrap_or("Open the logs in Settings for details.");
    Some(match event {
        AppEvent::Activity(Activity::Detected(id)) => {
            let why = match game(id) {
                Some(profile) if profile.paused() => " Switching is paused for this game.",
                Some(profile) if profile.automation_rules.only_in_front => {
                    " Settings apply when it’s in front."
                }
                _ => "",
            };
            format!("Detected {}.{why}", name(id))
        }
        AppEvent::Activity(Activity::Driver(outcome)) => match outcome {
            DriverOutcome::ScalingEnabled => "Turned on full-screen scaling.",
            DriverOutcome::ScalingRestored => "Restored the previous scaling setting.",
            DriverOutcome::VibranceChanged => "Applied the game’s color vibrance.",
            DriverOutcome::VibranceRestored => "Restored the previous color vibrance.",
        }
        .into(),
        AppEvent::Activity(Activity::TestStarted(id)) => format!("Testing {}", setup(id)),
        AppEvent::Activity(Activity::TestFailed(id, error)) => {
            format!("Couldn’t test {}. {}", name(id), reason(error))
        }
        AppEvent::Activity(Activity::DesktopRestored) => "Restored the desktop.".into(),
        AppEvent::DesktopRecovered => "Restored the desktop after an unexpected exit.".into(),
        AppEvent::Automation(AutomationEvent::Applied { profile_id, .. }) => {
            format!("Switched for {}", setup(profile_id))
        }
        AppEvent::Automation(AutomationEvent::Restored { profile_id }) => {
            format!("Restored the previous settings after {}.", name(profile_id))
        }
        AppEvent::Automation(AutomationEvent::ApplyFailed { profile_id, error }) => format!(
            "Couldn’t switch for {}. {}",
            name(profile_id),
            reason(error)
        ),
        AppEvent::DriverScaling(error)
        | AppEvent::DriverSize(error)
        | AppEvent::Vrr(error)
        | AppEvent::DriverVibrance(error) => known_problem(error)
            .unwrap_or("The graphics driver couldn’t change its settings.")
            .into(),
        AppEvent::Critical(error) => known_problem(error)
            .unwrap_or(
                "Automatic switching ran into a problem. Open the logs in Settings for details.",
            )
            .into(),
        AppEvent::Status(status) if before?.user_pause != status.user_pause => {
            match status.user_pause {
                Some(Pause::Until(end)) => format!(
                    "Paused automatic switching until {}.",
                    end.with_timezone(&chrono::Local).format("%H:%M")
                ),
                Some(Pause::Indefinite) => "Paused automatic switching.".into(),
                None => "The pause ended.".into(),
            }
        }
        // Critical events already arrive separately. Countdown ticks and refreshes add no information.
        AppEvent::Automation(AutomationEvent::Critical { .. })
        | AppEvent::Status(_)
        | AppEvent::TestCountdown { .. } => return None,
    })
}

/// What others see on Discord while a game's settings are on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presence {
    pub details: String,
    pub state: String,
    /// Whose picture goes with it. Other games have none that Discord could load.
    pub steam_app_id: Option<u32>,
}

pub fn presence(profile: &GameProfile) -> Presence {
    // Discord refuses more than 128 characters.
    const LONGEST_NAME: usize = 100;
    let name: String = profile
        .game
        .name
        .trim()
        .chars()
        .take(LONGEST_NAME)
        .collect();
    let settings = &profile.display_settings;
    let shown = size(settings.game_resolution);
    Presence {
        details: format!("{name} with Stretched X"),
        state: if settings.stretches() {
            format!("{shown}, stretched to {}", size(settings.output_resolution))
        } else {
            shown
        },
        steam_app_id: profile.game.steam_app_id,
    }
}

pub fn launcher_setup(provider: crate::integrations::launchers::Launcher) -> &'static str {
    use crate::integrations::launchers::Launcher::*;
    match provider {
        Lutris | LutrisFlatpak => {
            "Paste this into the game’s Command prefix under System options in Lutris after each change, or choose a native program or script."
        }
        _ => {
            "In Heroic’s game settings, add gamescope as a wrapper and enter the remaining arguments after each change, or choose a native program or script."
        }
    }
}

pub const DESKTOP_CREATED: &str = "Desktop shortcut created.";
pub const DESKTOP_FAILED: &str =
    "Couldn’t create the shortcut. Check that you can save files on your desktop.";
pub const OLD_LISTENER: &str =
    "The running version didn’t launch the game. Quit Stretched X and use the shortcut again.";
pub const LAUNCH_UNCONFIRMED: &str = "Stretched X couldn’t confirm delivery. An older version may be running. Check the game before trying again.";

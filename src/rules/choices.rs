//! What the lists on a game's page offer.

use std::collections::BTreeMap;

use crate::{
    domain::{BackendCapabilities, Display, DisplayMode, GameProfile, MAX_VIBRANCE, Resolution},
    rules::shapes::{Screen, available_shapes, largest_with, popular_sizes, shape_resolution},
};

/// Offered when the monitor could not be detected.
const COMMON_SIZES: [(u32, u32); 13] = [
    (1280, 720),
    (1280, 800),
    (1600, 900),
    (1680, 1050),
    (1920, 1080),
    (1920, 1200),
    (2560, 1080),
    (2560, 1440),
    (2560, 1600),
    (3440, 1440),
    (3840, 1600),
    (3840, 2160),
    (5120, 1440),
];
const COMMON_HERTZ: [u32; 8] = [60, 75, 120, 144, 165, 180, 240, 360];
/// Drivers report 239.97 Hz for what is sold as 240 Hz.
const WHOLE_RATE_TOLERANCE_MILLIHERTZ: u32 = 50;

pub fn default_display(displays: &[Display]) -> Option<&Display> {
    displays
        .iter()
        .find(|display| display.primary)
        .or_else(|| displays.first())
}

/// The monitor a profile is for, or `None` when it is not connected. A launch profile that names
/// none follows the main one.
pub fn target_display<'a>(
    profile: &GameProfile,
    displays: &'a [Display],
    launch_only: bool,
) -> Option<&'a Display> {
    if launch_only && profile.target_display_id.is_empty() {
        return default_display(displays);
    }
    displays
        .iter()
        .find(|display| display.id == profile.target_display_id)
}

/// What a connected monitor can show.
pub fn screen_of(display: &Display, can: &BackendCapabilities) -> Screen {
    Screen {
        native: display.native_resolution,
        modes: display.available_modes.clone(),
        any_game_size: can.launch_only(),
        unlisted_sizes: can.takes_unlisted_game_sizes() && !can.launch_only(),
        signal_follows_game: can.signal_follows_game,
    }
}

pub fn screen_for(
    profile: &GameProfile,
    displays: &[Display],
    can: &BackendCapabilities,
) -> Screen {
    let launch_only = can.launch_only();
    if let Some(display) = target_display(profile, displays, launch_only) {
        return screen_of(display, can);
    }
    let settings = &profile.display_settings;
    let sizes = [settings.game_resolution, settings.output_resolution];
    // Its monitor is gone, so what the game was set to is all there is to go by. Gamescope is not
    // bound to any list.
    let modes = sizes.map(|resolution| DisplayMode {
        resolution,
        refresh_rate_millihertz: settings.refresh_rate_millihertz.unwrap_or(60_000),
    });
    Screen {
        native: settings.output_resolution,
        modes: if launch_only {
            Vec::new()
        } else {
            modes.into()
        },
        any_game_size: launch_only,
        unlisted_sizes: false,
        signal_follows_game: can.signal_follows_game,
    }
}

/// Sizes to choose from for a game, smallest first, always with the current one.
pub fn game_size_choices(current: Resolution, screen: &Screen) -> Vec<Resolution> {
    let mut sizes = size_choices(current, screen);
    sizes.extend(shaped_sizes(screen));
    sizes.extend(popular_sizes(screen));
    in_order(sizes)
}

/// Sizes that a monitor lists, smallest first, always with the current one.
pub fn size_choices(current: Resolution, screen: &Screen) -> Vec<Resolution> {
    let mut sizes = vec![current];
    if screen.modes.is_empty() {
        sizes.extend(COMMON_SIZES.map(|(width, height)| Resolution { width, height }));
    } else {
        sizes.extend(screen.modes.iter().map(|mode| mode.resolution));
    }
    if screen.any_game_size {
        sizes.extend(shaped_sizes(screen));
    }
    in_order(sizes)
}

fn shaped_sizes(screen: &Screen) -> impl Iterator<Item = Resolution> {
    available_shapes(screen)
        .into_iter()
        .filter_map(|shape| shape_resolution(shape, screen))
}

fn in_order(mut sizes: Vec<Resolution>) -> Vec<Resolution> {
    sizes.sort_by_key(|size| (size.width, size.height));
    sizes.dedup();
    sizes
}

/// What can be typed as a size. Anything outside is a slip of the finger.
pub const SMALLEST_SIZE: Resolution = Resolution {
    width: 320,
    height: 200,
};
pub const LARGEST_SIZE: Resolution = Resolution {
    width: 15_360,
    height: 8_640,
};

/// Why something typed is not used as a size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeProblem {
    /// It is not a width and a height.
    Unclear,
    /// It is neither a size nor a shape, where both can be typed.
    UnclearGame,
    OutOfRange,
}

/// Reads the size of a game: a size as [`typed_size`] takes it, or a shape such as `1.45:1`, `16/10`
/// or `1.45`. A shape becomes the largest size that fits on the screen.
pub fn typed_game_size(text: &str, native: Resolution) -> Result<Resolution, SizeProblem> {
    let Some(ratio) = typed_ratio(text) else {
        return typed_size(text).map_err(|problem| match problem {
            SizeProblem::Unclear => SizeProblem::UnclearGame,
            problem => problem,
        });
    };
    largest_with(ratio, native)
        .filter(|size| in_range(*size))
        .ok_or(SizeProblem::OutOfRange)
}

/// A width divided by a height, or `None` when this is not written like a shape.
fn typed_ratio(text: &str) -> Option<f64> {
    let number = |part: &str| {
        let part = part.trim().replace(',', ".");
        let plain = part
            .bytes()
            .all(|letter| letter.is_ascii_digit() || letter == b'.');
        plain.then(|| part.parse::<f64>().ok()).flatten()
    };
    match text.split_once([':', '/']) {
        Some((width, height)) => Some(number(width)? / number(height)?),
        // A whole number alone is more likely half a size.
        None => number(text).filter(|_| text.contains(['.', ','])),
    }
}

fn in_range(size: Resolution) -> bool {
    (SMALLEST_SIZE.width..=LARGEST_SIZE.width).contains(&size.width)
        && (SMALLEST_SIZE.height..=LARGEST_SIZE.height).contains(&size.height)
}

/// Reads a size as people write it: `1600x1080`, `1600 × 1080`, `1600*1080` or `1600 1080`.
pub fn typed_size(text: &str) -> Result<Resolution, SizeProblem> {
    let mut parts = text
        .split(|letter: char| letter.is_whitespace() || "xX×*".contains(letter))
        .filter(|part| !part.is_empty());
    let (Some(width), Some(height), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(SizeProblem::Unclear);
    };
    let number = |part: &str| {
        if !part.bytes().all(|letter| letter.is_ascii_digit()) {
            return Err(SizeProblem::Unclear);
        }
        // Only too many digits are left to go wrong.
        part.parse::<u32>().map_err(|_| SizeProblem::OutOfRange)
    };
    let (width, height) = (number(width)?, number(height)?);
    let size = Resolution { width, height };
    if in_range(size) {
        Ok(size)
    } else {
        Err(SizeProblem::OutOfRange)
    }
}

/// What a monitor may be when it could not be detected, always with the current choice.
pub fn monitor_sizes(current: Resolution) -> Vec<Resolution> {
    let common = COMMON_SIZES.map(|(width, height)| Resolution { width, height });
    in_order(common.into_iter().chain([current]).collect())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RateChoice {
    pub label: String,
    /// `None` leaves the rate to the system.
    pub value: Option<u32>,
}

/// Refresh rates to choose from at the size of one signal, always with the current one.
///
/// Monitors list both 59.94 and 60, or 143.981 and 144. Only the rounder of such a pair is offered.
pub fn rate_choices(
    modes: &[DisplayMode],
    signal: Resolution,
    current: Option<u32>,
) -> Vec<RateChoice> {
    let offered: Vec<u32> = if modes.is_empty() {
        COMMON_HERTZ.map(|hertz| hertz * 1000).to_vec()
    } else {
        modes
            .iter()
            .filter(|mode| mode.resolution == signal)
            .map(|mode| mode.refresh_rate_millihertz)
            .collect()
    };
    let mut roundest = BTreeMap::<u32, u32>::new();
    for rate in offered {
        let kept = roundest.entry(whole_hertz(rate)).or_insert(rate);
        if off_by(rate) < off_by(*kept) {
            *kept = rate;
        }
    }
    let mut rates: Vec<u32> = roundest.into_values().chain(current).collect();
    rates.sort_unstable();
    rates.dedup();

    let label = |rate: u32| {
        let has_rounder_twin = rates
            .iter()
            .any(|other| whole_hertz(*other) == whole_hertz(rate) && off_by(*other) < off_by(rate));
        if off_by(rate) <= WHOLE_RATE_TOLERANCE_MILLIHERTZ && !has_rounder_twin {
            format!("{} Hz", whole_hertz(rate))
        } else {
            format!("{:.2} Hz", f64::from(rate) / 1000.)
        }
    };
    rates
        .iter()
        .map(|rate| RateChoice {
            label: label(*rate),
            value: Some(*rate),
        })
        .chain([RateChoice {
            label: "System default".into(),
            value: None,
        }])
        .collect()
}

fn whole_hertz(millihertz: u32) -> u32 {
    millihertz.saturating_add(500) / 1000
}

fn off_by(millihertz: u32) -> u32 {
    millihertz.abs_diff(whole_hertz(millihertz).saturating_mul(1000))
}

/// Offered as one-click color vibrance choices (`50` is neutral, `100` is maximum boost).
pub const VIBRANCE_PRESETS: [u8; 4] = [50, 75, 90, 100];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VibranceChoice {
    Unchanged,
    Preset(u8),
    Custom,
}

impl VibranceChoice {
    pub const ALL: [Self; 6] = [
        Self::Unchanged,
        Self::Preset(50),
        Self::Preset(75),
        Self::Preset(90),
        Self::Preset(100),
        Self::Custom,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Unchanged => "Unchanged",
            Self::Preset(50) => "50%",
            Self::Preset(75) => "75%",
            Self::Preset(90) => "90%",
            Self::Preset(100) => "100%",
            Self::Preset(_) | Self::Custom => "Custom",
        }
    }
}

pub fn derive_vibrance_choice(vibrance: Option<u8>) -> VibranceChoice {
    match vibrance {
        None => VibranceChoice::Unchanged,
        Some(level) if VIBRANCE_PRESETS.contains(&level) => VibranceChoice::Preset(level),
        Some(_) => VibranceChoice::Custom,
    }
}

/// Why something typed is not used as a color vibrance percentage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VibranceProblem {
    Unclear,
    OutOfRange,
}

/// Reads a vibrance percentage as people write it: `75` or `75%`, from 0 to 100.
pub fn typed_vibrance(text: &str) -> Result<u8, VibranceProblem> {
    let trimmed = text.trim();
    let digits = trimmed.strip_suffix('%').unwrap_or(trimmed).trim();
    if digits.is_empty() || !digits.bytes().all(|letter| letter.is_ascii_digit()) {
        return Err(VibranceProblem::Unclear);
    }
    let level = digits
        .parse::<u16>()
        .map_err(|_| VibranceProblem::OutOfRange)?;
    u8::try_from(level)
        .ok()
        .filter(|level| *level <= MAX_VIBRANCE)
        .ok_or(VibranceProblem::OutOfRange)
}

#[derive(Default, Clone, Copy)]
pub struct VrrChoices {
    pub current: Option<bool>,
    pub on: bool,
    pub off: bool,
    pub preference: bool,
}

impl VrrChoices {
    pub fn offers(self, enabled: bool) -> bool {
        if enabled { self.on } else { self.off }
    }
}

/// Check the signal size, which can differ from the game's drawing size.
pub fn vrr_choices(
    display: Option<&Display>,
    settings: &crate::domain::DisplaySettings,
    can: &BackendCapabilities,
) -> VrrChoices {
    use crate::domain::Vrr;
    let Some(display) = display.filter(|_| can.physical_switching) else {
        return VrrChoices::default();
    };
    let size = if can.signal_follows_game {
        settings.game_resolution
    } else {
        settings.output_resolution
    };
    let supports = |modes: &[DisplayMode]| {
        modes.iter().any(|mode| {
            mode.resolution == size
                && settings
                    .refresh_rate_millihertz
                    .is_none_or(|rate| rate == mode.refresh_rate_millihertz)
        })
    };
    match &display.vrr {
        Some(Vrr::DriverPreference(enabled)) if supports(&display.available_modes) => VrrChoices {
            current: Some(*enabled),
            on: true,
            off: true,
            preference: true,
        },
        Some(Vrr::Modes {
            enabled,
            fixed,
            variable,
        }) if supports(variable) || supports(fixed) => VrrChoices {
            current: Some(*enabled),
            on: supports(variable),
            off: supports(fixed),
            preference: false,
        },
        _ => VrrChoices::default(),
    }
}

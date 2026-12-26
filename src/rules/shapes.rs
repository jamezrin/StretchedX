//! Picture shapes, such as 4:3, calculated from what a monitor can really show.

use crate::domain::{BackendCapabilities, DisplayMode, DisplaySettings, Resolution, ScalingMode};

const SCALING_PREFERENCE: [ScalingMode; 5] = [
    ScalingMode::Native,
    ScalingMode::Stretch,
    ScalingMode::Fit,
    ScalingMode::Fill,
    ScalingMode::Integer,
];

/// Real modes are rounded, such as 1366×768 for 16:9, so shapes match within one percent.
const ASPECT_TOLERANCE: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AspectShape {
    R16x9,
    R16x10,
    R4x3,
    R5x4,
}

impl AspectShape {
    pub const ALL: [Self; 4] = [Self::R16x9, Self::R16x10, Self::R4x3, Self::R5x4];

    pub const fn label(self) -> &'static str {
        match self {
            Self::R16x9 => "16:9",
            Self::R16x10 => "16:10",
            Self::R4x3 => "4:3",
            Self::R5x4 => "5:4",
        }
    }

    fn ratio(self) -> f64 {
        match self {
            Self::R16x9 => 16. / 9.,
            Self::R16x10 => 16. / 10.,
            Self::R4x3 => 4. / 3.,
            Self::R5x4 => 5. / 4.,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Native,
    Aspect(AspectShape),
    Custom,
}

impl Shape {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Native => "Native",
            Self::Aspect(shape) => shape.label(),
            Self::Custom => "Custom",
        }
    }
}

/// What a profile's monitor can show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub native: Resolution,
    /// Empty when the monitor could not be detected.
    pub modes: Vec<DisplayMode>,
    /// Gamescope draws a game at any size. Windows can only use the monitor's own modes.
    pub any_game_size: bool,
    /// The monitor runs at the game's size, so the refresh rates are those at that size.
    pub signal_follows_game: bool,
}

impl Screen {
    /// The size that the monitor gets its picture in, which decides its refresh rates.
    pub fn signal(&self, settings: &DisplaySettings) -> Resolution {
        if self.signal_follows_game {
            settings.game_resolution
        } else {
            settings.output_resolution
        }
    }

    pub fn has_size(&self, size: Resolution) -> bool {
        self.modes.iter().any(|mode| mode.resolution == size)
    }
}

fn aspect(size: Resolution) -> f64 {
    f64::from(size.width) / f64::from(size.height)
}

/// The best game size for a shape, or `None` when this monitor cannot show it.
pub fn shape_resolution(shape: AspectShape, screen: &Screen) -> Option<Resolution> {
    let native = screen.native;
    let wanted = shape.ratio();
    if !native.is_valid() || wanted >= aspect(native) * (1. - ASPECT_TOLERANCE) {
        return None;
    }
    if screen.any_game_size {
        // Even sizes only: some games and encoders refuse an odd width.
        let width = (f64::from(native.height) * wanted / 2.).round() as u32 * 2;
        return Resolution::new(width, native.height).ok();
    }
    screen
        .modes
        .iter()
        .map(|mode| mode.resolution)
        .filter(|size| size.is_valid())
        .filter(|size| size.width <= native.width && size.height <= native.height)
        .filter(|size| (aspect(*size) / wanted - 1.).abs() <= ASPECT_TOLERANCE)
        .max_by_key(|size| u64::from(size.width) * u64::from(size.height))
}

pub fn available_shapes(screen: &Screen) -> Vec<AspectShape> {
    AspectShape::ALL
        .into_iter()
        .filter(|shape| shape_resolution(*shape, screen).is_some())
        .collect()
}

pub fn derive_shape(settings: &DisplaySettings, screen: &Screen) -> Shape {
    if settings.output_resolution != screen.native {
        return Shape::Custom;
    }
    if settings.game_resolution == screen.native {
        return Shape::Native;
    }
    available_shapes(screen)
        .into_iter()
        .find(|shape| shape_resolution(*shape, screen) == Some(settings.game_resolution))
        .map_or(Shape::Custom, Shape::Aspect)
}

/// The first choice for a game that has none, or `None` where nothing can be scaled.
pub fn preferred_scaling(can: &BackendCapabilities) -> Option<ScalingMode> {
    SCALING_PREFERENCE
        .into_iter()
        .find(|mode| can.supports_scaling(*mode))
}

/// Gamescope has scalings that no monitor has, so a game that was prepared for it may need another.
fn supported_scaling(current: ScalingMode, can: &BackendCapabilities) -> ScalingMode {
    if can.supports_scaling(current) {
        return current;
    }
    preferred_scaling(can).unwrap_or(current)
}

/// Native scaling cannot change a picture's shape, so another mode has to take over from it.
pub fn shaped_scaling(current: ScalingMode, can: &BackendCapabilities) -> ScalingMode {
    match supported_scaling(current, can) {
        ScalingMode::Native if can.scaling_stretch => ScalingMode::Stretch,
        ScalingMode::Native if can.scaling_fit => ScalingMode::Fit,
        supported => supported,
    }
}

pub fn apply_shape(
    shape: Shape,
    settings: &DisplaySettings,
    screen: &Screen,
    can: &BackendCapabilities,
) -> DisplaySettings {
    let game_resolution = match shape {
        Shape::Native => Some(screen.native),
        Shape::Aspect(shape) => shape_resolution(shape, screen),
        Shape::Custom => None,
    };
    let Some(game_resolution) = game_resolution else {
        return settings.clone();
    };
    let scaling_mode = match shape {
        Shape::Native if can.scaling_native => ScalingMode::Native,
        Shape::Native => supported_scaling(settings.scaling_mode, can),
        _ => shaped_scaling(settings.scaling_mode, can),
    };
    let settings = DisplaySettings {
        game_resolution,
        output_resolution: screen.native,
        scaling_mode,
        ..settings.clone()
    };
    with_supported_refresh(settings, screen)
}

/// Uses two sizes that were chosen one by one.
pub fn with_sizes(
    settings: &DisplaySettings,
    game: Resolution,
    output: Resolution,
    screen: &Screen,
    can: &BackendCapabilities,
) -> DisplaySettings {
    let scaling_mode = if game == output {
        supported_scaling(settings.scaling_mode, can)
    } else {
        shaped_scaling(settings.scaling_mode, can)
    };
    let settings = DisplaySettings {
        game_resolution: game,
        output_resolution: output,
        scaling_mode,
        ..settings.clone()
    };
    with_supported_refresh(settings, screen)
}

/// Falls back to the system's rate when the monitor cannot use the chosen one at this size.
pub fn with_supported_refresh(settings: DisplaySettings, screen: &Screen) -> DisplaySettings {
    let signal = screen.signal(&settings);
    let supported = screen.modes.is_empty()
        || settings.refresh_rate_millihertz.is_none_or(|rate| {
            screen
                .modes
                .iter()
                .any(|mode| mode.resolution == signal && mode.refresh_rate_millihertz == rate)
        });
    if supported {
        settings
    } else {
        DisplaySettings {
            refresh_rate_millihertz: None,
            ..settings
        }
    }
}

/// Keeps the chosen shape on another monitor, or uses that monitor's native size.
pub fn move_to_screen(
    shape: Shape,
    settings: &DisplaySettings,
    screen: &Screen,
    can: &BackendCapabilities,
) -> DisplaySettings {
    let kept = match shape {
        Shape::Aspect(aspect) if shape_resolution(aspect, screen).is_none() => Shape::Native,
        _ => shape,
    };
    if kept != Shape::Custom {
        return apply_shape(kept, settings, screen, can);
    }
    let supported = |size| {
        if screen.has_size(size) {
            size
        } else {
            screen.native
        }
    };
    let game = if screen.any_game_size {
        settings.game_resolution
    } else {
        supported(settings.game_resolution)
    };
    let output = supported(settings.output_resolution);
    with_sizes(settings, game, output, screen, can)
}

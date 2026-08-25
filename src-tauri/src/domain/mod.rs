pub mod display;
pub mod profile;

pub use display::{
    BackendCapabilities, Display, DisplayMode, DisplaySnapshot, Resolution, ScalingMode,
};
pub use profile::{
    ActiveProfileLayer, ActiveProfileStatus, AutomationRules, DisplaySettings, ExecutableMatcher,
    Game, GameProfile,
};

use crate::error::AppError;

pub mod display;
pub mod profile;

/// The only persisted document schema supported by v0.1.
pub const SCHEMA_VERSION: u32 = 1;

pub(crate) fn validate_schema_version(schema_version: u32) -> Result<(), AppError> {
    if schema_version != SCHEMA_VERSION {
        return Err(AppError::validation(
            "unsupported_schema_version",
            format!(
                "Schema version {schema_version} is unsupported; expected version {SCHEMA_VERSION}."
            ),
        ));
    }

    Ok(())
}

pub use display::{
    AddedSize, BackendCapabilities, Display, DisplayMode, DisplaySnapshot, DriverScaling,
    DriverVibrance, GpuVendor, HdrState, Resolution, ScalingMode, Vrr, VrrState,
};
pub use profile::{
    ActiveProfileLayer, ActiveProfileStatus, AutomationRules, DisplayPreset, DisplaySettings,
    ExecutableMatcher, Game, GameProfile, MAX_VIBRANCE, MIN_VIBRANCE, NEUTRAL_VIBRANCE,
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    domain::{SCHEMA_VERSION, validate_schema_version},
    error::AppError,
};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}

impl Resolution {
    pub fn new(width: u32, height: u32) -> Result<Self, AppError> {
        if width == 0 || height == 0 {
            return Err(AppError::validation(
                "invalid_resolution",
                "Resolution width and height must both be greater than zero.",
            ));
        }

        Ok(Self { width, height })
    }

    pub fn is_valid(self) -> bool {
        self.width > 0 && self.height > 0
    }

    /// The panel's resolution, given what the monitor prefers and what it shows now. The desktop
    /// can be set below native, and some televisions prefer a mode below their native one.
    pub fn native_from(preferred: Option<Self>, current: Self) -> Self {
        let pixels = |size: Self| u64::from(size.width) * u64::from(size.height);
        preferred
            .filter(|preferred| pixels(*preferred) > pixels(current))
            .unwrap_or(current)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayMode {
    pub resolution: Resolution,
    pub refresh_rate_millihertz: u32,
}

impl DisplayMode {
    pub fn new(resolution: Resolution, refresh_rate_millihertz: u32) -> Result<Self, AppError> {
        if refresh_rate_millihertz == 0 {
            return Err(AppError::validation(
                "invalid_refresh_rate",
                "Refresh rate must be greater than zero millihertz.",
            ));
        }

        Ok(Self {
            resolution,
            refresh_rate_millihertz,
        })
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    pub id: String,
    pub name: String,
    /// The panel's own resolution, whatever the desktop is set to right now.
    pub native_resolution: Resolution,
    pub current_mode: DisplayMode,
    pub available_modes: Vec<DisplayMode>,
    pub primary: bool,
    /// Top left of this monitor in the desktop layout, when the backend knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<(i32, i32)>,
    /// Whose graphics driver Stretched X can turn full-screen scaling on in for this monitor.
    #[serde(default)]
    pub scaling_driver: Option<GpuVendor>,
    /// Whether that driver stretches over the whole monitor right now, whoever set it.
    #[serde(default)]
    pub scaling_on: bool,
    /// Whose graphics driver Stretched X can change color vibrance in for this monitor.
    #[serde(default)]
    pub vibrance_driver: Option<GpuVendor>,
    /// Whose graphics driver Stretched X can add a size to that this monitor does not list.
    #[serde(default)]
    pub size_driver: Option<GpuVendor>,
    /// Current HDR setting, when the backend can read and restore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hdr: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vrr: Option<Vrr>,
}

/// Some systems expose distinct modes, others only a driver preference.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub enum Vrr {
    Modes {
        enabled: bool,
        fixed: Vec<DisplayMode>,
        variable: Vec<DisplayMode>,
    },
    DriverPreference(bool),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VrrState {
    pub display_id: String,
    pub enabled: bool,
}

impl Display {
    pub fn lists(&self, size: Resolution) -> bool {
        self.available_modes
            .iter()
            .any(|mode| mode.resolution == size)
    }
}

/// Who made the graphics card that a monitor is connected to.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GpuVendor {
    Nvidia,
    Amd,
}

/// How a graphics driver scaled one monitor before Stretched X changed it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverScaling {
    pub vendor: GpuVendor,
    pub display_id: String,
    /// In the words of that driver. Only its own adapter reads it.
    pub setting: Value,
}

/// How a graphics driver set one monitor's color vibrance before Stretched X changed it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverVibrance {
    pub vendor: GpuVendor,
    pub display_id: String,
    /// In the words of that driver. Only its own adapter reads it.
    pub setting: Value,
}

/// A size that Stretched X adds to a graphics driver for one monitor, and takes away afterwards.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddedSize {
    pub vendor: GpuVendor,
    pub display_id: String,
    pub size: Resolution,
    /// What the monitor itself gets while a game has this size.
    pub signal: DisplayMode,
}

/// How HDR was set on a monitor before the game started.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HdrState {
    pub display_id: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplaySnapshot {
    pub schema_version: u32,
    pub backend_id: String,
    pub captured_at: DateTime<Utc>,
    pub payload: Value,
    pub summary: String,
    /// What the graphics driver has to be set back to. Empty unless a profile changes it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub driver_scaling: Vec<DriverScaling>,
    /// What the graphics driver's color vibrance has to be set back to. Empty unless a profile
    /// changes it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub driver_vibrance: Vec<DriverVibrance>,
    /// Several games can change HDR on different monitors before the desktop comes back.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hdr: Vec<HdrState>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub vrr: Vec<VrrState>,
    /// Sizes to take out of the graphics driver again. Empty unless a game needs one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub added_sizes: Vec<AddedSize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DisplaySnapshotData {
    schema_version: u32,
    backend_id: String,
    captured_at: DateTime<Utc>,
    payload: Value,
    summary: String,
    #[serde(default)]
    driver_scaling: Vec<DriverScaling>,
    #[serde(default)]
    driver_vibrance: Vec<DriverVibrance>,
    #[serde(default)]
    hdr: Vec<HdrState>,
    #[serde(default)]
    vrr: Vec<VrrState>,
    #[serde(default)]
    added_sizes: Vec<AddedSize>,
}

impl<'de> Deserialize<'de> for DisplaySnapshot {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let data = DisplaySnapshotData::deserialize(deserializer)?;
        validate_schema_version(data.schema_version).map_err(serde::de::Error::custom)?;

        Ok(Self {
            schema_version: SCHEMA_VERSION,
            backend_id: data.backend_id,
            captured_at: data.captured_at,
            payload: data.payload,
            summary: data.summary,
            driver_scaling: data.driver_scaling,
            driver_vibrance: data.driver_vibrance,
            hdr: data.hdr,
            vrr: data.vrr,
            added_sizes: data.added_sizes,
        })
    }
}

impl DisplaySnapshot {
    pub fn validate(&self) -> Result<(), AppError> {
        validate_schema_version(self.schema_version)
    }

    /// Remember the first HDR setting seen for each monitor across overlapping games.
    pub fn also_undo_hdr_of(&mut self, later: &Self) {
        for state in &later.hdr {
            if !self
                .hdr
                .iter()
                .any(|own| own.display_id == state.display_id)
            {
                self.hdr.push(state.clone());
            }
        }
    }

    pub fn also_undo_vrr_of(&mut self, later: &Self) {
        for state in &later.vrr {
            if !self
                .vrr
                .iter()
                .any(|own| own.display_id.eq_ignore_ascii_case(&state.display_id))
            {
                self.vrr.push(state.clone());
            }
        }
    }

    /// Takes over the sizes that `later` added.
    pub fn also_undo_sizes_of(&mut self, later: &Self) {
        for added in &later.added_sizes {
            if !self.added_sizes.contains(added) {
                self.added_sizes.push(added.clone());
            }
        }
    }

    /// Takes over what `later` remembers of drivers. What was there first counts.
    pub fn also_undo_driver_scaling_of(&mut self, later: &Self) {
        for scaling in &later.driver_scaling {
            let known = |own: &DriverScaling| {
                own.vendor == scaling.vendor && own.display_id == scaling.display_id
            };
            if !self.driver_scaling.iter().any(known) {
                self.driver_scaling.push(scaling.clone());
            }
        }
    }

    /// Takes over what `later` remembers of driver color vibrance. What was there first counts.
    pub fn also_undo_driver_vibrance_of(&mut self, later: &Self) {
        for vibrance in &later.driver_vibrance {
            let known = |own: &DriverVibrance| {
                own.vendor == vibrance.vendor && own.display_id == vibrance.display_id
            };
            if !self.driver_vibrance.iter().any(known) {
                self.driver_vibrance.push(vibrance.clone());
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ScalingMode {
    Stretch,
    Fit,
    Fill,
    Integer,
    Native,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendCapabilities {
    pub game_resolution: bool,
    pub output_resolution: bool,
    pub refresh_rate: bool,
    pub scaling_stretch: bool,
    pub scaling_fit: bool,
    pub scaling_fill: bool,
    pub scaling_integer: bool,
    pub scaling_native: bool,
    pub physical_switching: bool,
    pub snapshot_restoration: bool,
    pub launch_wrapping: bool,
    /// The monitor itself changes to the game's size. So its refresh rates are those it has at that
    /// size, and the driver or the monitor decides how the picture fills it.
    pub signal_follows_game: bool,
    /// A scaled desktop goes to 100 % for a game, unless the game's settings say to keep its scale.
    pub desktop_scale: bool,
    /// The other monitors can be off during a game.
    pub other_monitors_off: bool,
    /// The desktop tells which program is in front, so a game's settings can follow that.
    pub follows_front: bool,
}

impl BackendCapabilities {
    pub const fn none() -> Self {
        Self {
            game_resolution: false,
            output_resolution: false,
            refresh_rate: false,
            scaling_stretch: false,
            scaling_fit: false,
            scaling_fill: false,
            scaling_integer: false,
            scaling_native: false,
            physical_switching: false,
            snapshot_restoration: false,
            launch_wrapping: false,
            signal_follows_game: false,
            desktop_scale: false,
            other_monitors_off: false,
            follows_front: false,
        }
    }

    /// Everything that can be done on more than one kind of desktop. [`Self::signal_follows_game`]
    /// is a limit, and what stands below it comes with that.
    pub const fn all() -> Self {
        Self {
            game_resolution: true,
            output_resolution: true,
            refresh_rate: true,
            scaling_stretch: true,
            scaling_fit: true,
            scaling_fill: true,
            scaling_integer: true,
            scaling_native: true,
            physical_switching: true,
            snapshot_restoration: true,
            launch_wrapping: true,
            signal_follows_game: false,
            desktop_scale: false,
            other_monitors_off: false,
            follows_front: true,
        }
    }

    pub const fn supports_scaling(&self, scaling_mode: ScalingMode) -> bool {
        match scaling_mode {
            ScalingMode::Stretch => self.scaling_stretch,
            ScalingMode::Fit => self.scaling_fit,
            ScalingMode::Fill => self.scaling_fill,
            ScalingMode::Integer => self.scaling_integer,
            ScalingMode::Native => self.scaling_native,
        }
    }

    /// Whether games only get launch options, because the screen itself is never switched.
    pub const fn launch_only(&self) -> bool {
        self.launch_wrapping && !self.physical_switching
    }

    /// Whether a game's size can be one that its monitor does not list. A monitor that changes to
    /// the game's size can only use its own.
    pub const fn takes_unlisted_game_sizes(&self) -> bool {
        self.game_resolution && !self.signal_follows_game
    }

    /// Whether a game can get another shape than the monitor's.
    pub const fn can_change_shape(&self) -> bool {
        self.game_resolution && self.output_resolution && (self.scaling_stretch || self.scaling_fit)
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use serde_json::json;

    use super::{BackendCapabilities, DisplayMode, DisplaySnapshot, Resolution, ScalingMode};
    use crate::domain::SCHEMA_VERSION;

    fn snapshot() -> DisplaySnapshot {
        DisplaySnapshot {
            schema_version: SCHEMA_VERSION,
            backend_id: "test-backend".into(),
            captured_at: Utc::now(),
            payload: json!({ "mode": "native" }),
            summary: "Test snapshot".into(),
            driver_scaling: Vec::new(),
            driver_vibrance: Vec::new(),
            hdr: Vec::new(),
            vrr: Vec::new(),
            added_sizes: Vec::new(),
        }
    }

    #[test]
    fn resolution_rejects_zero_dimensions() {
        assert!(Resolution::new(0, 1440).is_err());
    }

    #[test]
    fn resolution_accepts_non_zero_dimensions() {
        assert_eq!(Resolution::new(2560, 1440).unwrap().width, 2560);
    }

    #[test]
    fn display_mode_rejects_a_zero_refresh_rate() {
        let resolution = Resolution::new(2560, 1440).unwrap();

        assert!(DisplayMode::new(resolution, 0).is_err());
    }

    #[test]
    fn capabilities_report_supported_scaling_modes() {
        let capabilities = BackendCapabilities::all();

        assert!(capabilities.supports_scaling(ScalingMode::Stretch));
        assert!(!BackendCapabilities::none().supports_scaling(ScalingMode::Stretch));
    }

    #[test]
    fn snapshot_schema_version_one_deserializes() {
        let json = serde_json::to_value(snapshot()).unwrap();

        assert_eq!(
            serde_json::from_value::<DisplaySnapshot>(json)
                .unwrap()
                .schema_version,
            SCHEMA_VERSION
        );
    }

    #[test]
    fn snapshot_deserialization_rejects_an_unsupported_schema_version() {
        let mut json = serde_json::to_value(snapshot()).unwrap();
        json["schemaVersion"] = 2.into();

        let error = serde_json::from_value::<DisplaySnapshot>(json).unwrap_err();

        assert!(error.to_string().contains("unsupported_schema_version"));
    }
}

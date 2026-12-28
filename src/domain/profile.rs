use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    domain::{
        SCHEMA_VERSION,
        display::{BackendCapabilities, DisplaySnapshot, Resolution, ScalingMode},
        validate_schema_version,
    },
    error::AppError,
};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    pub id: Uuid,
    pub name: String,
    pub steam_app_id: Option<u32>,
    pub executable_matchers: Vec<ExecutableMatcher>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch: Option<Box<LaunchProgram>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launcher: Option<Box<crate::integrations::launchers::Target>>,
    pub artwork: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchProgram {
    pub path: std::path::PathBuf,
    #[serde(default)]
    pub arguments: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutableMatcher {
    pub executable_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameProfile {
    pub schema_version: u32,
    pub id: Uuid,
    pub game: Game,
    /// The active preset uses the original display fields, so older profiles keep their settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<Uuid>,
    pub preset_name: String,
    /// All other presets for this game.
    pub presets: Vec<DisplayPreset>,
    pub target_display_id: String,
    pub display_settings: DisplaySettings,
    pub automation_rules: AutomationRules,
    pub enabled: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayPreset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Uuid>,
    pub name: String,
    pub target_display_id: String,
    pub display_settings: DisplaySettings,
}

fn default_preset_name() -> String {
    "Default".into()
}

pub(crate) fn validate_preset_names<'a>(
    names: impl IntoIterator<Item = &'a str>,
) -> Result<(), AppError> {
    let mut seen = BTreeSet::new();
    for name in names {
        if name.trim().is_empty() {
            return Err(AppError::validation(
                "preset_name_empty",
                "Give the preset a name.",
            ));
        }
        if name.chars().count() > 40 {
            return Err(AppError::validation(
                "preset_name_too_long",
                "Use 40 characters or fewer for the preset name.",
            ));
        }
        if !seen.insert(name.trim().to_lowercase()) {
            return Err(AppError::validation(
                "preset_name_taken",
                "This game already has a preset with that name.",
            ));
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GameProfileData {
    schema_version: u32,
    id: Uuid,
    game: Game,
    preset_id: Option<Uuid>,
    #[serde(default = "default_preset_name")]
    preset_name: String,
    #[serde(default)]
    presets: Vec<DisplayPreset>,
    target_display_id: String,
    display_settings: DisplaySettings,
    automation_rules: AutomationRules,
    enabled: bool,
}

impl<'de> Deserialize<'de> for GameProfile {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let data = GameProfileData::deserialize(deserializer)?;
        validate_schema_version(data.schema_version).map_err(serde::de::Error::custom)?;

        let profile = Self {
            schema_version: SCHEMA_VERSION,
            id: data.id,
            game: data.game,
            preset_id: data.preset_id,
            preset_name: data.preset_name,
            presets: data.presets,
            target_display_id: data.target_display_id,
            display_settings: data.display_settings,
            automation_rules: data.automation_rules,
            enabled: data.enabled,
        };
        profile
            .validate_presets()
            .map_err(serde::de::Error::custom)?;
        Ok(profile)
    }
}

impl GameProfile {
    /// Legacy profiles stay byte-for-byte comparable until an identity is needed and saved.
    pub fn ensure_preset_ids(&mut self) {
        self.preset_id.get_or_insert_with(Uuid::new_v4);
        for preset in &mut self.presets {
            preset.id.get_or_insert_with(Uuid::new_v4);
        }
    }

    fn validate_presets(&self) -> Result<(), AppError> {
        let mut ids = BTreeSet::new();
        for id in self
            .preset_id
            .into_iter()
            .chain(self.presets.iter().filter_map(|p| p.id))
        {
            if id.is_nil() || !ids.insert(id) {
                return Err(AppError::validation(
                    "invalid_preset_id",
                    "Each preset needs its own identity.",
                ));
            }
        }
        validate_preset_names(
            std::iter::once(self.preset_name.as_str())
                .chain(self.presets.iter().map(|p| p.name.as_str())),
        )?;
        for preset in &self.presets {
            preset.display_settings.validate()?;
        }
        Ok(())
    }

    /// Whether the game is left alone when it starts. Everything set for it is kept.
    pub fn paused(&self) -> bool {
        !self.automation_rules.apply_on_process_start
    }

    /// Whether this makes sense on any computer, so that it can be saved.
    ///
    /// It may ask for what cannot be done here. A game is kept when someone changes how games are
    /// shown, and then every choice saves itself while others are still missing.
    pub fn validate_for_saving(&self) -> Result<(), AppError> {
        validate_schema_version(self.schema_version)?;
        if self.game.name.trim().is_empty() {
            return Err(AppError::validation(
                "invalid_game_name",
                "A game profile needs a game name.",
            ));
        }
        self.validate_presets()?;
        self.display_settings.validate()
    }

    /// Whether a game can be shown like this with `capabilities`.
    pub fn validate(&self, capabilities: &BackendCapabilities) -> Result<(), AppError> {
        self.validate_for_saving()?;

        // Schema v1 keeps the field for native backends, but launch wrappers such as
        // Gamescope configure a game process and intentionally have no physical target.
        if capabilities.physical_switching && self.target_display_id.trim().is_empty() {
            return Err(AppError::validation(
                "invalid_target_display",
                "A target display must be selected.",
            ));
        }

        self.display_settings.validate_for(capabilities)
    }
}

pub const MIN_VIBRANCE: u8 = 0;
pub const NEUTRAL_VIBRANCE: u8 = 50;
pub const MAX_VIBRANCE: u8 = 100;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplaySettings {
    pub game_resolution: Resolution,
    pub output_resolution: Resolution,
    pub refresh_rate_millihertz: Option<u32>,
    pub scaling_mode: ScalingMode,
    pub fullscreen: bool,
    /// Stretched X may turn on full-screen scaling in the graphics driver while this game's
    /// settings are on. Only someone who asked for it gets that.
    #[serde(default)]
    pub use_driver_scaling: bool,
    /// Color vibrance percentage (0..=100, where 50 is neutral and 100 is maximum boost) applied
    /// in the graphics driver while this game's settings are on. `None` leaves it untouched.
    #[serde(default)]
    pub color_vibrance: Option<u8>,
    /// Whether to turn HDR on or off for this preset. None leaves the monitor alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hdr: Option<bool>,
    /// None keeps the existing refresh policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vrr: Option<bool>,
    /// Keep the scale of the desktop while this game's settings are on. A game then sees fewer
    /// pixels than its size on a scaled desktop, but everything next to it stays as large.
    #[serde(default)]
    pub keep_desktop_scale: bool,
    /// Turn the other monitors off while this game's settings are on.
    #[serde(default)]
    pub turn_off_other_monitors: bool,
}

impl DisplaySettings {
    /// Whether the picture has another size than the screen and is to fill it anyway.
    pub fn stretches(&self) -> bool {
        self.scaling_mode == ScalingMode::Stretch && self.game_resolution != self.output_resolution
    }

    fn validate(&self) -> Result<(), AppError> {
        if !self.game_resolution.is_valid() || !self.output_resolution.is_valid() {
            return Err(AppError::validation(
                "invalid_resolution",
                "Game and output resolutions must both use non-zero dimensions.",
            ));
        }

        if self.refresh_rate_millihertz == Some(0) {
            return Err(AppError::validation(
                "invalid_refresh_rate",
                "Refresh rate must be greater than zero millihertz when set.",
            ));
        }

        if self
            .color_vibrance
            .is_some_and(|level| level > MAX_VIBRANCE)
        {
            return Err(AppError::validation(
                "invalid_color_vibrance",
                "Color vibrance must be between 0 and 100 percent.",
            ));
        }

        Ok(())
    }

    fn validate_for(&self, capabilities: &BackendCapabilities) -> Result<(), AppError> {
        if !capabilities.supports_scaling(self.scaling_mode) {
            return Err(AppError::unsupported(
                "unsupported_scaling",
                "The selected display backend does not support this scaling mode.",
            ));
        }

        if !capabilities.game_resolution {
            return Err(AppError::unsupported(
                "unsupported_game_resolution",
                "The selected display backend cannot set game resolution.",
            ));
        }

        if !capabilities.output_resolution {
            return Err(AppError::unsupported(
                "unsupported_output_resolution",
                "The selected display backend cannot set output resolution.",
            ));
        }

        if self.refresh_rate_millihertz.is_some() && !capabilities.refresh_rate {
            return Err(AppError::unsupported(
                "unsupported_refresh_rate",
                "The selected display backend cannot set refresh rate.",
            ));
        }

        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRules {
    pub apply_on_process_start: bool,
    pub restore_on_final_process_exit: bool,
    /// The game's settings are only on while it is in front. The desktop then comes back whenever
    /// another window is in front on the game's monitor, so [`Self::restore_on_final_process_exit`] does not count.
    #[serde(default)]
    pub only_in_front: bool,
    /// Someone who only looks at another window for a moment should not have the screen switch
    /// twice. Counts together with [`Self::only_in_front`].
    #[serde(default)]
    pub wait_before_switching: bool,
    #[serde(default)]
    pub switch_before_launching: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveProfileLayer {
    pub profile_id: Uuid,
    pub matching_process_ids: BTreeSet<u32>,
    pub prior_snapshot: DisplaySnapshot,
    pub applied_at: DateTime<Utc>,
    pub status: ActiveProfileStatus,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActiveProfileStatus {
    Applying,
    Active,
    Restoring,
    RestorationFailed,
}

#[cfg(test)]
mod tests {
    use super::{AutomationRules, DisplaySettings, ExecutableMatcher, Game, GameProfile};
    use crate::domain::{
        SCHEMA_VERSION,
        display::{BackendCapabilities, Resolution, ScalingMode},
    };
    use uuid::Uuid;

    mod fixtures {
        use super::*;

        pub fn stretch_profile() -> GameProfile {
            GameProfile {
                preset_id: None,
                preset_name: "Default".into(),
                presets: Vec::new(),
                schema_version: SCHEMA_VERSION,
                id: Uuid::nil(),
                game: Game {
                    id: Uuid::nil(),
                    name: "Example Game".into(),
                    steam_app_id: Some(252_490),
                    executable_matchers: vec![ExecutableMatcher {
                        executable_name: "RustClient.exe".into(),
                    }],
                    launcher: None,
                    launch: None,
                    artwork: None,
                },
                target_display_id: "display-1".into(),
                display_settings: DisplaySettings {
                    game_resolution: Resolution::new(1920, 1440).unwrap(),
                    output_resolution: Resolution::new(2560, 1440).unwrap(),
                    refresh_rate_millihertz: Some(240_000),
                    scaling_mode: ScalingMode::Stretch,
                    fullscreen: true,
                    use_driver_scaling: false,
                    color_vibrance: None,
                    hdr: None,
                    vrr: None,
                    keep_desktop_scale: false,
                    turn_off_other_monitors: false,
                },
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
    }

    #[test]
    fn profile_rejects_unsupported_stretch() {
        let profile = fixtures::stretch_profile();

        assert_eq!(
            profile
                .validate(&BackendCapabilities::none())
                .unwrap_err()
                .code(),
            "unsupported_scaling"
        );
    }

    #[test]
    fn profile_json_is_camel_case_and_refresh_is_integer() {
        let json = serde_json::to_value(fixtures::stretch_profile()).unwrap();

        assert_eq!(json["displaySettings"]["refreshRateMillihertz"], 240_000);
    }

    #[test]
    fn profile_validates_when_backend_supports_every_requested_setting() {
        assert!(
            fixtures::stretch_profile()
                .validate(&BackendCapabilities::all())
                .is_ok()
        );
    }

    #[test]
    fn launch_wrapping_profile_does_not_require_a_physical_display_target() {
        let mut profile = fixtures::stretch_profile();
        profile.target_display_id.clear();
        let mut capabilities = BackendCapabilities::all();
        capabilities.physical_switching = false;
        capabilities.snapshot_restoration = false;
        capabilities.launch_wrapping = true;

        assert!(profile.validate(&capabilities).is_ok());
    }

    #[test]
    fn physical_switching_profile_requires_a_display_target() {
        let mut profile = fixtures::stretch_profile();
        profile.target_display_id.clear();

        assert_eq!(
            profile
                .validate(&BackendCapabilities::all())
                .unwrap_err()
                .code(),
            "invalid_target_display"
        );
    }

    #[test]
    fn profile_rejects_unsupported_refresh_rate() {
        let mut capabilities = BackendCapabilities::all();
        capabilities.refresh_rate = false;

        assert_eq!(
            fixtures::stretch_profile()
                .validate(&capabilities)
                .unwrap_err()
                .code(),
            "unsupported_refresh_rate"
        );
    }

    #[test]
    fn profile_schema_version_one_is_accepted() {
        let profile = fixtures::stretch_profile();

        assert_eq!(profile.schema_version, SCHEMA_VERSION);
        assert!(profile.validate(&BackendCapabilities::all()).is_ok());
    }

    #[test]
    fn profile_rejects_an_unsupported_schema_version_during_validation() {
        let mut profile = fixtures::stretch_profile();
        profile.schema_version = 2;

        assert_eq!(
            profile
                .validate(&BackendCapabilities::all())
                .unwrap_err()
                .code(),
            "unsupported_schema_version"
        );
    }

    #[test]
    fn profile_deserialization_rejects_an_unsupported_schema_version() {
        let mut json = serde_json::to_value(fixtures::stretch_profile()).unwrap();
        json["schemaVersion"] = 2.into();

        let error = serde_json::from_value::<GameProfile>(json).unwrap_err();

        assert!(error.to_string().contains("unsupported_schema_version"));
    }

    #[test]
    fn profile_rejects_color_vibrance_above_one_hundred() {
        let mut profile = fixtures::stretch_profile();
        profile.display_settings.color_vibrance = Some(101);

        assert_eq!(
            profile
                .validate(&BackendCapabilities::all())
                .unwrap_err()
                .code(),
            "invalid_color_vibrance"
        );
    }
}

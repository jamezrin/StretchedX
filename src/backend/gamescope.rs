use std::process::Command;

use async_trait::async_trait;

use crate::{
    backend::{DisplayBackend, choice::SAVED_BY_ANOTHER},
    domain::{
        BackendCapabilities, Display, DisplaySettings, DisplaySnapshot, GameProfile, ScalingMode,
    },
    error::AppError,
};

/// Narrow command boundary that makes Gamescope availability probing deterministic in tests.
pub trait GamescopeCommand {
    fn help(&self) -> Result<GamescopeHelpOutput, String>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GamescopeHelpOutput {
    pub stdout: String,
    pub stderr: String,
}

struct SystemGamescopeCommand;

impl GamescopeCommand for SystemGamescopeCommand {
    fn help(&self) -> Result<GamescopeHelpOutput, String> {
        let output = Command::new("gamescope")
            .arg("--help")
            .output()
            .map_err(|error| error.to_string())?;

        if output.status.success() {
            Ok(GamescopeHelpOutput {
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            })
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(format!(
                "gamescope --help exited with {}: {stderr}",
                output.status
            ))
        }
    }
}

/// Gamescope capability probe and launch-option generator.
///
/// Gamescope wraps an individual game; it never changes the user's desktop mode. Consequently,
/// this type deliberately reports physical snapshot, apply, and restoration as unsupported.
#[derive(Clone, Debug)]
pub struct GamescopeBackend {
    version: Option<String>,
    capabilities: BackendCapabilities,
    supports_fullscreen: bool,
}

impl GamescopeBackend {
    pub fn probe() -> Result<Self, AppError> {
        Self::probe_with_command(SystemGamescopeCommand)
    }

    pub fn probe_with_command(command: impl GamescopeCommand) -> Result<Self, AppError> {
        let output = command.help().map_err(|message| {
            AppError::unsupported(
                "gamescope_unavailable",
                format!("Gamescope could not be probed: {message}"),
            )
        })?;
        let help = format!("{}\n{}", output.stdout, output.stderr);

        Ok(Self::from_help(&help))
    }

    pub fn from_help(help: &str) -> Self {
        let has_scaler = has_option(help, "-S", "--scaler");
        let capabilities = BackendCapabilities {
            game_resolution: has_option(help, "-w", "--nested-width")
                && has_option(help, "-h", "--nested-height"),
            output_resolution: has_option(help, "-W", "--output-width")
                && has_option(help, "-H", "--output-height"),
            refresh_rate: has_option(help, "-r", "--nested-refresh"),
            scaling_stretch: has_scaler && mentions(help, "stretch"),
            scaling_fit: has_scaler && mentions(help, "fit"),
            scaling_fill: has_scaler && mentions(help, "fill"),
            scaling_integer: has_scaler && mentions(help, "integer"),
            scaling_native: has_scaler && (mentions(help, "auto") || mentions(help, "native")),
            physical_switching: false,
            snapshot_restoration: false,
            launch_wrapping: false,
            signal_follows_game: false,
            desktop_scale: false,
            other_monitors_off: false,
            follows_front: false,
        };
        let supports_fullscreen = has_option(help, "-f", "--fullscreen");
        let mut capabilities = capabilities;
        let supports_any_scaler = capabilities.scaling_stretch
            || capabilities.scaling_fit
            || capabilities.scaling_fill
            || capabilities.scaling_integer
            || capabilities.scaling_native;
        capabilities.launch_wrapping = capabilities.game_resolution
            && capabilities.output_resolution
            && supports_any_scaler
            && supports_fullscreen;

        Self {
            version: version_from_help(help),
            capabilities,
            supports_fullscreen,
        }
    }

    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    pub fn capabilities(&self) -> &BackendCapabilities {
        &self.capabilities
    }
}

#[async_trait]
impl DisplayBackend for GamescopeBackend {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        Ok(self.capabilities.clone())
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        #[cfg(target_os = "linux")]
        {
            let displays = super::linux_displays::connected_displays();
            if !displays.is_empty() {
                return Ok(displays);
            }
        }
        Err(AppError::unsupported(
            "unsupported_display_enumeration",
            "Your monitors could not be detected.",
        ))
    }

    async fn snapshot(&self, _profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        Err(AppError::unsupported(
            "unsupported_physical_snapshot",
            "Gamescope launch wrapping does not snapshot the physical desktop display state.",
        ))
    }

    async fn apply(
        &self,
        _profile: &GameProfile,
        _before: &DisplaySnapshot,
    ) -> Result<(), AppError> {
        Err(AppError::unsupported(
            "unsupported_physical_apply",
            "Gamescope launch wrapping cannot apply a physical desktop display profile.",
        ))
    }

    async fn restore(&self, _snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        Err(AppError::unsupported(
            SAVED_BY_ANOTHER,
            "Gamescope launch wrapping never changes the desktop, so another backend saved this.",
        ))
    }

    /// Creates the text users can paste into Steam's per-game launch-options field.
    /// No Steam file is changed by this operation.
    fn launch_options(&self, settings: &DisplaySettings) -> Result<String, AppError> {
        let mut arguments = self.arguments(settings)?;
        arguments.push("%command%".into());
        Ok(format!("gamescope {}", arguments.join(" ")))
    }
}

impl GamescopeBackend {
    pub fn arguments(&self, settings: &DisplaySettings) -> Result<Vec<String>, AppError> {
        validate_resolution(settings)?;
        require(
            self.capabilities.game_resolution,
            "unsupported_game_resolution",
            "This Gamescope installation cannot set a game resolution.",
        )?;
        require(
            self.capabilities.output_resolution,
            "unsupported_output_resolution",
            "This Gamescope installation cannot set an output resolution.",
        )?;
        require(
            self.capabilities.supports_scaling(settings.scaling_mode),
            "unsupported_gamescope_scaling",
            "This Gamescope installation does not support the selected scaling mode.",
        )?;
        if settings.fullscreen {
            require(
                self.supports_fullscreen,
                "unsupported_fullscreen",
                "This Gamescope installation cannot request fullscreen mode.",
            )?;
        }

        let mut arguments = vec![
            "-w".to_owned(),
            settings.game_resolution.width.to_string(),
            "-h".to_owned(),
            settings.game_resolution.height.to_string(),
            "-W".to_owned(),
            settings.output_resolution.width.to_string(),
            "-H".to_owned(),
            settings.output_resolution.height.to_string(),
        ];

        if let Some(refresh_rate) = settings.refresh_rate_millihertz {
            require(
                self.capabilities.refresh_rate,
                "unsupported_refresh_rate",
                "This Gamescope installation cannot set refresh rate.",
            )?;
            if refresh_rate == 0 {
                return Err(AppError::validation(
                    "invalid_refresh_rate",
                    "Refresh rate must be greater than zero millihertz when set.",
                ));
            }
            arguments.extend(["-r".to_owned(), format_refresh_rate(refresh_rate)]);
        }

        arguments.extend([
            "-S".to_owned(),
            gamescope_scaler(settings.scaling_mode).to_owned(),
        ]);
        if settings.fullscreen {
            arguments.push("-f".to_owned());
        }
        arguments.push("--".to_owned());

        Ok(arguments)
    }
}

fn validate_resolution(settings: &DisplaySettings) -> Result<(), AppError> {
    if !settings.game_resolution.is_valid() || !settings.output_resolution.is_valid() {
        return Err(AppError::validation(
            "invalid_resolution",
            "Game and output resolutions must both use non-zero dimensions.",
        ));
    }

    Ok(())
}

fn require(condition: bool, code: &str, message: &str) -> Result<(), AppError> {
    if condition {
        Ok(())
    } else {
        Err(AppError::unsupported(code, message))
    }
}

fn gamescope_scaler(scaling_mode: ScalingMode) -> &'static str {
    match scaling_mode {
        ScalingMode::Stretch => "stretch",
        ScalingMode::Fit => "fit",
        ScalingMode::Fill => "fill",
        ScalingMode::Integer => "integer",
        ScalingMode::Native => "auto",
    }
}

/// Gamescope's `-r` takes a whole number: 3.17 drops anything after the digits, which would turn
/// 59.94 into 59, and newer versions refuse it.
fn format_refresh_rate(refresh_rate_millihertz: u32) -> String {
    refresh_rate_millihertz
        .saturating_add(500)
        .div_euclid(1_000)
        .to_string()
}

fn has_option(help: &str, short: &str, long: &str) -> bool {
    help.split_whitespace().any(|word| {
        let option = word.trim_matches(|character: char| {
            matches!(character, ',' | ':' | ';' | '(' | ')' | '[' | ']')
        });
        option == short || option == long
    })
}

fn mentions(help: &str, expected: &str) -> bool {
    help.split(|character: char| !character.is_ascii_alphanumeric() && character != '-')
        .any(|word| word.eq_ignore_ascii_case(expected))
}

fn version_from_help(help: &str) -> Option<String> {
    help.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        let command = words.next()?;
        if !command.eq_ignore_ascii_case("gamescope") {
            return None;
        }

        let version = match words.next()? {
            word if word.eq_ignore_ascii_case("version") => words.next()?,
            word => word,
        };
        let version = version.trim_start_matches('v');
        (version.chars().any(|character| character.is_ascii_digit())
            && version.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '+')
            }))
        .then(|| version.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::{GamescopeBackend, format_refresh_rate};

    #[test]
    fn refresh_is_a_whole_number_because_gamescope_ignores_or_rejects_fractions() {
        assert_eq!(format_refresh_rate(59_940), "60");
        assert_eq!(format_refresh_rate(143_856), "144");
        assert_eq!(format_refresh_rate(240_000), "240");
    }

    #[test]
    fn a_missing_required_option_disables_launch_wrapping() {
        let backend = GamescopeBackend::from_help("gamescope -w -h -W -H -S stretch");

        assert!(!backend.capabilities().launch_wrapping);
    }
}

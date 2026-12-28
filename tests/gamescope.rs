mod support;

use std::fs;

use stretchedx_lib::{
    backend::{
        DisplayBackend,
        gamescope::{GamescopeBackend, GamescopeCommand, GamescopeHelpOutput},
    },
    domain::{DisplaySettings, Resolution, ScalingMode},
    integrations::steam::SteamDiscovery,
};
use tempfile::tempdir;
use uuid::Uuid;

const GAMESCOPE_HELP: &str = r#"gamescope version 3.15.5
  -w, --nested-width <width>
  -h, --nested-height <height>
  -W, --output-width <width>
  -H, --output-height <height>
  -r, --nested-refresh <refresh>
  -S, --scaler <filter> (auto, integer, fit, fill, stretch)
  -f, --fullscreen
"#;

struct FixedGamescopeCommand {
    help: Result<GamescopeHelpOutput, String>,
}

impl GamescopeCommand for FixedGamescopeCommand {
    fn help(&self) -> Result<GamescopeHelpOutput, String> {
        self.help.clone()
    }
}

fn help_on_stdout() -> GamescopeHelpOutput {
    GamescopeHelpOutput {
        stdout: GAMESCOPE_HELP.into(),
        stderr: String::new(),
    }
}

fn stretch_settings() -> DisplaySettings {
    DisplaySettings {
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
    }
}

#[test]
fn stretch_profile_generates_stable_launch_options() {
    let backend = GamescopeBackend::probe_with_command(FixedGamescopeCommand {
        help: Ok(help_on_stdout()),
    })
    .unwrap();

    let options = backend.launch_options(&stretch_settings()).unwrap();

    assert_eq!(
        options,
        "gamescope -w 1920 -h 1440 -W 2560 -H 1440 -r 240 -S stretch -f -- %command%"
    );
}

#[test]
fn probe_uses_the_injected_command_boundary() {
    let backend = GamescopeBackend::probe_with_command(FixedGamescopeCommand {
        help: Ok(help_on_stdout()),
    })
    .unwrap();

    assert_eq!(backend.version(), Some("3.15.5"));
    assert!(backend.capabilities().launch_wrapping);
}

#[test]
fn probe_combines_realistic_stdout_and_stderr_help_output() {
    let backend = GamescopeBackend::probe_with_command(FixedGamescopeCommand {
        help: Ok(GamescopeHelpOutput {
            stdout: "Usage: gamescope [options]\n".into(),
            stderr: GAMESCOPE_HELP.replace("version 3.15.5", "version v3.15.5"),
        }),
    })
    .unwrap();

    assert_eq!(backend.version(), Some("3.15.5"));
    assert!(backend.capabilities().launch_wrapping);
}

#[test]
fn unsupported_scaling_is_rejected_instead_of_degraded() {
    let backend = GamescopeBackend::probe_with_command(FixedGamescopeCommand {
        help: Ok(GamescopeHelpOutput {
            stdout: GAMESCOPE_HELP.replace("stretch", "linear"),
            stderr: String::new(),
        }),
    })
    .unwrap();

    assert_eq!(
        backend
            .launch_options(&stretch_settings())
            .unwrap_err()
            .code(),
        "unsupported_gamescope_scaling"
    );
}

#[test]
fn missing_scaler_disables_launch_wrapping() {
    let backend = GamescopeBackend::probe_with_command(FixedGamescopeCommand {
        help: Ok(GamescopeHelpOutput {
            stdout: GAMESCOPE_HELP
                .lines()
                .filter(|line| !line.contains("--scaler"))
                .collect::<Vec<_>>()
                .join("\n"),
            stderr: String::new(),
        }),
    })
    .unwrap();

    assert!(!backend.capabilities().launch_wrapping);
}

#[tokio::test]
async fn gamescope_never_claims_physical_display_lifecycle_support() {
    let backend = GamescopeBackend::probe_with_command(FixedGamescopeCommand {
        help: Ok(help_on_stdout()),
    })
    .unwrap();

    assert!(!backend.capabilities().physical_switching);
    assert!(!backend.capabilities().snapshot_restoration);
    assert_eq!(
        backend
            .snapshot(&support::profile(Uuid::new_v4(), "game.exe"))
            .await
            .unwrap_err()
            .code(),
        "unsupported_physical_snapshot"
    );
}

#[test]
fn steam_libraries_and_manifests_are_discovered() {
    let directory = tempdir().unwrap();
    let steam_root = directory.path().join("Steam");
    let steamapps = steam_root.join("steamapps");
    fs::create_dir_all(&steamapps).unwrap();

    let libraryfolders = include_str!("fixtures/libraryfolders.vdf")
        .replace("__STEAM_LIBRARY__", steam_root.to_str().unwrap());
    fs::write(steamapps.join("libraryfolders.vdf"), libraryfolders).unwrap();
    fs::write(
        steamapps.join("appmanifest_252490.acf"),
        include_str!("fixtures/appmanifest_252490.acf"),
    )
    .unwrap();

    let games = SteamDiscovery::scan(std::slice::from_ref(&steam_root)).unwrap();

    assert_eq!(games.len(), 1);
    assert_eq!(games[0].app_id, 252490);
    assert_eq!(games[0].name, "Rust");
    assert_eq!(
        games[0].install_dir,
        steam_root.join("steamapps").join("common").join("rust")
    );
    assert!(games[0].manifest_path.ends_with("appmanifest_252490.acf"));
}

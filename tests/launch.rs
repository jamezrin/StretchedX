#![cfg(target_os = "linux")]
mod support;
use std::{fs, os::unix::fs::PermissionsExt, process::Command};
use stretchedx_lib::{app::AppPaths, storage::AppConfigV1};
use support::{GAMESCOPE_HELP, profile};
use uuid::Uuid;

#[test]
fn steam_reads_each_saved_shape_and_preserves_the_original_command() {
    let root = tempfile::tempdir().unwrap();
    let paths = AppPaths::in_directory(root.path().join("com.jamezrin.stretchedx"));
    fs::create_dir_all(paths.profiles_path().parent().unwrap()).unwrap();
    let lock =
        fs::File::create(paths.profiles_path().parent().unwrap().join("running.lock")).unwrap();
    lock.try_lock().unwrap();
    fs::write(paths.settings_path(), r#"{"userPause":"indefinite"}"#).unwrap();
    let script = root.path().join("gamescope");
    fs::write(&script,format!("#!/bin/sh\nif [ \"$1\" = --help ]; then echo '{GAMESCOPE_HELP}'; else printf '%s\\n' \"$@\"; fi")).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let launch = |desktop: &str| {
        let result = Command::new(env!("CARGO_BIN_EXE_stretchedx"))
            .env("XDG_CONFIG_HOME", root.path())
            .env("PATH", root.path())
            .env("XDG_CURRENT_DESKTOP", desktop)
            .env("XDG_SESSION_TYPE", "wayland")
            .args([
                "launch",
                "--steam-app-id",
                "252490",
                "--",
                "/bin/echo",
                "two words",
                "--updated",
                "$HOME",
            ])
            .output()
            .unwrap();
        assert!(result.status.success());
        String::from_utf8(result.stdout).unwrap()
    };
    let run = || launch("GNOME");
    let mut game = profile(Uuid::new_v4(), "game");
    game.enabled = false;
    game.game.executable_matchers.clear();
    game.automation_rules.apply_on_process_start = false;
    for width in [1280, 1440] {
        game.display_settings.game_resolution.width = width;
        let data = serde_json::to_vec(&AppConfigV1::new(vec![game.clone()])).unwrap();
        fs::write(paths.profiles_path(), &data).unwrap();
        let output = run();
        assert!(output.starts_with(&format!("-w\n{width}\n")), "{output}");
        assert!(output.ends_with("--\n/bin/echo\ntwo words\n--updated\n$HOME\n"));
        assert_eq!(fs::read(paths.profiles_path()).unwrap(), data);
    }
    fs::write(paths.settings_path(), r#"{"switchDesktop":true}"#).unwrap();
    assert!(launch("KDE").starts_with("-w\n"));
    let native = fs::File::create(paths.settings_path().with_file_name("temporary.lock")).unwrap();
    native.try_lock().unwrap();
    assert!(launch("KDE").starts_with("-w\n"));
    assert_eq!(run(), "two words --updated $HOME\n");
    fs::write(paths.settings_path(), r#"{"switchPlasma":true}"#).unwrap();
    assert!(launch("KDE").starts_with("-w\n"));
    let plasma = fs::File::create(paths.settings_path().with_file_name("persistent.lock")).unwrap();
    plasma.try_lock().unwrap();
    assert_eq!(launch("KDE"), "two words --updated $HOME\n");
    assert!(run().starts_with("-w\n"));
    fs::remove_file(paths.settings_path()).unwrap();
    fs::remove_file(&script).unwrap();
    assert_eq!(run(), "two words --updated $HOME\n");
    fs::write(paths.profiles_path(), "broken").unwrap();
    assert_eq!(run(), "two words --updated $HOME\n");
    assert!(!paths.recovery_path().exists());
}

#[test]
fn the_steam_line_quotes_the_installed_path_and_rejects_placeholders() {
    use stretchedx_lib::launch::steam_options;
    let line = steam_options(std::path::Path::new("/games/Jo's games/stretchedx"), 13).unwrap();
    assert_eq!(
        line,
        "'/games/Jo'\\''s games/stretchedx' launch --steam-app-id 13 -- %command%"
    );
    for path in ["relative", "/bad/%command%", "/bad/\n"] {
        assert!(steam_options(std::path::Path::new(path), 13).is_none());
    }
}

#[test]
fn standalone_arguments_arrive_in_order_in_the_programs_directory() {
    use stretchedx_lib::{domain::profile::LaunchProgram, launch::start};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("game with spaces");
    std::os::unix::fs::symlink("/bin/sh", &path).unwrap();
    fs::write(
        dir.path().join("record"),
        r#"printf '%s\n' "$@" > received"#,
    )
    .unwrap();
    let mut game = profile(Uuid::new_v4(), "game");
    game.game.launch = Some(Box::new(LaunchProgram {
        path,
        arguments: vec![
            "record".into(),
            "two words".into(),
            "$HOME".into(),
            String::new(),
        ],
    }));
    assert!(start(&game, false).is_err());
    game.game.steam_app_id = None;
    assert!(start(&game, false).unwrap().wait().unwrap().success());
    assert_eq!(
        fs::read_to_string(dir.path().join("received")).unwrap(),
        "two words\n$HOME\n\n"
    );
}

#[test]
fn incomplete_wrapper_requests_fail_without_launching() {
    for args in [
        vec!["launch"],
        vec!["launch", "--steam-app-id", "0", "--", "/bin/true"],
        vec!["launch", "--steam-app-id", "1", "--"],
    ] {
        assert!(
            !Command::new(env!("CARGO_BIN_EXE_stretchedx"))
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
}

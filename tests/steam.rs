use std::{fs, path::Path};

use stretchedx_lib::integrations::steam::{SteamDiscovery, SteamGame, launch_url};
use tempfile::tempdir;

fn install(library: &Path, app_id: u32, name: &str) {
    let steamapps = library.join("steamapps");
    fs::create_dir_all(&steamapps).unwrap();
    fs::write(
        steamapps.join(format!("appmanifest_{app_id}.acf")),
        format!(
            r#""AppState" {{ "appid" "{app_id}" "name" "{name}" "installdir" "game-{app_id}" }}"#
        ),
    )
    .unwrap();
}

fn names(games: &[SteamGame]) -> Vec<&str> {
    games.iter().map(|game| game.name.as_str()).collect()
}

#[cfg(unix)]
#[test]
fn a_library_reached_through_a_symlink_is_listed_once() {
    let home = tempdir().unwrap();
    let steam = home.path().join(".local/share/Steam");
    install(&steam, 730, "Counter-Strike 2");
    let link = home.path().join("steam");
    std::os::unix::fs::symlink(&steam, &link).unwrap();

    let games = SteamDiscovery::scan(&[link, steam]).unwrap();

    assert_eq!(names(&games), ["Counter-Strike 2"]);
}

#[test]
fn a_game_present_in_two_libraries_is_listed_once() {
    let directory = tempdir().unwrap();
    let (first, second) = (directory.path().join("a"), directory.path().join("b"));
    install(&first, 730, "Counter-Strike 2");
    install(&second, 730, "Counter-Strike 2");

    let games = SteamDiscovery::scan(&[first, second]).unwrap();

    assert_eq!(names(&games), ["Counter-Strike 2"]);
}

#[test]
fn an_unreadable_manifest_does_not_hide_the_other_games() {
    let directory = tempdir().unwrap();
    install(directory.path(), 730, "Counter-Strike 2");
    fs::write(
        directory.path().join("steamapps/appmanifest_999.acf"),
        r#""AppState" { "appid" "999""#,
    )
    .unwrap();

    let games = SteamDiscovery::scan(&[directory.path().to_owned()]).unwrap();

    assert_eq!(names(&games), ["Counter-Strike 2"]);
}

#[test]
fn a_damaged_library_list_does_not_hide_the_main_library() {
    let directory = tempdir().unwrap();
    install(directory.path(), 730, "Counter-Strike 2");
    fs::write(
        directory.path().join("steamapps/libraryfolders.vdf"),
        r#""libraryfolders" {"#,
    )
    .unwrap();

    let games = SteamDiscovery::scan(&[directory.path().to_owned()]).unwrap();

    assert_eq!(names(&games), ["Counter-Strike 2"]);
}

#[test]
fn a_scan_that_finds_nothing_because_of_errors_reports_the_error() {
    let directory = tempdir().unwrap();
    // A folder cannot be read as a file, on any system.
    fs::create_dir_all(directory.path().join("steamapps/libraryfolders.vdf")).unwrap();

    let error = SteamDiscovery::scan(&[directory.path().to_owned()]).unwrap_err();

    assert_eq!(error.code(), "read_steam_libraryfolders_failed");
}

#[test]
fn steam_tools_and_runtimes_are_not_listed_as_games() {
    let directory = tempdir().unwrap();
    for (app_id, name) in [
        (228_980, "Steamworks Common Redistributables"),
        (250_820, "SteamVR"),
        (258_550, "Rust Dedicated Server"),
        (1_161_040, "Proton BattlEye Runtime"),
        (1_493_710, "Proton Experimental"),
        (1_628_350, "Steam Linux Runtime 3.0 (sniper)"),
        (1_826_330, "Proton EasyAntiCheat Runtime"),
        (2_180_100, "Proton Hotfix"),
        (2_805_730, "Proton 9.0 (Beta)"),
    ] {
        install(directory.path(), app_id, name);
    }
    install(directory.path(), 252_490, "Rust");
    install(directory.path(), 900_001, "Proton Pulse");

    let games = SteamDiscovery::scan(&[directory.path().to_owned()]).unwrap();

    assert_eq!(names(&games), ["Rust", "Proton Pulse"]);
}

#[test]
fn only_a_real_steam_game_can_be_opened_in_steam() {
    assert_eq!(launch_url(252_490).unwrap(), "steam://rungameid/252490");
    assert_eq!(launch_url(0), None);
}

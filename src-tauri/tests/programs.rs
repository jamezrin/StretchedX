use std::path::PathBuf;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use stretchedx_lib::{
    app::FoundGames,
    error::AppError,
    integrations::steam::SteamGame,
    programs::{Program, icon_data_uri, installed_steam_game, listable_programs, program_name},
};

const WINDOWS: &str = r"C:\Windows";
const OWN: &str = r"C:\Users\player\Stretched X\stretchedx.exe";

fn steam_game(app_id: u32, name: &str, install_dir: &str) -> SteamGame {
    SteamGame {
        app_id,
        name: name.into(),
        install_dir: PathBuf::from(install_dir),
        manifest_path: PathBuf::from(format!("appmanifest_{app_id}.acf")),
    }
}

fn listable(paths: &[&str]) -> Vec<String> {
    listable_programs(paths.iter().map(|path| (*path).to_owned()), WINDOWS, OWN)
}

#[test]
fn games_from_any_launcher_are_listed_in_the_order_their_windows_were_used() {
    let paths = [
        r"D:\Battle.net\Diablo IV\Diablo IV.exe",
        r"C:\Ubisoft\ACMirage\ACMirage.exe",
        r"C:\Users\player\Discord\Discord.exe",
    ];

    assert_eq!(listable(&paths), paths);
}

#[test]
fn windows_own_programs_are_left_out_however_the_path_is_written() {
    assert_eq!(
        listable(&[
            r"C:\Windows\explorer.exe",
            r"c:\WINDOWS\System32\ApplicationFrameHost.exe",
            r"C:/Windows/SystemApps/TextInputHost.exe",
        ]),
        Vec::<String>::new()
    );
}

#[test]
fn a_folder_that_only_starts_like_the_windows_folder_is_kept() {
    let game = r"C:\WindowsGames\Solitaire.exe";

    assert_eq!(listable(&[game]), [game]);
}

#[test]
fn stretchedx_never_offers_itself() {
    assert_eq!(
        listable(&[r"C:\Users\Player\Stretched X\StretchedX.exe"]),
        Vec::<String>::new()
    );
}

#[test]
fn a_program_with_several_windows_is_listed_once() {
    assert_eq!(
        listable(&[r"D:\Games\Game.exe", r"D:\Games\GAME.exe"]),
        [r"D:\Games\Game.exe"]
    );
}

#[test]
fn a_running_program_is_recognised_as_the_steam_game_it_belongs_to() {
    let games = [
        steam_game(1, "Rust Editor", r"D:\Steam\steamapps\common\Rust"),
        steam_game(252_490, "Rust", r"D:\Steam\steamapps\common\RustClient\"),
    ];

    let found = installed_steam_game(r"d:/steam/steamapps/common/RustClient/bin/Rust.exe", &games);

    assert_eq!(found.map(|game| game.app_id), Some(252_490));
    assert_eq!(installed_steam_game(r"D:\Games\Game.exe", &games), None);
}

#[test]
fn a_program_inside_a_steam_game_takes_that_games_name_and_id() {
    let games = [steam_game(
        252_490,
        "Rust",
        r"D:\Steam\steamapps\common\Rust",
    )];

    let rust = Program::at(
        r"D:\Steam\steamapps\common\Rust\RustClient.exe",
        Some("RustClient"),
        None,
        &games,
    );
    let other = Program::at(
        r"D:\Diablo IV\Diablo IV.exe",
        Some("Diablo IV"),
        None,
        &games,
    );

    assert_eq!(rust.name, "Rust");
    assert_eq!(rust.executable_name, "RustClient.exe");
    assert_eq!(rust.steam_app_id, Some(252_490));
    assert_eq!(other.name, "Diablo IV");
    assert_eq!(other.steam_app_id, None);
}

#[test]
fn a_program_is_named_after_its_description_then_its_product_then_its_file() {
    let path = r"D:\Games\Diablo IV\Diablo IV.exe";

    assert_eq!(
        program_name(path, Some(" Diablo® IV "), Some("D4")),
        "Diablo® IV"
    );
    assert_eq!(program_name(path, Some("  "), Some("D4")), "D4");
    assert_eq!(program_name(path, None, None), "Diablo IV");
}

#[test]
fn an_unreal_engine_file_name_is_shortened_to_the_game() {
    assert_eq!(
        program_name(r"D:\Games\Hogwarts-Win64-Shipping.exe", None, None),
        "Hogwarts"
    );
}

fn decoded(data_uri: &str) -> (u32, u32, Vec<u8>) {
    let bytes = STANDARD
        .decode(data_uri.strip_prefix("data:image/png;base64,").unwrap())
        .unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    pixels.truncate(info.buffer_size());
    (info.width, info.height, pixels)
}

#[test]
fn an_icon_keeps_its_colours_and_transparency() {
    let blue_then_half_red = [255, 0, 0, 255, 0, 0, 255, 128];

    let icon = icon_data_uri(2, 1, &blue_then_half_red, &[0; 8]).unwrap();

    assert_eq!(decoded(&icon), (2, 1, vec![0, 0, 255, 255, 255, 0, 0, 128]));
}

#[test]
fn an_old_icon_without_transparency_data_uses_its_mask() {
    let white_then_black = [255, 255, 255, 0, 0, 0, 0, 0];
    let second_pixel_is_see_through = [0, 0, 0, 0, 255, 255, 255, 0];

    let icon = icon_data_uri(2, 1, &white_then_black, &second_pixel_is_see_through).unwrap();

    assert_eq!(decoded(&icon), (2, 1, vec![255, 255, 255, 255, 0, 0, 0, 0]));
}

#[test]
fn an_icon_whose_pixels_do_not_match_its_size_is_dropped() {
    assert_eq!(icon_data_uri(2, 2, &[0; 4], &[0; 4]), None);
    assert_eq!(icon_data_uri(0, 0, &[], &[]), None);
}

#[test]
fn a_steam_failure_does_not_hide_the_running_programs() {
    let program = Program {
        name: "Diablo IV".into(),
        executable_name: "Diablo IV.exe".into(),
        icon: None,
        steam_app_id: None,
    };
    let failure = AppError::storage("steam_library_unreadable", "Steam's library is damaged.");

    let found = FoundGames::from_sources(Err(failure.clone()), |_| Ok(vec![program.clone()]));

    assert_eq!(found.running, [program]);
    assert!(found.steam.is_empty());
    assert_eq!(found.errors, [failure]);
}

#[test]
fn a_failure_to_list_running_programs_does_not_hide_steam_games() {
    let rust = steam_game(252_490, "Rust", r"D:\Steam\steamapps\common\Rust");
    let failure = AppError::backend("window_list_failed", "Windows did not answer.", Some(5));

    let found = FoundGames::from_sources(Ok(vec![rust]), |_| Err(failure.clone()));

    assert!(found.running.is_empty());
    assert_eq!(found.steam[0].name, "Rust");
    assert_eq!(found.errors, [failure]);
}

#[test]
fn found_games_reach_the_window_in_camel_case() {
    let found = FoundGames::from_sources(Ok(Vec::new()), |_| {
        Ok(vec![Program {
            name: "Rust".into(),
            executable_name: "RustClient.exe".into(),
            icon: Some("data:image/png;base64,AA==".into()),
            steam_app_id: Some(252_490),
        }])
    });

    assert_eq!(
        serde_json::to_value(found).unwrap(),
        json!({
            "running": [{
                "name": "Rust",
                "executableName": "RustClient.exe",
                "icon": "data:image/png;base64,AA==",
                "steamAppId": 252_490
            }],
            "steam": [],
            "errors": []
        })
    );
}

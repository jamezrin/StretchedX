use std::path::PathBuf;

use stretchedx_lib::{
    app::FoundGames,
    error::AppError,
    integrations::steam::SteamGame,
    process::{is_wine, program_in_wine},
    programs::{
        Program, icon_png, installed_steam_game, linux_games, listable_programs, program_name,
    },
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

fn decoded(png: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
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

    let icon = icon_png(2, 1, &blue_then_half_red, &[0; 8]).unwrap();

    assert_eq!(decoded(&icon), (2, 1, vec![0, 0, 255, 255, 255, 0, 0, 128]));
}

#[test]
fn an_old_icon_without_transparency_data_uses_its_mask() {
    let white_then_black = [255, 255, 255, 0, 0, 0, 0, 0];
    let second_pixel_is_see_through = [0, 0, 0, 0, 255, 255, 255, 0];

    let icon = icon_png(2, 1, &white_then_black, &second_pixel_is_see_through).unwrap();

    assert_eq!(decoded(&icon), (2, 1, vec![255, 255, 255, 255, 0, 0, 0, 0]));
}

#[test]
fn an_icon_whose_pixels_do_not_match_its_size_is_dropped() {
    assert_eq!(icon_png(2, 2, &[0; 4], &[0; 4]), None);
    assert_eq!(icon_png(0, 0, &[], &[]), None);
}

#[test]
fn a_steam_failure_does_not_hide_the_running_programs() {
    let program = Program {
        picked_path: None,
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
fn on_linux_games_are_found_by_their_steam_folder_or_through_wine() {
    let rust = steam_game(252_490, "Rust", "/home/player/Steam/steamapps/common/Rust");
    let games = |paths: &[&str]| {
        let paths = paths.iter().map(|path| (*path).to_owned());
        linux_games(paths, std::slice::from_ref(&rust))
            .into_iter()
            .map(|program| (program.name, program.executable_name, program.steam_app_id))
            .collect::<Vec<_>>()
    };
    let found = |name: &str, file: &str, id| (name.to_owned(), file.to_owned(), id);

    // Native, and in both ways that Proton writes the same place.
    for path in [
        "/home/player/Steam/steamapps/common/Rust/RustClient.exe",
        r"Z:\home\player\Steam\steamapps\common\Rust\RustClient.exe",
        r"S:\common\Rust\RustClient.exe",
    ] {
        assert_eq!(
            games(&[path]),
            [found("Rust", "RustClient.exe", Some(252_490))],
            "{path}"
        );
    }
    // From another launcher.
    assert_eq!(
        games(&[r"C:\Program Files\Diablo IV\Diablo IV.exe"]),
        [found("Diablo IV", "Diablo IV.exe", None)]
    );
    assert_eq!(
        games(&[
            "/usr/bin/bash",
            "/usr/lib/firefox/firefox",
            r"C:\windows\system32\services.exe",
            r"c:\windows\system32\steam.exe",
            r"C:\Program Files (x86)\Steam\steam.exe",
            "/home/player/Steam/steamapps/common/Rust/UnityCrashHandler64.exe",
        ]),
        []
    );
}

#[test]
fn a_program_in_wine_goes_by_its_own_name() {
    for wine in [
        "/opt/proton/files/bin/wine64-preloader",
        "/usr/lib/wine/x86_64-unix/wine",
        "/usr/bin/wine",
    ] {
        assert!(is_wine(wine), "{wine}");
    }
    assert!(!is_wine("/usr/bin/wineserver64"));
    assert!(!is_wine("/usr/bin/swine"));

    let named = |line: &[u8]| program_in_wine(line);
    assert_eq!(
        named(b"S:\\common\\Rust\\RustClient.exe\0-window\0").as_deref(),
        Some(r"S:\common\Rust\RustClient.exe")
    );
    assert_eq!(
        named(b"/usr/bin/wine\0Game.EXE\0").as_deref(),
        Some("Game.EXE")
    );
    assert_eq!(named(b"/usr/bin/wine\0--version\0"), None);
}

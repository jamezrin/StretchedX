use serde_json::json;
use std::{fs, path::Path};
use stretchedx_lib::integrations::launchers::{Launcher, windows::scan};

fn field(n: u8, data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![8 * n + 2];
    let mut len = data.len();
    while len >= 128 {
        bytes.push((len as u8) | 128);
        len >>= 7;
    }
    bytes.push(len as u8);
    bytes.extend(data);
    bytes
}
fn product(code: &str, dir: &Path, installed: u8) -> Vec<u8> {
    field(
        1,
        &[
            field(1, b"uid"),
            field(2, code.as_bytes()),
            field(3, &field(1, dir.to_str().unwrap().as_bytes())),
            field(4, &field(1, &[8, installed, 16, 1])),
        ]
        .concat(),
    )
}

#[test]
fn the_three_libraries_are_independent_and_only_installed_games_are_listed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let db = dir.join("product.db");
    let info = dir.join("goggame-42.info");
    fs::write(dir.join("Été.exe"), "").unwrap();
    let epic = json!({"AppName":"A","DisplayName":"Été","InstallLocation":dir,"LaunchExecutable":"Été.exe","CatalogNamespace":"ns","CatalogItemId":"item","bIsIncompleteInstall":false});
    for (name, key, value) in [
        ("valid", "a", json!(0)),
        ("dup", "a", json!(0)),
        ("dlc", "MainGameAppName", json!("Other")),
        ("broken", "bIsIncompleteInstall", json!(true)),
        ("unsafe", "LaunchExecutable", json!("../bad.exe")),
        ("gone", "InstallLocation", json!(dir.join("gone"))),
    ] {
        let mut game = epic.clone();
        game[key] = value;
        fs::write(dir.join(format!("{name}.item")), game.to_string()).unwrap();
    }
    fs::write(dir.join("bad.item"), "{").unwrap();
    fs::File::create(dir.join("big.item"))
        .unwrap()
        .set_len(10_000_000)
        .unwrap();
    let mut gog = json!({"gameId":"42","rootGameId":"42","name":"Galaxy","playTasks":[{"isPrimary":true,"type":"FileTask","path":"Été.exe","arguments":"--ignore"}]});
    fs::write(&info, gog.to_string()).unwrap();
    fs::write(
        &db,
        [
            product("pro", dir, 1),
            product("pro", dir, 1),
            product("agent", dir, 1),
            product("d3", dir, 0),
            product("wow", &dir.join("gone"), 1),
        ]
        .concat(),
    )
    .unwrap();
    let look = || {
        scan(
            dir,
            &[("42".into(), dir.into()), ("42".into(), dir.into())],
            &db,
        )
        .games
    };
    let games = look();
    assert_eq!(games.len(), 3);
    for game in &games {
        assert_eq!(
            game.program.as_deref(),
            (game.target.provider() != Launcher::BattleNet).then_some("Été.exe")
        );
    }
    let tasks = gog["playTasks"].as_array_mut().unwrap();
    tasks.push(tasks[0].clone());
    fs::write(&info, gog.to_string()).unwrap();
    assert!(
        look()
            .iter()
            .find(|g| g.target.provider() == Launcher::Gog)
            .unwrap()
            .program
            .is_none()
    );
    gog["rootGameId"] = json!("44");
    fs::write(&info, gog.to_string()).unwrap();
    fs::write(&db, [255]).unwrap();
    assert_eq!(look().len(), 1);
    fs::File::create(&db).unwrap().set_len(10_000_000).unwrap();
    fs::File::create(&info)
        .unwrap()
        .set_len(10_000_000)
        .unwrap();
    assert_eq!(look().len(), 1);
}

#[test]
fn an_id_in_two_folders_is_reported_instead_of_picking_one() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let other = dir.join("other");
    fs::create_dir(&other).unwrap();
    let db = dir.join("product.db");
    fs::write(
        &db,
        [product("pro", dir, 1), product("pro", &other, 1)].concat(),
    )
    .unwrap();
    let result = scan(dir, &[], &db);
    assert!(result.ambiguous);
    assert!(result.games.is_empty());
}

#[test]
fn launchable_addons_and_games_without_a_verified_program_are_selectable() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("Run.exe"), "").unwrap();
    for (app, path, tags) in [
        ("Extra", "/Run.exe", vec!["addons", "addons/launchable"]),
        ("Base", "missing.exe", vec![]),
        ("Dlc", "Run.exe", vec!["addons"]),
    ] {
        let item = json!({"AppName":app,"DisplayName":app,"MainGameAppName":"Base","AppCategories":tags,"InstallLocation":dir,"LaunchExecutable":path,"CatalogNamespace":"ns","CatalogItemId":"item","bIsIncompleteInstall":false});
        fs::write(dir.join(format!("{app}.item")), item.to_string()).unwrap();
    }
    let games = scan(dir, &[], &dir.join("absent")).games;
    assert_eq!(games.len(), 2);
    assert_eq!(games[0].name, "Base");
    assert!(games[0].program.is_none());
    assert_eq!(games[1].program.as_deref(), Some("Run.exe"));
}

#[test]
fn battle_net_uses_product_codes_for_the_additional_launch_ids() {
    use stretchedx_lib::integrations::launchers::Target;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let db = dir.join("product.db");
    for (code, key) in [
        ("auks", "AUKS"),
        ("odin", "ODIN"),
        ("viper", "VIPR"),
        ("zeus", "ZEUS"),
        ("fore", "FORE"),
        ("lazr", "LAZR"),
        ("anbs", "ANBS"),
        ("wlby", "WLBY"),
        ("rtro", "RTRO"),
    ] {
        fs::write(&db, product(code, dir, 1)).unwrap();
        let games = scan(dir, &[], &db).games;
        assert_eq!(
            games[0].target,
            Target::new(Launcher::BattleNet, key).unwrap()
        );
    }
    for code in ["dst2", "lazarus"] {
        fs::write(&db, product(code, dir, 1)).unwrap();
        assert!(scan(dir, &[], &db).games.is_empty());
    }
}

#![cfg(target_os = "linux")]
use rusqlite::Connection;
use serde_json::json;
use std::fs;
use stretchedx_lib::integrations::launchers::{Launcher, linux::scan};

#[test]
fn local_and_flatpak_libraries_keep_wine_case_and_never_repair_a_database() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let config = home.join("custom-config");
    let data = home.join("custom-data");
    let library = home.join("Été");
    fs::create_dir(&library).unwrap();
    fs::write(library.join("Foo.EXE"), "").unwrap();
    let legendary = config.join("heroic/legendaryConfig/legendary");
    let gog = home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic/gog_store");
    let lutris = data.join("lutris");
    let flat = home.join(".var/app/net.lutris.Lutris/data/lutris");
    for dir in [&legendary, &gog, &lutris, &flat] {
        fs::create_dir_all(dir).unwrap()
    }
    let game = json!({"app_name":"Q","title":"Été","install_path":library,"executable":"Foo.EXE","is_dlc":false});
    let mut epic = json!({"Q":game,"dlc":game,"gone":game,"bad":game,"imported":game});
    epic["dlc"]["is_dlc"] = json!(true);
    epic["gone"]["install_path"] = json!(home.join("missing"));
    epic["bad"]["executable"] = json!("../foo.exe");
    epic["imported"]["executable"] = json!("/Foo.EXE");
    epic["imported"]["needs_verification"] = json!(true);
    for id in ["dlc", "gone", "bad", "imported"] {
        epic[id]["app_name"] = json!(id)
    }
    let epic_path = legendary.join("installed.json");
    fs::write(&epic_path, epic.to_string()).unwrap();
    let record =
        json!({"appName":"123","install_path":library,"executable":library,"is_dlc":false});
    fs::write(gog.join("installed.json"),json!({"installed":[record,record,{},{"appName":"1234","is_dlc":true,"install_path":library}]}).to_string()).unwrap();
    fs::write(library.join("goggame-123.info"),json!({"name":"Été GOG","gameId":"123","playTasks":[{"isPrimary":true,"type":"FileTask","path":"Foo.EXE"}]}).to_string()).unwrap();
    let db = lutris.join("pga.db");
    let connection = Connection::open(&db).unwrap();
    connection.execute_batch("CREATE TABLE games(id INTEGER PRIMARY KEY,name TEXT,directory TEXT,executable TEXT,installed INTEGER);").unwrap();
    for (id, installed, path) in [
        (1, 1, library.clone()),
        (2, 0, library.clone()),
        (3, 1, home.join("missing")),
    ] {
        connection
            .execute(
                "INSERT INTO games VALUES (?1,'Foo',?2,NULL,?3)",
                rusqlite::params![id, path.to_str(), installed],
            )
            .unwrap();
    }
    connection
        .execute("INSERT INTO games VALUES (4,'Manual','',NULL,1)", [])
        .unwrap();
    fs::copy(&db, flat.join("pga.db")).unwrap();
    let before = fs::read(&db).unwrap();
    let look = || scan(home, &config, &data).games;
    let list = look();
    assert_eq!(list.len(), 7, "{list:?}");
    assert!(
        list.iter()
            .filter(|game| !matches!(
                game.target.provider(),
                Launcher::Lutris | Launcher::LutrisFlatpak
            ))
            .all(|game| game.program.as_deref() == Some("Foo.EXE"))
    );
    assert_eq!(
        list.iter()
            .filter(|g| g.name == "Manual" && g.program.is_none())
            .count(),
        2
    );
    assert_eq!(list, look());
    assert_eq!(fs::read(&db).unwrap(), before);
    assert_eq!(fs::read_dir(&lutris).unwrap().count(), 1);
    connection.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert!(
        !look()
            .iter()
            .any(|g| g.target.provider() == Launcher::Lutris)
    );
    connection.execute_batch("ROLLBACK").unwrap();
    let journal = lutris.join("pga.db-journal");
    fs::write(&journal, "leave this alone").unwrap();
    assert_eq!(look().len(), 5);
    assert_eq!(fs::read(&journal).unwrap(), b"leave this alone");
    assert_eq!(fs::read(&db).unwrap(), before);
    fs::write(&epic_path, "{").unwrap();
    fs::write(flat.join("pga.db"), "garbage").unwrap();
    assert_eq!(look().len(), 1);
    fs::File::create(&epic_path)
        .unwrap()
        .set_len(64 << 20)
        .unwrap();
    fs::File::create(flat.join("pga.db"))
        .unwrap()
        .set_len(256 << 20)
        .unwrap();
    assert_eq!(look().len(), 1);
}

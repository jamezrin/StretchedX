use super::*;
use rusqlite::{Connection, OpenFlags, limits::Limit};
use std::time::Duration;

pub fn standard() -> Library {
    let (Some(home), Some(config), Some(data)) =
        (dirs::home_dir(), dirs::config_dir(), dirs::data_dir())
    else {
        return Library::default();
    };
    scan(&home, &config, &data)
}

pub fn scan(home: &Path, config: &Path, data: &Path) -> Library {
    let sandbox = home.join(".var/app");
    let mut games = Vec::new();
    heroic(&config.join("heroic"), HeroicEpic, HeroicGog, &mut games);
    heroic(
        &sandbox.join("com.heroicgameslauncher.hgl/config/heroic"),
        HeroicEpicFlatpak,
        HeroicGogFlatpak,
        &mut games,
    );
    for (provider, path) in [
        (Lutris, data.join("lutris/pga.db")),
        (
            LutrisFlatpak,
            sandbox.join("net.lutris.Lutris/data/lutris/pga.db"),
        ),
    ] {
        if let Some(rows) = lutris(&path, provider) {
            games.extend(rows)
        }
    }
    unique(games)
}

fn heroic(root: &Path, epic: Launcher, gog: Launcher, games: &mut Vec<InstalledGame>) {
    if let Some(library) = json(
        &root.join("legendaryConfig/legendary/installed.json"),
        8 << 20,
    ) && let Some(entries) = library.as_object()
    {
        games.extend(entries.iter().take(4096).filter_map(|(id, record)| {
            if record["app_name"] != id.as_str() || incomplete(record) {
                return None;
            }
            let dir = Path::new(record["install_path"].as_str()?);
            if !directory(dir) {
                return None;
            }
            let file = verified(dir, record["executable"].as_str()?)?;
            candidate(
                Target::new(epic, id)?,
                record["title"].as_str()?,
                dir,
                watched(file),
            )
        }));
    }
    if let Some(library) = json(&root.join("gog_store/installed.json"), 8 << 20)
        && let Some(entries) = library["installed"].as_array()
    {
        games.extend(entries.iter().take(4096).filter_map(|record| {
            if incomplete(record) {
                return None;
            }
            let id = record["appName"].as_str()?;
            let target = Target::new(gog, id)?;
            let dir = Path::new(record["install_path"].as_str()?);
            if !directory(dir) {
                return None;
            }
            // Heroic often stores the directory itself as "executable".
            let (name, program) = if dir.join(format!("goggame-{id}.info")).try_exists().ok()? {
                gog_info(dir, id)?
            } else {
                let name = record["title"]
                    .as_str()
                    .or_else(|| dir.file_name()?.to_str())?;
                (
                    name.into(),
                    record["executable"]
                        .as_str()
                        .and_then(|path| verified(dir, path))
                        .and_then(watched),
                )
            };
            candidate(target, &name, dir, program)
        }));
    }
}

fn incomplete(record: &Value) -> bool {
    record["is_dlc"] == true
        || record["needs_verification"] == true
        || record["is_installed"] == false
}

fn watched(file: String) -> Option<String> {
    (!file.to_ascii_lowercase().ends_with(".exe")
        || crate::integrations::steam_program::is_game_program(&file))
    .then_some(file)
}

fn lutris(path: &Path, provider: Launcher) -> Option<Vec<InstalledGame>> {
    // Do not open a database needing recovery, or a WAL database where a reader
    // might create shared memory. Keep ordinary SQLite locking for live writers.
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 128 << 20 {
        return None;
    }
    for sidecar in ["db-wal", "db-shm", "db-journal"] {
        if path.with_extension(sidecar).try_exists().ok()? {
            return None;
        }
    }
    let mut header = [0; 20];
    fs::File::open(path).ok()?.read_exact(&mut header).ok()?;
    if &header[..16] != b"SQLite format 3\0" || header[18..] != [1, 1] {
        return None;
    }
    let mut db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .ok()?;
    db.busy_timeout(Duration::ZERO).ok()?;
    db.set_limit(Limit::SQLITE_LIMIT_LENGTH, 1 << 20).ok()?;
    let mut budget = 1000;
    db.progress_handler(
        1000,
        Some(move || {
            budget -= 1;
            budget <= 0
        }),
    )
    .ok()?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; BEGIN")
        .ok()?;
    let table: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_list
        WHERE schema='main' AND name='games' AND type='table')",
            [],
            |row| row.get(0),
        )
        .ok()?;
    if !table {
        return None;
    }
    let mut query = db
        .prepare("SELECT id,name,directory,executable FROM games WHERE installed=1 LIMIT 4096")
        .ok()?;
    let mut rows = query.query([]).ok()?;
    let mut games = Vec::new();
    while let Some(row) = rows.next().ok()? {
        let (Ok(id), Ok(name), Ok(folder)) = (
            row.get::<_, i64>(0),
            row.get::<_, String>(1),
            row.get::<_, String>(2),
        ) else {
            continue;
        };
        let dir = Path::new(&folder);
        if !directory(dir) {
            continue;
        }
        let Some(target) = Target::new(provider, &id.to_string()) else {
            continue;
        };
        let program = row
            .get::<_, String>(3)
            .ok()
            .and_then(|path| verified(dir, &path))
            .and_then(watched);
        if let Some(game) = candidate(target, &name, dir, program) {
            games.push(game)
        }
    }
    Some(games)
}

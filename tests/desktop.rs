use stretchedx_lib::system::desktop::{Shortcut, create_in};
use uuid::Uuid;

#[test]
fn shortcuts_never_replace_a_file_or_use_the_name_as_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let shortcut = Shortcut {
        profile: Uuid::new_v4(),
        preset: Uuid::new_v4(),
        name: "CON.txt / 雪 – \"50%\"\nExec=oops".into(),
    };
    let program = std::env::current_exe().unwrap();
    let first = create_in(dir.path(), &program, &shortcut).unwrap();
    assert_eq!(first.parent(), Some(dir.path()));
    assert!(
        !first
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("CON.")
    );
    std::fs::write(&first, "mine").unwrap();
    let next = create_in(dir.path(), &program, &shortcut).unwrap();
    assert_ne!(first, next);
    assert_eq!(std::fs::read_to_string(&first).unwrap(), "mine");
    assert!(create_in(&first, &program, &shortcut).is_err());
}

#[cfg(unix)]
#[test]
fn the_desktop_command_quotes_the_app_and_only_passes_ids() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let shortcut = Shortcut {
        profile: Uuid::new_v4(),
        preset: Uuid::new_v4(),
        name: "雪 – 50%\nExec=oops".into(),
    };
    let path = create_in(
        dir.path(),
        std::path::Path::new("/a b/%U\"$`\\sx"),
        &shortcut,
    )
    .unwrap();
    assert_ne!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o100,
        0
    );
    let entry = std::fs::read_to_string(path).unwrap();
    let commands: Vec<_> = entry.lines().filter(|l| l.starts_with("Exec=")).collect();
    assert_eq!(
        commands,
        [format!(
            r#"Exec="/a b/%%U\\"\\$\\`\\\\sx" --launch-preset {} {}"#,
            shortcut.profile, shortcut.preset
        )]
    );
    assert!(entry.contains("Name=雪 – 50%"));
}

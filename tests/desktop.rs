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

#[cfg(windows)]
#[test]
fn windows_reads_the_original_program_path_and_only_the_two_saved_ids() {
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize, IPersistFile, STGM_READ,
            },
            UI::Shell::{IShellLinkW, ShellLink},
        },
        core::{HSTRING, Interface},
    };
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("Stretched X 雪.exe");
    std::fs::write(&program, []).unwrap();
    let shortcut = Shortcut {
        profile: Uuid::new_v4(),
        preset: Uuid::new_v4(),
        name: "雪 – 50%".into(),
    };
    let path = create_in(folder.path(), &program, &shortcut).unwrap();
    let mut target = [0u16; 1024];
    let mut arguments = [0u16; 256];
    // SAFETY: both buffers outlive the calls, and all interfaces drop before COM shuts down.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.cast::<IPersistFile>()
                .unwrap()
                .Load(&HSTRING::from(path.as_os_str()), STGM_READ)
                .unwrap();
            link.GetPath(&mut target, std::ptr::null_mut(), 0).unwrap();
            link.GetArguments(&mut arguments).unwrap();
        }
        CoUninitialize();
    }
    let text =
        |buffer: &[u16]| String::from_utf16(buffer.split(|c| *c == 0).next().unwrap()).unwrap();
    // Shell Link expands short names such as RUNNER~1 in the Windows temp path.
    assert_eq!(
        std::fs::canonicalize(text(&target)).unwrap(),
        program.canonicalize().unwrap()
    );
    assert_eq!(
        text(&arguments),
        format!("--launch-preset {} {}", shortcut.profile, shortcut.preset)
    );
}

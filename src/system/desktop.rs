//! Native shortcuts carry only saved identities. The visible name is never a command.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub struct Shortcut {
    pub profile: Uuid,
    pub preset: Uuid,
    pub name: String,
}

pub fn create(program: &Path, shortcut: &Shortcut) -> io::Result<()> {
    let desktop = dirs::desktop_dir();
    #[cfg(target_os = "linux")]
    let desktop = desktop.or_else(|| {
        dirs::home_dir()
            .map(|home| home.join("Desktop"))
            .filter(|dir| dir.is_dir())
    });
    create_in(&desktop.ok_or(io::ErrorKind::NotFound)?, program, shortcut).map(drop)
}

fn filename(name: &str) -> String {
    let mut base = String::new();
    for c in name.chars() {
        if base.len() + c.len_utf8() > 220 {
            break;
        }
        base.push(if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
            '_'
        } else {
            c
        });
    }
    let base = base.trim_matches([' ', '.']);
    let stem = base
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if base.is_empty()
        || matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
        })
    {
        format!("_{base}")
    } else {
        base.to_owned()
    }
}

pub fn create_in(desktop: &Path, program: &Path, shortcut: &Shortcut) -> io::Result<PathBuf> {
    let base = filename(&shortcut.name);
    let args = format!("--launch-preset {} {}", shortcut.profile, shortcut.preset);
    #[cfg(windows)]
    let (extension, bytes) = ("lnk", shell_link(program, &args)?);
    #[cfg(not(windows))]
    let (extension, bytes) = ("desktop", desktop_entry(program, &args, &shortcut.name)?);
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o755);
    }
    for n in 1..=999 {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!(" ({n})")
        };
        let path = desktop.join(format!("{base}{suffix}.{extension}"));
        let mut file = match options.open(&path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            result => result?,
        };
        if let Err(error) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        return Ok(path);
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(not(windows))]
fn desktop_entry(program: &Path, args: &str, name: &str) -> io::Result<Vec<u8>> {
    let program = program
        .to_str()
        .filter(|s| !s.chars().any(char::is_control))
        .ok_or(io::ErrorKind::InvalidInput)?;
    // Exec quoting is decoded after desktop-entry string escaping. Percent is a field code.
    let mut quoted = String::new();
    for c in program.chars() {
        match c {
            '"' | '$' | '`' | '\\' => quoted.push('\\'),
            '%' => quoted.push('%'),
            _ => {}
        }
        quoted.push(c);
    }
    let program = quoted.replace('\\', r"\\");
    let name = name.replace(char::is_control, " ").replace('\\', r"\\");
    Ok(format!("[Desktop Entry]\nType=Application\nName={name}\nExec=\"{program}\" {args}\nTerminal=false\n").into_bytes())
}

#[cfg(windows)]
fn shell_link(program: &Path, args: &str) -> io::Result<Vec<u8>> {
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize, IPersistStream, STREAM_SEEK_END, STREAM_SEEK_SET,
            },
            UI::Shell::{IShellLinkW, SHCreateMemStream, ShellLink},
        },
        core::{HSTRING, Interface},
    };
    // SAFETY: all interfaces stay on this worker and drop before balancing CoInitializeEx.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| -> io::Result<Vec<u8>> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(program.as_os_str()))?;
            link.SetArguments(&HSTRING::from(args))?;
            // Serialise in memory so that the file is opened exclusively even on a shared desktop.
            let stream = SHCreateMemStream(None).ok_or(io::ErrorKind::OutOfMemory)?;
            link.cast::<IPersistStream>()?.Save(&stream, true)?;
            let mut size = 0;
            stream.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            let len = u32::try_from(size).map_err(io::Error::other)?;
            let mut bytes = vec![0; len as usize];
            let mut read = 0;
            stream
                .Read(bytes.as_mut_ptr().cast(), len, Some(&mut read))
                .ok()?;
            if read != len || read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            Ok(bytes)
        })();
        CoUninitialize();
        result
    }
}

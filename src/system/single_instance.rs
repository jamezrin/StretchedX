//! One running copy per data folder.
//!
//! A second copy would switch the same screen and overwrite the same recovery file.

use std::{
    fs::{self, File, TryLockError},
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use interprocess::local_socket::{ListenerOptions, Name, Stream, prelude::*};

/// How long to wait for a running copy that is still starting or ending.
const PATIENCE: Duration = Duration::from_secs(5);
const DONE: u8 = b'\n';
/// Far more than an activation token needs.
const LONGEST_REQUEST: u64 = 4096;

pub enum Claim {
    First(Listener),
    AlreadyRunning,
}

/// Holds the claim until it is dropped.
pub struct Listener {
    /// The system lets go of this lock when the app ends, however it ends.
    _lock: File,
    /// `None` when second starts cannot reach this one. Everything else still works then.
    requests: Option<interprocess::local_socket::Listener>,
}

/// Claims the data folder, or finds that another copy has it. That copy is asked to show its window
/// when `show` is set. `token` lets it come to the front on Wayland.
pub fn claim(data_directory: &Path, show: bool, token: Option<&str>) -> io::Result<Claim> {
    fs::create_dir_all(data_directory)?;
    let lock = File::create(data_directory.join("running.lock"))?;
    let name = meeting_place(data_directory)?;
    let give_up = Instant::now() + PATIENCE;
    loop {
        match lock.try_lock() {
            Ok(()) => {
                // Only a copy that crashed can have left this, because the lock is ours.
                #[cfg(unix)]
                let _ = fs::remove_file(data_directory.join(SOCKET));
                let requests = ListenerOptions::new()
                    .name(name)
                    .create_sync()
                    .inspect_err(|error| tracing::warn!(%error, "second starts cannot be heard"))
                    .ok();
                return Ok(Claim::First(Listener {
                    _lock: lock,
                    requests,
                }));
            }
            Err(TryLockError::WouldBlock) if !show => return Ok(Claim::AlreadyRunning),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(error),
        }
        match ask_to_show(name.clone(), token.unwrap_or_default().to_owned()) {
            Ok(()) => return Ok(Claim::AlreadyRunning),
            // It is not listening yet or not any more, so look again who holds the lock.
            Err(error) if error.kind() != io::ErrorKind::TimedOut && Instant::now() < give_up => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error),
        }
    }
}

/// Waits until a copy that is ending has let go of the data folder, or until patience runs out. An
/// update starts the new program while the old one still ends, and must not take it for a copy that
/// could show its window.
pub fn wait_for_ending_copy(data_directory: &Path) {
    let give_up = Instant::now() + PATIENCE * 2;
    while Instant::now() < give_up {
        let lock = File::open(data_directory.join("running.lock"));
        if !lock.is_ok_and(|lock| matches!(lock.try_lock(), Err(TryLockError::WouldBlock))) {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(unix)]
const SOCKET: &str = "running.sock";

/// A file in the data folder, where no other user can listen or connect.
#[cfg(unix)]
fn meeting_place(data_directory: &Path) -> io::Result<Name<'static>> {
    use interprocess::local_socket::GenericFilePath;
    data_directory
        .join(SOCKET)
        .to_fs_name::<GenericFilePath>()
        .map(Name::into_owned)
}

/// Every program can list pipes, so the folder's path, with the user's name in it, stays out of the
/// name. By default only this user and administrators can write to a pipe.
#[cfg(windows)]
fn meeting_place(data_directory: &Path) -> io::Result<Name<'static>> {
    use interprocess::local_socket::GenericNamespaced;
    let hash = data_directory
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("stretchedx-{hash:016x}")
        .to_ns_name::<GenericNamespaced>()
        .map(Name::into_owned)
}

fn ask_to_show(name: Name<'static>, token: String) -> io::Result<()> {
    let_running_copy_come_forward();
    // Pipes have no timeouts of their own on Windows, so the waiting happens here.
    let (answered, answer) = mpsc::channel();
    thread::spawn(move || {
        let ask = || {
            let mut stream = Stream::connect(name)?;
            stream.write_all(format!("{token}\n").as_bytes())?;
            // Leaving before the other side has read this would lose it.
            stream.read_exact(&mut [0])
        };
        let _ = answered.send(ask());
    });
    answer
        .recv_timeout(PATIENCE)
        .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
}

/// Windows lets only the program someone just started take the foreground, and lets it pass that on.
fn let_running_copy_come_forward() {
    #[cfg(windows)]
    // SAFETY: takes a process number, or this constant for any process.
    let _ = unsafe {
        windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
            windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
        )
    };
}

impl Listener {
    /// Calls `on_show` whenever another copy was started, for as long as the app runs.
    pub fn listen(self, on_show: impl Fn(Option<String>) + Send + Sync + 'static) {
        let on_show = Arc::new(on_show);
        thread::spawn(move || {
            // All of it moves in here, or the lock would be dropped when this function returns.
            let listener = self;
            for stream in listener
                .requests
                .iter()
                .flat_map(|requests| requests.incoming())
            {
                let on_show = Arc::clone(&on_show);
                // One that never says anything must not keep the next one waiting.
                thread::spawn(move || match stream.and_then(hear_out) {
                    Ok(token) => on_show((!token.is_empty()).then_some(token)),
                    Err(error) => tracing::warn!(%error, "could not hear out a second start"),
                });
            }
            // Without a way in there is nothing to do, but the lock still has to be held.
            loop {
                thread::park();
            }
        });
    }
}

fn hear_out(mut stream: Stream) -> io::Result<String> {
    // Not possible for pipes on Windows, where a silent caller only costs a waiting thread.
    let _ = stream.set_recv_timeout(Some(PATIENCE));
    let mut request = String::new();
    BufReader::new((&mut stream).take(LONGEST_REQUEST)).read_line(&mut request)?;
    let Some(token) = request.strip_suffix('\n') else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    stream.write_all(&[DONE])?;
    Ok(token.to_owned())
}

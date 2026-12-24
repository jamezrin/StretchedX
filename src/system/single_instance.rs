//! One running copy per data folder.
//!
//! A second copy would switch the same screen and overwrite the same recovery file.

use std::{
    fs::{self, File, TryLockError},
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use interprocess::local_socket::{GenericNamespaced, ListenerOptions, Name, Stream, prelude::*};

/// How long to wait for a running copy that is still starting or ending.
const PATIENCE: Duration = Duration::from_secs(5);
const DONE: u8 = b'\n';

pub enum Claim {
    First(Listener),
    AlreadyRunning,
}

/// Holds the claim until it is dropped.
pub struct Listener {
    /// The system lets go of this lock when the app ends, however it ends.
    _lock: File,
    requests: interprocess::local_socket::Listener,
}

/// Claims the data folder, or finds that another copy has it. That copy is asked to show its window
/// when `show` is set. `token` lets it come to the front on Wayland.
pub fn claim(data_directory: &Path, show: bool, token: Option<&str>) -> io::Result<Claim> {
    fs::create_dir_all(data_directory)?;
    let lock = File::create(data_directory.join("running.lock"))?;
    let name = format!("stretchedx-{:016x}", fnv1a(data_directory));
    let name = name.to_ns_name::<GenericNamespaced>()?.into_owned();
    let give_up = Instant::now() + PATIENCE;
    loop {
        match lock.try_lock() {
            Ok(()) => {
                let requests = ListenerOptions::new().name(name).create_sync()?;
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
    pub fn listen(self, on_show: impl Fn(Option<String>) + Send + 'static) {
        thread::spawn(move || {
            // All of it moves in here, or the lock would be dropped when this function returns.
            let listener = self;
            for stream in listener.requests.incoming() {
                let mut token = String::new();
                let heard = stream.and_then(|stream| {
                    let mut stream = BufReader::new(stream);
                    stream.read_line(&mut token)?;
                    stream.get_mut().write_all(&[DONE])
                });
                if let Err(error) = heard {
                    tracing::warn!(%error, "could not hear out a second start");
                }
                if token.ends_with('\n') {
                    let token = token.trim_end();
                    on_show((!token.is_empty()).then(|| token.to_owned()));
                }
            }
        });
    }
}

/// Keeps the folder's path, with the user's name in it, out of a name every program can list.
fn fnv1a(path: &Path) -> u64 {
    path.as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

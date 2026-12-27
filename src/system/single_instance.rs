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
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// How long to wait for a running copy that is still starting or ending.
const PATIENCE: Duration = Duration::from_secs(5);
const DONE: u8 = b'\n';
/// Far more than an activation token needs.
const LONGEST_REQUEST: u64 = 4096;

// A NUL cannot occur in an environment variable, including tokens sent by older clients.
const LAUNCH: &str = "\0SX1 ";
const RECEIVED: u8 = b'R';
const VALID_MS: i64 = 30_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchPreset {
    pub profile: Uuid,
    pub preset: Uuid,
    pub request: Uuid,
    pub expires: i64,
}

impl LaunchPreset {
    pub fn new(profile: Uuid, preset: Uuid) -> Self {
        Self {
            profile,
            preset,
            request: Uuid::new_v4(),
            expires: chrono::Utc::now().timestamp_millis() + VALID_MS,
        }
    }

    pub fn fresh(&self) -> bool {
        let now = chrono::Utc::now().timestamp_millis();
        self.expires > now
            && self.expires <= now + VALID_MS
            && !self.request.is_nil()
            && !self.profile.is_nil()
            && !self.preset.is_nil()
    }

    pub fn parse(args: &[std::ffi::OsString]) -> Result<Option<Self>, &'static str> {
        const INVALID: &str = "Invalid preset shortcut. Create it again from Display presets.";
        if !args.iter().any(|arg| arg == "--launch-preset") {
            return Ok(None);
        }
        let [flag, profile, preset] = args else {
            return Err(INVALID);
        };
        if flag != "--launch-preset" {
            return Err(INVALID);
        }
        let id = |arg: &std::ffi::OsString| {
            arg.to_str()
                .filter(|s| s.len() == 36)
                .and_then(|s| Uuid::parse_str(s).ok())
                .filter(|id| !id.is_nil())
                .ok_or(INVALID)
        };
        Ok(Some(Self::new(id(profile)?, id(preset)?)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activation {
    Show(Option<String>),
    Launch(LaunchPreset),
}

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
    let token = token.unwrap_or_default();
    if token.contains(['\0', '\n']) || token.len() >= LONGEST_REQUEST as usize {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    acquire(data_directory, show.then(|| (format!("{token}\n"), DONE)))
}

pub fn claim_launch(data_directory: &Path, launch: LaunchPreset) -> io::Result<Claim> {
    let json = serde_json::to_string(&launch)?;
    acquire(
        data_directory,
        Some((format!("{LAUNCH}{json}\n"), RECEIVED)),
    )
}

fn acquire(data_directory: &Path, request: Option<(String, u8)>) -> io::Result<Claim> {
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
            Err(TryLockError::WouldBlock) if request.is_none() => return Ok(Claim::AlreadyRunning),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(error),
        }
        let (message, expected) = request.as_ref().unwrap();
        match deliver(name.clone(), message.clone(), *expected) {
            Ok(()) => return Ok(Claim::AlreadyRunning),
            // It is not listening yet or not any more, so look again who holds the lock.
            Err((false, _)) if Instant::now() < give_up => {
                thread::sleep(Duration::from_millis(50));
            }
            Err((_, error)) => return Err(error),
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

/// Only connection failures are safe to retry. Once connected, even a lost reply may
/// mean that the first copy has already accepted the launch.
fn deliver(name: Name<'static>, message: String, expected: u8) -> Result<(), (bool, io::Error)> {
    let_running_copy_come_forward();
    let (answered, answer) = mpsc::channel();
    thread::spawn(move || {
        let result = Stream::connect(name)
            .map_err(|error| (false, error))
            .and_then(|stream| exchange(stream, &message, expected).map_err(|error| (true, error)));
        let _ = answered.send(result);
    });
    answer
        .recv_timeout(PATIENCE)
        .unwrap_or_else(|_| Err((true, io::ErrorKind::TimedOut.into())))
}

fn exchange(mut stream: Stream, message: &str, expected: u8) -> io::Result<()> {
    let mut reply = [0];
    stream.write_all(message.as_bytes())?;
    stream.read_exact(&mut reply)?;
    if reply[0] == expected {
        return Ok(());
    }
    let reason = if reply[0] == DONE {
        "The running version didn’t launch the game. Quit Stretched X and use the shortcut again."
    } else {
        "Stretched X couldn’t confirm delivery. Check the game before trying again."
    };
    Err(io::Error::other(reason))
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
    /// Calls `on_activation` whenever another copy was started, for as long as the app runs.
    pub fn listen_for_activation(self, on_activation: impl Fn(Activation) + Send + Sync + 'static) {
        let on_activation = Arc::new(on_activation);
        thread::spawn(move || {
            // All of it moves in here, or the lock would be dropped when this function returns.
            let listener = self;
            for stream in listener
                .requests
                .iter()
                .flat_map(|requests| requests.incoming())
            {
                let on_activation = Arc::clone(&on_activation);
                // One that never says anything must not keep the next one waiting.
                thread::spawn(move || match stream.and_then(hear_out) {
                    Ok(request) => on_activation(request),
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

fn hear_out(mut stream: Stream) -> io::Result<Activation> {
    // Not possible for pipes on Windows, where a silent caller only costs a waiting thread.
    let _ = stream.set_recv_timeout(Some(PATIENCE));
    let mut request = String::new();
    BufReader::new((&mut stream).take(LONGEST_REQUEST)).read_line(&mut request)?;
    let Some(token) = request.strip_suffix('\n') else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    if let Some(json) = token.strip_prefix(LAUNCH) {
        let launch: LaunchPreset = serde_json::from_str(json)?;
        if !launch.fresh() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // Receipt only. Startup and the final save can still refuse the request.
        stream.write_all(&[RECEIVED])?;
        Ok(Activation::Launch(launch))
    } else if token.contains('\0') {
        Err(io::ErrorKind::InvalidData.into())
    } else {
        stream.write_all(&[DONE])?;
        Ok(Activation::Show(
            (!token.is_empty()).then(|| token.to_owned()),
        ))
    }
}

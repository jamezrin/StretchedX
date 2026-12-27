//! New versions from the project's releases on GitHub.
//!
//! A release has a small file that names its version and its programs. That file is signed, and the
//! public key for it is part of this program, so nobody else can offer an update, whoever controls
//! the connection or the release page. Pre-releases have a file and a key of their own, which counts
//! only for those who asked for pre-releases. Nothing here runs unless someone asked for it.
//!
//! The new program is put next to the running one and takes its place when the app ends, because
//! until then the running one may be needed to restore the desktop.

mod exchange;
mod feed;

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::PathBuf,
    time::Duration,
};

use sha2::{Digest, Sha256};

use crate::error::AppError;

pub use exchange::{UPDATED, clean_up, finish, start_again};
pub use feed::{Change, ChangeKind, Notes, Program, Release};

const FEED: &str = "https://github.com/jamezrin/StretchedX/releases/latest/download/latest.json";
const KEY: &str = include_str!("public-key.txt");
/// The address of the newest release never leads to a pre-release, so those have to be listed.
const LIST: &str = "https://api.github.com/repos/jamezrin/StretchedX/releases?per_page=20";
const PRERELEASE_KEY: &str = include_str!("prerelease-public-key.txt");
/// Far more than the notes of a release or a list of releases need.
const LONGEST_ANSWER: u64 = 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(20);

/// When this program was built for a release, as a number that only grows. `None` for a program that
/// someone built, which is not one of the project's.
pub fn build() -> Option<u64> {
    option_env!("STRETCHEDX_BUILD")?.parse().ok()
}

/// The version that runs, and the build where there is one.
pub fn running_version() -> String {
    let version = env!("CARGO_PKG_VERSION");
    build().map_or_else(
        || version.into(),
        |build| format!("{version} (build {build})"),
    )
}

/// Which of a release's programs belongs here. `None` where none is built.
const fn platform() -> Option<&'static str> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("windows-x64")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x64")
    } else {
        None
    }
}

/// How far an update is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Update {
    /// Nobody asked yet, or there was no answer.
    #[default]
    Unknown,
    Looking,
    /// This is the newest version.
    None,
    Available(Release),
    Downloading(Release),
    /// The new version takes over when the app ends.
    Ready(Release),
}

impl Update {
    pub fn release(&self) -> Option<&Release> {
        match self {
            Self::Unknown | Self::Looking | Self::None => None,
            Self::Available(release) | Self::Downloading(release) | Self::Ready(release) => {
                Some(release)
            }
        }
    }
}

/// Looks for a new version of one program and puts it next to it. Both take a moment.
pub struct Updater {
    pub feed: String,
    /// The public key, in Base64.
    pub key: String,
    /// GitHub's list of releases, for pre-releases.
    pub list: String,
    pub prerelease_key: String,
    pub platform: &'static str,
    pub version: &'static str,
    pub build: Option<u64>,
    pub program: PathBuf,
}

impl Updater {
    /// The updater for the running program. A program that someone is working on is not replaced.
    pub fn for_this_program() -> Option<Self> {
        if cfg!(debug_assertions) {
            return None;
        }
        Some(Self {
            feed: FEED.into(),
            key: KEY.trim().into(),
            list: LIST.into(),
            prerelease_key: PRERELEASE_KEY.trim().into(),
            platform: platform()?,
            version: env!("CARGO_PKG_VERSION"),
            build: build(),
            program: std::env::current_exe().ok()?,
        })
    }

    /// The newest release, or also pre-release, if it is newer than this program.
    pub fn look(&self, prereleases: bool) -> Result<Option<Release>, AppError> {
        let released = self.read(&self.feed, false);
        if !prereleases {
            return released;
        }
        match (released, self.look_for_prerelease()) {
            (Ok(released), Ok(prerelease)) => Ok(feed::newest(released, prerelease)),
            // One of them is still better than nothing.
            (Ok(Some(found)), Err(error)) | (Err(error), Ok(Some(found))) => {
                tracing::warn!(code = error.code(), message = %error.message, "could not look for every update");
                Ok(Some(found))
            }
            (Err(error), _) | (_, Err(error)) => Err(error),
        }
    }

    fn look_for_prerelease(&self) -> Result<Option<Release>, AppError> {
        match feed::find_prerelease(&self.answer(&self.list)?)? {
            Some(file) => self.read(&file, true),
            None => Ok(None),
        }
    }

    fn read(&self, file: &str, prerelease: bool) -> Result<Option<Release>, AppError> {
        let key = if prerelease {
            &self.prerelease_key
        } else {
            &self.key
        };
        let running = feed::Running {
            version: self.version,
            build: self.build,
        };
        feed::read(&self.answer(file)?, key, self.platform, running, prerelease)
    }

    fn answer(&self, url: &str) -> Result<Vec<u8>, AppError> {
        let mut answer = Vec::new();
        self.get(url)?
            .take(LONGEST_ANSWER)
            .read_to_end(&mut answer)
            .map_err(interrupted)?;
        Ok(answer)
    }

    /// Downloads a release's program and makes it ready to take the place of the running one.
    pub fn download(&self, release: &Release) -> Result<(), AppError> {
        let partial = exchange::partial(&self.program);
        let done = self.fetch(release, &partial).and_then(|()| {
            fs::rename(&partial, exchange::ready(&self.program)).map_err(not_replaceable)
        });
        if done.is_err() {
            let _ = fs::remove_file(&partial);
        }
        done.map_err(|error| match error.code() {
            // The next build of a pre-release has the same address, so this one is gone.
            "update_damaged" | "update_not_published" if release.prerelease => {
                AppError::validation(
                    "update_replaced",
                    "The pre-release is not the one that was offered any more.",
                )
            }
            _ => error,
        })
    }

    fn fetch(&self, release: &Release, partial: &PathBuf) -> Result<(), AppError> {
        // First of all, so that nothing is downloaded that cannot be used.
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(partial)
            .map_err(not_replaceable)?;
        let mut body = self.get(&release.program.url)?.take(release.program.size);
        let digest = copy(&mut body, &mut file)?;
        if digest != release.program.sha256 {
            return Err(AppError::validation(
                "update_damaged",
                "The downloaded program is not the one that was released.",
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o755))
                .map_err(not_replaceable)?;
        }
        file.sync_all().map_err(not_written)
    }

    fn get(&self, url: &str) -> Result<impl Read + use<>, AppError> {
        let agent = ureq::Agent::config_builder()
            // The addresses are ours and secure. Only tests use others.
            .https_only(self.feed.starts_with("https:"))
            .timeout_connect(Some(PATIENCE))
            .timeout_recv_response(Some(PATIENCE))
            .timeout_per_read(Some(PATIENCE))
            // Says nothing about the person or the computer.
            .user_agent("StretchedX")
            .tls_config(tls())
            .build()
            .new_agent();
        match agent.get(url).call() {
            Ok(answer) => Ok(answer.into_body().into_reader()),
            Err(ureq::Error::StatusCode(404)) => Err(AppError::backend(
                "update_not_published",
                "There is no release to update to.",
                Some(404),
            )),
            Err(ureq::Error::StatusCode(status)) => Err(AppError::backend(
                "update_refused",
                "GitHub refused the request.",
                Some(status.into()),
            )),
            Err(error) => Err(unreachable(&error)),
        }
    }
}

/// Copies everything and returns its SHA-256 in hexadecimal.
fn copy(from: &mut impl Read, to: &mut File) -> Result<String, AppError> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let length = match from.read(&mut buffer) {
            Ok(0) => break,
            Ok(length) => length,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(interrupted(error)),
        };
        hash.update(&buffer[..length]);
        to.write_all(&buffer[..length]).map_err(not_written)?;
    }
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

#[cfg(windows)]
fn tls() -> ureq::tls::TlsConfig {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build()
}

#[cfg(not(windows))]
fn tls() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::default()
}

fn unreachable(error: &dyn std::error::Error) -> AppError {
    AppError::backend(
        "update_unreachable",
        format!("Could not reach the releases: {error}"),
        None,
    )
}

#[allow(clippy::needless_pass_by_value)]
fn interrupted(error: io::Error) -> AppError {
    unreachable(&error)
}

#[allow(clippy::needless_pass_by_value)]
fn not_written(error: io::Error) -> AppError {
    AppError::storage(
        "write_update_failed",
        format!("Could not write the new version: {error}"),
    )
}

#[allow(clippy::needless_pass_by_value)]
fn not_replaceable(error: io::Error) -> AppError {
    AppError::storage(
        "update_folder_closed",
        format!("Could not put the new version next to the program: {error}"),
    )
}

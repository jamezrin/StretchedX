//! Plasma saves even a single mode change. Keep the original and expected layouts together.
mod layout;

use async_trait::async_trait;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

use crate::{
    backend::{
        DisplayBackend,
        choice::{PERSISTENT_ID, SAVED_BY_ANOTHER},
    },
    domain::{BackendCapabilities, Display, DisplaySnapshot, GameProfile, SCHEMA_VERSION},
    error::AppError,
};
use layout::{Desktop, Layout};

pub fn unavailable() -> AppError {
    AppError::backend(
        "plasma_unavailable",
        "Plasma could not verify the monitor layout.",
        None,
    )
}

#[derive(Serialize, Deserialize)]
struct Saved {
    original: Layout,
    expected: Layout,
    #[serde(default)]
    intermediate: Vec<Layout>,
}

fn saved(snapshot: &DisplaySnapshot) -> Result<Saved, AppError> {
    if snapshot.backend_id != PERSISTENT_ID {
        return Err(AppError::validation(
            SAVED_BY_ANOTHER,
            "Another desktop saved this layout.",
        ));
    }
    snapshot.validate()?;
    serde_json::from_value(snapshot.payload.clone()).map_err(|_| unavailable())
}

pub struct Plasma {
    doctor: PathBuf,
    drm: PathBuf,
    limit: Duration,
}

impl Plasma {
    pub fn new(doctor: PathBuf, drm: PathBuf, limit: Duration) -> Self {
        Self { doctor, drm, limit }
    }

    pub fn session() -> Option<Self> {
        (on_kde()
            && std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
            && std::env::var("KDE_SESSION_VERSION").as_deref() == Ok("6")
            && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|s| !s.is_empty()))
        .then(|| {
            Self::new(
                "kscreen-doctor".into(),
                "/sys/class/drm".into(),
                Duration::from_secs(5),
            )
        })
    }

    async fn run(&self, args: &[String]) -> Result<Vec<u8>, AppError> {
        let call = async {
            let mut child = Command::new(&self.doctor)
                .args(args)
                .env("QT_QPA_PLATFORM", "wayland")
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .stdout(Stdio::piped())
                .kill_on_drop(true)
                .spawn()?;
            let mut bytes = Vec::new();
            const MAX: u64 = 4 * 1024 * 1024;
            child
                .stdout
                .take()
                .unwrap()
                .take(MAX)
                .read_to_end(&mut bytes)
                .await?;
            if bytes.len() as u64 == MAX || !child.wait().await?.success() {
                return Err(std::io::Error::other("KScreen command failed"));
            }
            Ok(bytes)
        };
        timeout(self.limit, call)
            .await
            .map_err(|_| unavailable())?
            .map_err(|_| unavailable())
    }

    async fn desktop(&self) -> Result<Desktop, AppError> {
        Desktop::read(&self.run(&["--json".into()]).await?, &self.drm)
    }

    async fn change(&self, now: &Desktop, target: &Layout) -> Result<(), AppError> {
        let args = now.arguments(target)?;
        if args.is_empty() {
            return Ok(());
        }
        self.run(&args).await?;
        if self.desktop().await?.layout != *target {
            return Err(unavailable());
        }
        Ok(())
    }

    async fn recover(&self, snapshot: &DisplaySnapshot, confirmed: bool) -> Result<(), AppError> {
        let saved = saved(snapshot)?;
        let now = self.desktop().await?;
        if now.layout == saved.original {
            return Ok(());
        }
        let target = now.restoration(
            &saved.original,
            saved.intermediate.iter().chain([&saved.expected]),
        )?;
        if now.layout != saved.expected && !saved.intermediate.contains(&now.layout) && !confirmed {
            return Err(AppError::validation(
                "desktop_repaired",
                "The monitor settings have changed since the game started.",
            ));
        }
        self.change(&now, &target).await
    }
}

#[async_trait]
impl DisplayBackend for Plasma {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        Ok(BackendCapabilities {
            game_resolution: true,
            output_resolution: true,
            refresh_rate: true,
            scaling_stretch: true,
            scaling_native: true,
            physical_switching: true,
            snapshot_restoration: true,
            signal_follows_game: true,
            follows_front: false,
            ..BackendCapabilities::none()
        })
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        Ok(self.desktop().await?.displays)
    }

    async fn snapshot(&self, profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        let desktop = self.desktop().await?;
        let expected = desktop.plan(profile)?;
        let payload = serde_json::to_value(Saved {
            original: desktop.layout,
            intermediate: Vec::new(),
            expected,
        })
        .map_err(|_| unavailable())?;
        Ok(DisplaySnapshot {
            schema_version: SCHEMA_VERSION,
            backend_id: PERSISTENT_ID.into(),
            captured_at: Utc::now(),
            payload,
            summary: "Plasma desktop".into(),
            driver_scaling: vec![],
            driver_vibrance: vec![],
            hdr: vec![],
            vrr: vec![],
            added_sizes: vec![],
        })
    }

    async fn apply(&self, profile: &GameProfile, before: &DisplaySnapshot) -> Result<(), AppError> {
        profile.validate(&self.capabilities().await?)?;
        let before = saved(before)?;
        let now = self.desktop().await?;
        if now.layout != before.original || now.plan(profile)? != before.expected {
            return Err(unavailable());
        }
        self.change(&now, &before.expected).await
    }

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        self.recover(snapshot, false).await
    }
    async fn restore_confirmed(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        self.recover(snapshot, true).await
    }
}

pub fn on_kde() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .any(|s| s.eq_ignore_ascii_case("KDE"))
}

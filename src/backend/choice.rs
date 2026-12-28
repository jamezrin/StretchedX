//! More than one way to give a game its size, and which one is in use.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use async_trait::async_trait;

use crate::{
    app::{BackendDescriptor, BackendKind},
    backend::DisplayBackend,
    domain::{BackendCapabilities, Display, DisplaySettings, DisplaySnapshot, GameProfile},
    error::AppError,
    settings::{AppSettings, Switching},
};

pub const PERSISTENT_ID: &str = "plasma-kscreen";

/// The answer of a backend to a desktop that another one saved.
pub const SAVED_BY_ANOTHER: &str = "wrong_snapshot_backend";

/// A backend, what it is called, and what it can do.
pub struct Way {
    backend: Arc<dyn DisplayBackend>,
    descriptor: BackendDescriptor,
    capabilities: BackendCapabilities,
}

impl Way {
    pub async fn new(
        backend: Arc<dyn DisplayBackend>,
        descriptor: BackendDescriptor,
    ) -> Result<Self, AppError> {
        Ok(Self {
            capabilities: backend.capabilities().await?,
            backend,
            descriptor,
        })
    }
}

/// The standard way, and another one that someone can choose. Every copy changes with the others.
#[derive(Clone)]
pub struct Choice(Arc<Ways>);

struct Ways {
    standard: Way,
    alternative: Option<Way>,
    uses_alternative: AtomicBool,
    recovery_only: Option<Arc<dyn DisplayBackend>>,
    #[cfg(target_os = "linux")]
    wrapper: std::sync::Mutex<Option<std::fs::File>>,
}

impl Choice {
    pub fn new(standard: Way, alternative: Option<Way>) -> Self {
        Self::with_recovery(standard, alternative, None)
    }

    pub fn with_recovery(
        standard: Way,
        alternative: Option<Way>,
        recovery_only: Option<Arc<dyn DisplayBackend>>,
    ) -> Self {
        Self(Arc::new(Ways {
            recovery_only,
            #[cfg(target_os = "linux")]
            wrapper: Default::default(),
            standard,
            alternative,
            uses_alternative: AtomicBool::new(false),
        }))
    }

    pub fn switching(&self) -> Option<Switching> {
        self.0.alternative.as_ref().map(|way| {
            if way.descriptor.kind == BackendKind::Plasma {
                Switching::Persistent
            } else {
                Switching::Temporary
            }
        })
    }

    pub fn wanted(&self, settings: &AppSettings) -> bool {
        self.switching()
            .is_some_and(|choice| choice.enabled(settings))
    }

    /// The Steam wrapper must know whether switching actually runs, including after a
    /// failed recovery. A process lock cannot outlive a crash and needs no display probe.
    pub fn select(&self, settings: &AppSettings, _path: &std::path::Path, blocked: bool) {
        let enabled = !blocked && self.wanted(settings);

        #[cfg(target_os = "linux")]
        if let Some(choice) = self.switching() {
            let mut held = self.0.wrapper.lock().unwrap();
            if !enabled {
                *held = None;
            } else if held.is_none() {
                *held = std::fs::File::options()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(choice.lock_path(_path))
                    .ok()
                    .filter(|file| file.try_lock().is_ok());
                if held.is_none() {
                    tracing::warn!("could not tell the Steam wrapper about monitor switching");
                    self.0.uses_alternative.store(false, Ordering::Release);
                    return;
                }
            }
        }
        self.0.uses_alternative.store(enabled, Ordering::Release);
    }

    fn persistent(&self) -> Result<&dyn DisplayBackend, AppError> {
        self.0
            .alternative
            .iter()
            .chain([&self.0.standard])
            .find(|way| way.descriptor.kind == BackendKind::Plasma)
            .map(|way| way.backend.as_ref())
            .or(self.0.recovery_only.as_deref())
            .ok_or_else(|| {
                AppError::recovery(
                    "plasma_unavailable",
                    "Return to Plasma to restore your desktop.",
                )
            })
    }

    fn now(&self) -> &Way {
        let ways = &*self.0;
        let alternative = ways.alternative.as_ref();
        alternative
            .filter(|_| ways.uses_alternative.load(Ordering::Acquire))
            .unwrap_or(&ways.standard)
    }

    pub fn descriptor(&self) -> &BackendDescriptor {
        &self.now().descriptor
    }

    pub fn can(&self) -> &BackendCapabilities {
        &self.now().capabilities
    }
}

#[async_trait]
impl DisplayBackend for Choice {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        Ok(self.can().clone())
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        self.now().backend.list_displays().await
    }

    async fn snapshot(&self, profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        self.now().backend.snapshot(profile).await
    }

    async fn apply(&self, profile: &GameProfile, before: &DisplaySnapshot) -> Result<(), AppError> {
        self.now().backend.apply(profile, before).await
    }

    async fn restore_confirmed(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        if snapshot.backend_id == PERSISTENT_ID {
            return self.persistent()?.restore_confirmed(snapshot).await;
        }
        self.restore(snapshot).await
    }

    /// Only what changed a desktop can put it back, whatever was chosen since.
    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        if snapshot.backend_id == PERSISTENT_ID {
            return self.persistent()?.restore(snapshot).await;
        }
        let standard = self.0.standard.backend.restore(snapshot).await;
        match (&self.0.alternative, standard) {
            (Some(alternative), Err(error)) if error.code() == SAVED_BY_ANOTHER => {
                alternative.backend.restore(snapshot).await
            }
            (_, standard) => standard,
        }
    }

    fn launch_options(&self, settings: &DisplaySettings) -> Result<String, AppError> {
        self.now().backend.launch_options(settings)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryIssue {
    Unavailable,
    Repaired,
}

pub fn deferred(error: &AppError) -> Option<RecoveryIssue> {
    match error.code() {
        "plasma_unavailable" => Some(RecoveryIssue::Unavailable),
        "desktop_repaired" => Some(RecoveryIssue::Repaired),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
impl Choice {
    pub async fn linux(standard: Way) -> Result<Self, AppError> {
        use super::{
            gnome::{GnomeBackend, SessionBus},
            plasma::Plasma,
        };
        if let Some(plasma) = Plasma::session() {
            let backend = Arc::new(plasma);
            if backend.list_displays().await.is_err() {
                // Keep a route for Restore desktop after the tool or monitor returns.
                return Ok(Self::with_recovery(standard, None, Some(backend)));
            }
            let way = Way::new(
                backend,
                BackendDescriptor {
                    kind: BackendKind::Plasma,
                    name: "Plasma display settings".into(),
                },
            )
            .await?;
            return Ok(Self::new(standard, Some(way)));
        }
        let alternative = if !super::plasma::on_kde() && SessionBus::is_there().await {
            Some(
                Way::new(
                    Arc::new(GnomeBackend::new(SessionBus)),
                    BackendDescriptor {
                        kind: BackendKind::Gnome,
                        name: "GNOME display settings".into(),
                    },
                )
                .await?,
            )
        } else {
            None
        };
        Ok(Self::new(standard, alternative))
    }
}

//! More than one way to give a game its size, and which one is in use.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use async_trait::async_trait;

use crate::{
    app::BackendDescriptor,
    backend::DisplayBackend,
    domain::{BackendCapabilities, Display, DisplaySettings, DisplaySnapshot, GameProfile},
    error::AppError,
};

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
}

impl Choice {
    pub fn new(standard: Way, alternative: Option<Way>) -> Self {
        Self(Arc::new(Ways {
            standard,
            alternative,
            uses_alternative: AtomicBool::new(false),
        }))
    }

    pub fn has_alternative(&self) -> bool {
        self.0.alternative.is_some()
    }

    /// Callers make sure that nothing is changed right now.
    pub fn use_alternative(&self, wanted: bool) {
        self.0.uses_alternative.store(wanted, Ordering::Release);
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

    /// Only what changed a desktop can put it back, whatever was chosen since.
    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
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

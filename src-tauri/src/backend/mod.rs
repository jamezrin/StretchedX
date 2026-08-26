use async_trait::async_trait;

use crate::{
    domain::{BackendCapabilities, Display, DisplaySnapshot, GameProfile},
    error::AppError,
};

pub mod gamescope;
pub mod windows;

/// Platform-neutral boundary for display discovery and reversible changes.
#[async_trait]
pub trait DisplayBackend: Send + Sync {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError>;

    async fn list_displays(&self) -> Result<Vec<Display>, AppError>;

    async fn snapshot(&self) -> Result<DisplaySnapshot, AppError>;

    async fn apply(&self, profile: &GameProfile) -> Result<(), AppError>;

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError>;
}

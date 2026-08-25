use std::time::Duration;

use async_trait::async_trait;
use tokio::{sync::mpsc, time};

use crate::{error::AppError, process::ProcessSnapshot};

pub const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(500);

#[async_trait]
pub trait ProcessSource: Send + Sync {
    async fn snapshot(&self) -> Result<ProcessSnapshot, AppError>;
}

/// Polling coordinator with a separately testable, wall-clock-free debouncer.
pub struct ProcessWatcher {
    poll_interval: Duration,
    emitted: Option<ProcessSnapshot>,
    candidate: Option<ProcessSnapshot>,
}

impl Default for ProcessWatcher {
    fn default() -> Self {
        Self::new(PROCESS_POLL_INTERVAL)
    }
}

impl ProcessWatcher {
    pub fn new(poll_interval: Duration) -> Self {
        Self {
            poll_interval,
            emitted: None,
            candidate: None,
        }
    }

    pub fn debouncer() -> Self {
        Self::default()
    }

    /// Observes one poll and returns a transition only after it occurs twice.
    pub fn observe(&mut self, snapshot: ProcessSnapshot) -> Option<ProcessSnapshot> {
        let snapshot = snapshot.normalized();

        if self.emitted.as_ref() == Some(&snapshot) {
            self.candidate = None;
            return None;
        }

        if self.candidate.as_ref() == Some(&snapshot) {
            self.candidate = None;
            self.emitted = Some(snapshot.clone());
            return Some(snapshot);
        }

        self.candidate = Some(snapshot);
        None
    }

    pub async fn poll_once<S: ProcessSource + ?Sized>(
        &mut self,
        source: &S,
    ) -> Result<Option<ProcessSnapshot>, AppError> {
        source
            .snapshot()
            .await
            .map(|snapshot| self.observe(snapshot))
    }

    pub async fn run<S: ProcessSource>(
        mut self,
        source: S,
        sender: mpsc::Sender<ProcessSnapshot>,
    ) -> Result<(), AppError> {
        let mut interval = time::interval(self.poll_interval);

        loop {
            interval.tick().await;
            if let Some(snapshot) = self.poll_once(&source).await?
                && sender.send(snapshot).await.is_err()
            {
                return Ok(());
            }
        }
    }
}

use std::collections::BTreeSet;

use async_trait::async_trait;

use crate::{
    error::AppError,
    process::{ExecutableCaseSensitivity, ProcessSnapshot},
};

#[async_trait]
pub trait ProcessSource: Send + Sync {
    async fn snapshot(&self) -> Result<ProcessSnapshot, AppError>;
}

/// Wall-clock-free debouncer over already narrowed process snapshots.
///
/// Callers must first drop unwatched processes with [`ProcessSnapshot::watching`]. Transitions are
/// keyed by which executables run, not by process ID, so a game that keeps spawning helpers with
/// its own name still settles.
#[derive(Default)]
pub struct ProcessWatcher {
    emitted: Option<BTreeSet<String>>,
    candidate: Option<BTreeSet<String>>,
}

impl ProcessWatcher {
    pub fn debouncer() -> Self {
        Self::default()
    }

    /// Observes one poll and returns a transition only after it occurs twice in a row.
    pub fn observe(&mut self, snapshot: ProcessSnapshot) -> Option<ProcessSnapshot> {
        let running = snapshot.running_executables(ExecutableCaseSensitivity::platform_default());

        if self.emitted.as_ref() == Some(&running) {
            self.candidate = None;
            return None;
        }

        if self.candidate.as_ref() == Some(&running) {
            self.candidate = None;
            self.emitted = Some(running);
            return Some(snapshot.normalized());
        }

        self.candidate = Some(running);
        None
    }
}

use std::{collections::BTreeSet, time::Duration};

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

    /// How long to wait before the next poll. `regular` is the wait while a game runs.
    ///
    /// Listing every program costs processor time, and most of the day no game runs. So the polls
    /// are rarer then, and the second look at a game that seems to have started comes sooner. A
    /// game that seems to have ended gets the regular wait, because some restart themselves.
    pub fn next_look(&self, regular: Duration) -> Duration {
        let none_running = self.emitted.as_ref().is_some_and(BTreeSet::is_empty);
        match &self.candidate {
            None if none_running => regular * 2,
            Some(seen)
                if !seen.is_empty() && self.emitted.as_ref().is_none_or(BTreeSet::is_empty) =>
            {
                regular / 2
            }
            _ => regular,
        }
    }
}

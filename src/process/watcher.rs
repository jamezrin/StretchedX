use std::{collections::BTreeSet, time::Duration};

use async_trait::async_trait;

use crate::{
    error::AppError,
    process::{ExecutableCaseSensitivity, InFront, ProcessSnapshot, normalize_executable_name},
};

#[async_trait]
pub trait ProcessSource: Send + Sync {
    async fn snapshot(&self) -> Result<ProcessSnapshot, AppError>;
}

/// What makes one poll differ from another.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    running: BTreeSet<String>,
    /// The name of the program in front, if it is one of those.
    front: Option<String>,
    front_displays: BTreeSet<String>,
    unclear: bool,
}

impl Seen {
    fn of(snapshot: &ProcessSnapshot) -> Self {
        let case_sensitivity = ExecutableCaseSensitivity::platform_default();
        let front = match snapshot.in_front {
            InFront::Process(pid) => {
                let mut processes = snapshot.processes.iter();
                processes
                    .find(|process| process.pid == pid)
                    .map(|process| normalize_executable_name(&process.executable, case_sensitivity))
            }
            _ => None,
        };
        Self {
            running: snapshot.running_executables(case_sensitivity),
            front_displays: snapshot.front_displays.clone(),
            unclear: snapshot.in_front == InFront::Unclear,
            front,
        }
    }
}

/// Wall-clock-free debouncer over already narrowed process snapshots.
///
/// Callers must first drop unwatched processes with [`ProcessSnapshot::watching`]. Transitions are
/// keyed by which executables run, which one is in front and on which monitor, not by process ID, so a
/// game that keeps spawning helpers with its own name still settles.
#[derive(Default)]
pub struct ProcessWatcher {
    emitted: Option<Seen>,
    candidate: Option<Seen>,
}

impl ProcessWatcher {
    pub fn debouncer() -> Self {
        Self::default()
    }

    /// Observes one poll and returns a transition only after it occurs twice in a row.
    pub fn observe(&mut self, snapshot: ProcessSnapshot) -> Option<ProcessSnapshot> {
        let seen = Seen::of(&snapshot);

        if self.emitted.as_ref() == Some(&seen) {
            self.candidate = None;
            return None;
        }

        if self.candidate.as_ref() == Some(&seen) {
            self.candidate = None;
            self.emitted = Some(seen);
            return Some(snapshot.normalized());
        }

        self.candidate = Some(seen);
        None
    }

    /// Whether the last poll saw what was reported last, so no transition is under way.
    pub fn is_settled(&self) -> bool {
        self.emitted.is_some() && self.candidate.is_none()
    }

    /// How long to wait before the next poll. `regular` is the wait while a game runs.
    ///
    /// Listing every program costs processor time, and most of the day no game runs. So the polls
    /// are rarer then, and the second look at a game that seems to have started comes sooner. A
    /// game that seems to have ended gets the regular wait, because some restart themselves. Someone
    /// who goes to another window is waiting for the screen, so that is confirmed sooner too.
    pub fn next_look(&self, regular: Duration) -> Duration {
        let emitted = self.emitted.as_ref().map(|seen| &seen.running);
        let none_running = emitted.is_some_and(BTreeSet::is_empty);
        match &self.candidate {
            None if none_running => regular * 2,
            Some(seen) if !seen.running.is_empty() && emitted.is_none_or(BTreeSet::is_empty) => {
                regular / 2
            }
            Some(seen) if emitted == Some(&seen.running) => regular / 2,
            _ => regular,
        }
    }
}

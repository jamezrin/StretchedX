mod system;
mod watcher;

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub use system::{SystemProcessSource, system_name};
pub use watcher::{ProcessSource, ProcessWatcher};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutableCaseSensitivity {
    Sensitive,
    Insensitive,
}

impl ExecutableCaseSensitivity {
    pub const fn platform_default() -> Self {
        if cfg!(target_os = "windows") {
            Self::Insensitive
        } else {
            Self::Sensitive
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInfo {
    pub pid: u32,
    pub executable: String,
}

impl ProcessInfo {
    pub fn new(pid: u32, executable: impl Into<String>) -> Self {
        Self {
            pid,
            executable: executable.into(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessSnapshot {
    pub processes: Vec<ProcessInfo>,
}

impl ProcessSnapshot {
    pub fn new(processes: Vec<ProcessInfo>) -> Self {
        Self { processes }.normalized()
    }

    pub fn empty() -> Self {
        Self::default()
    }

    pub fn normalized(mut self) -> Self {
        self.processes.sort_by(|left, right| {
            (left.pid, &left.executable).cmp(&(right.pid, &right.executable))
        });
        self.processes.dedup_by_key(|process| process.pid);
        self
    }

    /// Narrows the snapshot to the processes somebody asked about.
    pub fn watching(
        mut self,
        executable_names: impl IntoIterator<Item = impl AsRef<str>>,
        case_sensitivity: ExecutableCaseSensitivity,
    ) -> Self {
        let watched = self.matching_process_ids(executable_names, case_sensitivity);
        self.processes
            .retain(|process| watched.contains(&process.pid));
        self
    }

    /// The distinct executables that are running, regardless of how many processes each one has.
    pub fn running_executables(
        &self,
        case_sensitivity: ExecutableCaseSensitivity,
    ) -> BTreeSet<String> {
        self.processes
            .iter()
            .map(|process| normalize_executable_name(&process.executable, case_sensitivity))
            .collect()
    }

    pub fn matching_process_ids(
        &self,
        executable_names: impl IntoIterator<Item = impl AsRef<str>>,
        case_sensitivity: ExecutableCaseSensitivity,
    ) -> BTreeSet<u32> {
        let matchers: Vec<String> = executable_names
            .into_iter()
            .map(|name| normalize_executable_name(name.as_ref(), case_sensitivity))
            .collect();

        self.processes
            .iter()
            .filter(|process| {
                let observed = normalize_executable_name(&process.executable, case_sensitivity);
                matchers.iter().any(|matcher| matcher == &observed)
            })
            .map(|process| process.pid)
            .collect()
    }
}

pub fn executable_matches(
    observed: &str,
    configured: &str,
    case_sensitivity: ExecutableCaseSensitivity,
) -> bool {
    normalize_executable_name(observed, case_sensitivity)
        == normalize_executable_name(configured, case_sensitivity)
}

pub fn normalize_executable_name(
    executable: &str,
    case_sensitivity: ExecutableCaseSensitivity,
) -> String {
    let file_name = executable
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(executable)
        .trim();

    match case_sensitivity {
        ExecutableCaseSensitivity::Sensitive => file_name.to_owned(),
        ExecutableCaseSensitivity::Insensitive => file_name.to_lowercase(),
    }
}

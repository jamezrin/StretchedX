mod system;
mod watcher;

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

#[cfg(not(windows))]
pub(crate) use system::running_programs;
#[cfg(windows)]
pub(crate) use system::windows_processes;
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

/// Whose window is in front.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InFront {
    /// This desktop does not tell.
    #[default]
    NotTold,
    /// No program's for a moment, as while windows change places, someone picks one with Alt+Tab or
    /// takes a screenshot, or the screen is locked.
    Unclear,
    /// A program that nobody asked about.
    Other,
    Process(u32),
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessSnapshot {
    pub processes: Vec<ProcessInfo>,
    #[serde(default)]
    pub in_front: InFront,
    /// The monitors that show the window in front, by [`crate::domain::Display::id`]. More than one
    /// if they show the same picture, and none where that is not known.
    #[serde(default)]
    pub front_displays: BTreeSet<String>,
}

impl ProcessSnapshot {
    pub fn new(processes: Vec<ProcessInfo>) -> Self {
        Self {
            processes,
            ..Self::default()
        }
        .normalized()
    }

    pub fn with_in_front(mut self, in_front: InFront) -> Self {
        self.in_front = in_front;
        self
    }

    pub fn with_front_displays(mut self, displays: BTreeSet<String>) -> Self {
        self.front_displays = displays;
        self
    }

    /// Whether the window in front is on another monitor than this one. Not if that is unknown.
    pub fn front_is_away_from(&self, display_id: &str) -> bool {
        let mut shown_on = self.front_displays.iter();
        !self.front_displays.is_empty() && !shown_on.any(|id| id.eq_ignore_ascii_case(display_id))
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
        self.in_front = match self.in_front {
            InFront::NotTold => InFront::NotTold,
            // While none of them runs, none can come to the front or leave it.
            _ if watched.is_empty() => InFront::Other,
            InFront::Process(pid) if !watched.contains(&pid) => InFront::Other,
            in_front => in_front,
        };
        if watched.is_empty() || matches!(self.in_front, InFront::NotTold | InFront::Unclear) {
            self.front_displays.clear();
        }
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

/// Tools that take a picture of what is on the screen, so the screen has to stay as it is for them.
/// People can name others in the settings.
const SCREENSHOT_TOOLS: [&str; 15] = [
    // Those that come with Windows.
    "snippingtool.exe",
    "screenclippinghost.exe",
    "screensketch.exe",
    "gamebar.exe",
    // Those that come with a graphics driver.
    "nvidia overlay.exe",
    "nvidia share.exe",
    "sharex.exe",
    "greenshot.exe",
    "lightshot.exe",
    "flameshot.exe",
    "snipaste.exe",
    "picpick.exe",
    "snagitcapture.exe",
    "snagit32.exe",
    "gyazowin.exe",
];

/// Whether a window lies over the programs for a moment: a part of Windows such as the Alt+Tab
/// switcher, the taskbar or the Start menu, or a screenshot tool. Nobody has gone to another program
/// yet then, and the game is still there to see. `class` is the kind of window, as Windows names it.
pub fn is_passing_window(program: &str, class: &str) -> bool {
    match normalize_executable_name(program, ExecutableCaseSensitivity::Insensitive).as_str() {
        // The switcher has another name in every version of Windows, so what counts are the few
        // windows of this program that someone stays in: its folders and the desktop.
        "explorer.exe" => {
            !matches!(class, "CabinetWClass" | "ExploreWClass") && !is_desktop_window(class)
        }
        "startmenuexperiencehost.exe"
        | "searchhost.exe"
        | "searchapp.exe"
        | "searchui.exe"
        | "shellexperiencehost.exe"
        | "shellhost.exe" => true,
        name => SCREENSHOT_TOOLS.contains(&name),
    }
}

/// Whether this kind of window is the desktop itself, with the wallpaper and the icons.
pub fn is_desktop_window(class: &str) -> bool {
    matches!(class, "Progman" | "WorkerW")
}

/// Whether this file is what Wine runs Windows programs with.
pub fn is_wine(executable: &str) -> bool {
    let name = executable.rsplit('/').next().unwrap_or(executable);
    name.starts_with("wine") && !name.starts_with("wineserver")
}

/// The Windows program in the command line of one of Wine's processes.
pub fn program_in_wine(command_line: &[u8]) -> Option<String> {
    command_line
        .split(|byte| *byte == 0)
        // Until Wine has started, its own name comes first.
        .take(2)
        .map(String::from_utf8_lossy)
        .find(|argument| argument.to_lowercase().ends_with(".exe"))
        .map(|program| program.into_owned())
}

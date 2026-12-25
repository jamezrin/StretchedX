use async_trait::async_trait;

use super::{ProcessSnapshot, ProcessSource};
use crate::error::AppError;

/// The system's name and version, for a problem report.
#[cfg(windows)]
pub fn system_name() -> String {
    let version = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let read = |name: &str| {
        version
            .as_ref()
            .ok()
            .and_then(|key| key.get_value::<String, _>(name).ok())
            .unwrap_or_else(|| "unknown".into())
    };
    format!(
        "Windows {}, build {}",
        read("DisplayVersion"),
        read("CurrentBuildNumber")
    )
}

#[cfg(not(windows))]
pub fn system_name() -> String {
    sysinfo::System::long_os_version().unwrap_or_else(|| "an unknown system".into())
}

/// Lists the programs running on this computer.
///
/// This runs a few times a second next to games, so it asks only for file names. On Windows that
/// takes one call and opens none of the processes, which anti-cheat software watches for.
#[derive(Default)]
pub struct SystemProcessSource {
    #[cfg(not(windows))]
    system: std::sync::Arc<std::sync::Mutex<sysinfo::System>>,
}

#[async_trait]
impl ProcessSource for SystemProcessSource {
    async fn snapshot(&self) -> Result<ProcessSnapshot, AppError> {
        #[cfg(windows)]
        let list = list_processes;
        #[cfg(not(windows))]
        let list = {
            let system = std::sync::Arc::clone(&self.system);
            move || list_processes(&system)
        };

        tokio::task::spawn_blocking(list).await.map_err(|error| {
            AppError::backend(
                "process_source_task_failed",
                format!("The process watcher task failed: {error}"),
                None,
            )
        })?
    }
}

#[cfg(windows)]
fn list_processes() -> Result<ProcessSnapshot, AppError> {
    use std::mem::size_of;

    use windows::{
        Win32::{
            Foundation::ERROR_NO_MORE_FILES,
            System::Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
        },
        core::Owned,
    };

    let failed = |error: windows::core::Error| {
        AppError::backend(
            "process_list_failed",
            format!("Windows could not list the running programs: {error}"),
            Some(i64::from(error.code().0)),
        )
    };

    // Asked first, so that a program that starts in between is not in front without being listed.
    let in_front = in_front();
    // SAFETY: the call takes no pointers, and `Owned` closes the handle it returns.
    let snapshot =
        unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map(|handle| Owned::new(handle)) }
            .map_err(failed)?;
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut processes = Vec::new();
    // SAFETY: the snapshot stays open for the loop, and `entry` carries its own size.
    let mut read = unsafe { Process32FirstW(*snapshot, &mut entry) };
    while read.is_ok() {
        let name = &entry.szExeFile;
        let length = name
            .iter()
            .position(|character| *character == 0)
            .unwrap_or(name.len());
        processes.push(super::ProcessInfo::new(
            entry.th32ProcessID,
            String::from_utf16_lossy(&name[..length]),
        ));
        // SAFETY: as above.
        read = unsafe { Process32NextW(*snapshot, &mut entry) };
    }

    // A list that was cut short would look like a game that has just closed.
    match read {
        Err(error) if error.code() != ERROR_NO_MORE_FILES.to_hresult() => Err(failed(error)),
        _ => Ok(ProcessSnapshot::new(processes).with_in_front(in_front)),
    }
}

/// Whose window is in front. Like the list, this opens no process.
#[cfg(windows)]
fn in_front() -> super::InFront {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    let mut pid = 0;
    // SAFETY: `pid` outlives the call, which accepts a window that is gone or none at all.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&raw mut pid)) };
    match pid {
        0 => super::InFront::Unclear,
        pid => super::InFront::Process(pid),
    }
}

#[cfg(not(windows))]
fn list_processes(system: &std::sync::Mutex<sysinfo::System>) -> Result<ProcessSnapshot, AppError> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};

    let mut system = system.lock().map_err(|_| {
        AppError::backend(
            "process_source_lock_failed",
            "The process watcher state was poisoned.",
            None,
        )
    })?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .without_tasks()
            // A script that starts a game often becomes the game, under the same number.
            .with_exe(UpdateKind::Always),
    );
    let processes = system
        .processes()
        .iter()
        .map(|(pid, process)| {
            let executable = process.exe().map_or_else(
                || process.name().to_string_lossy().into_owned(),
                |path| path.to_string_lossy().into_owned(),
            );
            super::ProcessInfo::new(pid.as_u32(), windows_program(pid.as_u32(), executable))
        })
        .collect();
    Ok(ProcessSnapshot::new(processes))
}

/// Wine and Proton run every Windows program as the same file, and name the program itself in the
/// command line.
#[cfg(target_os = "linux")]
fn windows_program(pid: u32, executable: String) -> String {
    if !super::is_wine(&executable) {
        return executable;
    }
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .ok()
        .and_then(|line| super::program_in_wine(&line))
        .unwrap_or(executable)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn windows_program(_: u32, executable: String) -> String {
    executable
}

/// The programs that run now, with their paths where those can be read.
#[cfg(not(windows))]
pub fn running_programs() -> Result<ProcessSnapshot, AppError> {
    list_processes(&std::sync::Mutex::default())
}

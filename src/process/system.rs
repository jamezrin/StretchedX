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
    #[cfg(windows)]
    front: std::sync::Arc<std::sync::Mutex<Option<FrontWindow>>>,
    #[cfg(not(windows))]
    system: std::sync::Arc<std::sync::Mutex<sysinfo::System>>,
}

#[async_trait]
impl ProcessSource for SystemProcessSource {
    async fn snapshot(&self) -> Result<ProcessSnapshot, AppError> {
        #[cfg(windows)]
        let list = {
            let front = std::sync::Arc::clone(&self.front);
            move || list_processes(&front)
        };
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

/// The window that was in front at the last look, and the monitors that show it.
#[cfg(windows)]
struct FrontWindow {
    window: isize,
    monitor: isize,
    displays: std::collections::BTreeSet<String>,
}

#[cfg(windows)]
fn list_processes(
    front: &std::sync::Mutex<Option<FrontWindow>>,
) -> Result<ProcessSnapshot, AppError> {
    // Asked first, so that a program that starts in between is not in front without being listed.
    let (window, pid) = foreground();
    let processes = windows_processes()?;
    let (in_front, front_displays) = in_front(window, pid, &processes, front);
    Ok(ProcessSnapshot::new(processes)
        .with_in_front(in_front)
        .with_front_displays(front_displays))
}

#[cfg(windows)]
pub(crate) fn windows_processes() -> Result<Vec<super::ProcessInfo>, AppError> {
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
        _ => Ok(processes),
    }
}

/// The window in front and the process it belongs to, which is 0 if there is none.
#[cfg(windows)]
fn foreground() -> (windows::Win32::Foundation::HWND, u32) {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    let mut pid = 0;
    // SAFETY: the call takes nothing.
    let window = unsafe { GetForegroundWindow() };
    // SAFETY: `pid` outlives the call, which accepts a window that is gone or none at all.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut pid)) };
    (window, pid)
}

/// Whose window is in front, and on which monitors. Like the list, this opens no process.
#[cfg(windows)]
fn in_front(
    window: windows::Win32::Foundation::HWND,
    pid: u32,
    processes: &[super::ProcessInfo],
    last: &std::sync::Mutex<Option<FrontWindow>>,
) -> (super::InFront, std::collections::BTreeSet<String>) {
    let unclear = (super::InFront::Unclear, Default::default());
    if pid == 0 {
        return unclear;
    }
    let class = window_class(window);
    let program = processes.iter().find(|process| process.pid == pid);
    if program.is_some_and(|program| super::is_passing_window(&program.executable, &class)) {
        // The taskbar can come to the front only because someone minimised the window before it.
        // Then nothing is left to see of a game, so its monitor shows the desktop.
        return match where_last_was_minimised(last).filter(|_| is_taskbar(&class)) {
            Some(displays) => (super::InFront::Process(pid), displays),
            None => unclear,
        };
    }
    let displays = displays_of(window, &class, last);
    (super::InFront::Process(pid), displays)
}

#[cfg(windows)]
fn is_taskbar(class: &str) -> bool {
    matches!(class, "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// The monitors of the window that was in front before, if that is minimised now.
#[cfg(windows)]
fn where_last_was_minimised(
    last: &std::sync::Mutex<Option<FrontWindow>>,
) -> Option<std::collections::BTreeSet<String>> {
    use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::IsIconic};

    let last = last
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let seen = last.as_ref()?;
    // SAFETY: the call accepts a window that is gone.
    let minimised = unsafe { IsIconic(HWND(seen.window as *mut _)) }.as_bool();
    minimised.then(|| seen.displays.clone())
}

/// The monitors that show this window, or none if Windows does not say. Windows is only asked for
/// their names when the window or its monitor is another one than at the last look.
#[cfg(windows)]
fn displays_of(
    window: windows::Win32::Foundation::HWND,
    class: &str,
    last: &std::sync::Mutex<Option<FrontWindow>>,
) -> std::collections::BTreeSet<String> {
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint, MonitorFromWindow},
        UI::WindowsAndMessaging::GetCursorPos,
    };

    let mut last = last
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let window_id = window.0 as isize;
    let monitor = if super::is_desktop_window(class) {
        // One window lies behind everything on all monitors, so only the pointer can tell where it
        // was clicked. That counts once: afterwards the pointer may cross the game's monitor
        // without anyone going there.
        if let Some(seen) = last.as_ref().filter(|seen| seen.window == window_id) {
            return seen.displays.clone();
        }
        let mut pointer = POINT::default();
        // SAFETY: `pointer` outlives the call.
        if unsafe { GetCursorPos(&raw mut pointer) }.is_err() {
            return Default::default();
        }
        // SAFETY: the call takes no pointers.
        unsafe { MonitorFromPoint(pointer, MONITOR_DEFAULTTONEAREST) }
    } else {
        // SAFETY: the call accepts a window that is gone.
        unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) }
    };
    let monitor_id = monitor.0 as isize;
    if let Some(seen) = last
        .as_ref()
        .filter(|seen| (seen.window, seen.monitor) == (window_id, monitor_id))
    {
        return seen.displays.clone();
    }

    let displays = source_device_name(monitor)
        .and_then(|name| crate::backend::windows::displays_showing(&name).ok())
        .unwrap_or_default();
    // Windows may not answer while it switches a monitor, so then it is asked again.
    *last = (!displays.is_empty()).then(|| FrontWindow {
        window: window_id,
        monitor: monitor_id,
        displays: displays.clone(),
    });
    displays
}

/// What kind of window this is, as Windows names it.
#[cfg(windows)]
fn window_class(window: windows::Win32::Foundation::HWND) -> String {
    use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;

    // The longest name that Windows allows, and the zero after it.
    let mut name = [0; 257];
    // SAFETY: the call writes at most the length of `name`, and accepts a window that is gone.
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..usize::try_from(length).unwrap_or(0)])
}

/// What Windows calls the part of the desktop on this monitor.
#[cfg(windows)]
fn source_device_name(monitor: windows::Win32::Graphics::Gdi::HMONITOR) -> Option<String> {
    use std::mem::size_of;

    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFOEXW};

    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `info` outlives the call and says by its size that it has room for the name.
    let answered = unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast()) };
    let name = info.szDevice.split(|character| *character == 0).next()?;
    answered.as_bool().then(|| String::from_utf16_lossy(name))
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

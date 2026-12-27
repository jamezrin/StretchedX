use std::{
    collections::BTreeSet, ffi::c_void, mem::size_of, os::windows::ffi::OsStrExt, path::Path, ptr,
    sync::Arc,
};

use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND, LPARAM, TRUE},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Gdi::{
                BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, GetDIBits,
                GetObjectW, HBITMAP, HDC, ReleaseDC,
            },
        },
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
            },
            SystemInformation::GetSystemWindowsDirectoryW,
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
        UI::{
            Shell::{
                Common::COMDLG_FILTERSPEC, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST,
                FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FileOpenDialog, IFileOpenDialog, IShellItem,
                SHCreateItemFromParsingName, SHDefExtractIconW, SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::{
                EnumWindows, GW_OWNER, GWL_EXSTYLE, GetIconInfo, GetWindow, GetWindowLongPtrW,
                GetWindowTextLengthW, GetWindowThreadProcessId, HICON, ICONINFO, IsWindowVisible,
                WS_EX_TOOLWINDOW,
            },
        },
    },
    core::{BOOL, HSTRING, Owned, PCWSTR, PWSTR, w},
};

use super::{Picture, Program, find_picture_in, icon_png, listable_programs};
use crate::{
    domain::Game,
    error::AppError,
    integrations::steam::{SteamDiscovery, SteamGame},
};

/// Large enough to stay sharp in the list at 150% scaling.
const ICON_SIZE: u32 = 64;
/// The longest path Windows supports, including its terminator.
const MAX_PATH_UNITS: usize = 32_768;
/// The shell's name for the folder that lists every drive.
const THIS_PC: PCWSTR = w!("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}");
const PICKER_FAILED: &str = "program_picker_failed";

/// The programs that have a window open, starting with the one used last.
pub fn running(steam_games: &[SteamGame]) -> Result<Vec<Program>, AppError> {
    let mut process_ids = Vec::<u32>::new();
    // SAFETY: the callback only runs during this call, while `process_ids` is alive.
    unsafe { EnumWindows(Some(collect_owner), LPARAM(&raw mut process_ids as isize)) }.map_err(
        |error| backend_error("window_list_failed", "Could not list open programs", &error),
    )?;

    let own_executable = std::env::current_exe().unwrap_or_default();
    let paths = listable_programs(
        process_ids.into_iter().filter_map(executable_path),
        &windows_directory(),
        &own_executable.to_string_lossy(),
    );
    Ok(paths
        .iter()
        .map(|path| describe(path, steam_games))
        .collect())
}

/// Looks for a picture of the game. `running` are the processes that made Stretched X switch for it.
/// Each is asked for its path once, as every program in the list of [`running`] is.
pub fn find_picture(game: &Game, running: &BTreeSet<u32>) -> Option<Picture> {
    let running: Vec<String> = running
        .iter()
        .filter_map(|process_id| executable_path(*process_id))
        .collect();
    find_picture_in(
        game,
        &running,
        &SteamDiscovery::standard_roots(),
        |program| {
            // Steam writes some of its folders with the other kind of slashes.
            icon(&HSTRING::from(program.to_string_lossy().replace('/', "\\")))
        },
    )
}

/// Lets the user pick a program's file, starting in the folder of the Steam game with this number.
/// Returns `None` when they change their mind.
pub fn choose(
    owner: HWND,
    steam_app_id: Option<u32>,
) -> impl Future<Output = Result<Option<Program>, AppError>> + Send {
    // A window handle is not `Send`, but its value may be used from any thread.
    let owner = owner.0 as usize;
    async move {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        // The picker needs a thread whose COM mode nothing else has decided.
        std::thread::Builder::new()
            .name("program-picker".into())
            .spawn(move || {
                let steam_games = installed_steam_games();
                let start_folder = steam_games
                    .iter()
                    .find(|game| Some(game.app_id) == steam_app_id)
                    .map(|game| game.install_dir.as_path());
                let chosen = pick_file(HWND(owner as *mut c_void), start_folder)
                    .map(|path| {
                        path.map(|path| Program {
                            picked_path: Some(path.clone().into()),
                            ..describe(&path, &steam_games)
                        })
                    })
                    .map_err(|error| {
                        backend_error(PICKER_FAILED, "Could not open the file picker", &error)
                    });
                let _ = sender.send(chosen);
            })
            .map_err(|error| {
                AppError::backend(
                    PICKER_FAILED,
                    format!("Could not open the file picker: {error}"),
                    None,
                )
            })?;
        receiver.await.map_err(|_| {
            AppError::backend(PICKER_FAILED, "The file picker closed unexpectedly.", None)
        })?
    }
}

fn installed_steam_games() -> Vec<SteamGame> {
    SteamDiscovery::scan_standard().unwrap_or_else(|error| {
        tracing::warn!(%error, "could not match the chosen program to a Steam game");
        Vec::new()
    })
}

fn backend_error(code: &str, message: &str, error: &windows::core::Error) -> AppError {
    AppError::backend(
        code,
        format!("{message}: {}", error.message()),
        Some(i64::from(error.code().0)),
    )
}

unsafe extern "system" fn collect_owner(window: HWND, process_ids: LPARAM) -> BOOL {
    if is_program_window(window) {
        let mut process_id = 0;
        // SAFETY: `running` passes a live vector that nothing else touches during enumeration.
        unsafe {
            GetWindowThreadProcessId(window, Some(&raw mut process_id));
            let process_ids = &mut *(process_ids.0 as *mut Vec<u32>);
            if process_id != 0 && !process_ids.contains(&process_id) {
                process_ids.push(process_id);
            }
        }
    }
    TRUE
}

/// Whether this is a window the user would recognise, like those Alt+Tab offers.
fn is_program_window(window: HWND) -> bool {
    // SAFETY: these calls accept any window handle and fail for one that has closed.
    unsafe {
        if !IsWindowVisible(window).as_bool()
            || GetWindowTextLengthW(window) == 0
            || GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid())
            || GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
        {
            return false;
        }
        // Windows hides suspended apps and windows on other desktops by cloaking them.
        let mut cloaked = 0_u32;
        let known = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        known.is_err() || cloaked == 0
    }
}

fn executable_path(process_id: u32) -> Option<String> {
    let mut path = vec![0_u16; MAX_PATH_UNITS];
    let mut length = path.len() as u32;
    // SAFETY: the handle is closed when dropped, and `length` is the buffer's real size.
    unsafe {
        let process =
            Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id).ok()?);
        QueryFullProcessImageNameW(
            *process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &raw mut length,
        )
        .ok()?;
    }
    Some(String::from_utf16_lossy(&path[..length as usize]))
}

fn windows_directory() -> String {
    let mut directory = vec![0_u16; MAX_PATH_UNITS];
    // SAFETY: the call is told the buffer's real size.
    let length = unsafe { GetSystemWindowsDirectoryW(Some(&mut directory)) } as usize;
    String::from_utf16_lossy(directory.get(..length).unwrap_or_default())
}

fn describe(path: &str, steam_games: &[SteamGame]) -> Program {
    let file = HSTRING::from(path);
    let names = VersionNames::read(&file);
    Program {
        icon: icon(&file).map(Arc::new),
        ..Program::at(
            path,
            names.description.as_deref(),
            names.product.as_deref(),
            steam_games,
        )
    }
}

#[derive(Default)]
struct VersionNames {
    description: Option<String>,
    product: Option<String>,
}

impl VersionNames {
    fn read(file: &HSTRING) -> Self {
        // SAFETY: the block is as large as Windows asked for and aligned for its contents.
        let block = unsafe {
            let size = GetFileVersionInfoSizeW(file, None);
            if size == 0 {
                return Self::default();
            }
            let mut block = vec![0_u32; (size as usize).div_ceil(size_of::<u32>())];
            if GetFileVersionInfoW(file, None, size, block.as_mut_ptr().cast()).is_err() {
                return Self::default();
            }
            block
        };

        let translations = query_version(&block, r"\VarFileInfo\Translation");
        let (declared, _) = translations.as_chunks::<4>();
        let declared = declared.iter().map(|[low, high, page_low, page_high]| {
            (
                u16::from_le_bytes([*low, *high]),
                u16::from_le_bytes([*page_low, *page_high]),
            )
        });
        // Some programs do not declare the US English block they carry.
        let languages: Vec<_> = declared
            .chain([(0x0409, 0x04b0), (0x0409, 0x04e4)])
            .collect();
        let text = |field: &str| {
            languages.iter().find_map(|(language, code_page)| {
                let name = format!(r"\StringFileInfo\{language:04x}{code_page:04x}\{field}");
                let bytes = query_version(&block, &name);
                let units: Vec<u16> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|unit| u16::from_le_bytes(*unit))
                    .take_while(|unit| *unit != 0)
                    .collect();
                let value = String::from_utf16_lossy(&units);
                (!value.trim().is_empty()).then_some(value)
            })
        };
        Self {
            description: text("FileDescription"),
            product: text("ProductName"),
        }
    }
}

/// Reads one value of a version block as bytes. Empty when the block does not have it.
fn query_version(block: &[u32], name: &str) -> Vec<u8> {
    let is_text = name.starts_with(r"\StringFileInfo");
    let start = block.as_ptr().cast::<u8>();
    let block_size = size_of_val(block);
    let mut value = ptr::null_mut::<c_void>();
    let mut length = 0_u32;
    // SAFETY: Windows points `value` into `block`, which outlives the copy made here. The bounds
    // are checked because the block comes from a file this app does not control.
    unsafe {
        let found = VerQueryValueW(
            start.cast(),
            &HSTRING::from(name),
            &raw mut value,
            &raw mut length,
        );
        if !found.as_bool() || value.is_null() {
            return Vec::new();
        }
        let size = length as usize * if is_text { size_of::<u16>() } else { 1 };
        let offset = (value as usize).wrapping_sub(start as usize);
        if offset > block_size || size > block_size - offset {
            return Vec::new();
        }
        std::slice::from_raw_parts(start.add(offset), size).to_vec()
    }
}

fn icon(file: &HSTRING) -> Option<Vec<u8>> {
    let mut icon = HICON::default();
    // SAFETY: every handle Windows hands over here is owned by a guard that frees it once.
    unsafe {
        let extracted = SHDefExtractIconW(file, 0, 0, Some(&raw mut icon), None, ICON_SIZE);
        if extracted.is_err() || icon.is_invalid() {
            return None;
        }
        let icon = Owned::new(icon);
        let mut parts = ICONINFO::default();
        GetIconInfo(*icon, &raw mut parts).ok()?;
        let mask = Owned::new(parts.hbmMask);
        if parts.hbmColor.is_invalid() {
            return None;
        }
        let colour = Owned::new(parts.hbmColor);

        let mut size = BITMAP::default();
        GetObjectW(
            (*colour).into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut size).cast()),
        );
        let screen = ScreenContext::new();
        let colour = pixels(screen.0, *colour, size.bmWidth, size.bmHeight)?;
        let mask = pixels(screen.0, *mask, size.bmWidth, size.bmHeight)?;
        icon_png(size.bmWidth as u32, size.bmHeight as u32, &colour, &mask)
    }
}

struct ScreenContext(HDC);

impl ScreenContext {
    fn new() -> Self {
        // SAFETY: no window is needed to describe the screen; `Drop` releases the context.
        Self(unsafe { GetDC(None) })
    }
}

impl Drop for ScreenContext {
    fn drop(&mut self) {
        // SAFETY: this releases the context `new` acquired, on the same thread.
        unsafe { ReleaseDC(None, self.0) };
    }
}

/// Copies a bitmap as rows of BGRA pixels, from the top down.
fn pixels(context: HDC, bitmap: HBITMAP, width: i32, height: i32) -> Option<Vec<u8>> {
    // No icon is this large; refusing keeps a damaged file from asking for a huge buffer.
    if !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
        return None;
    }
    let mut pixels = vec![0_u8; width as usize * height as usize * 4];
    let mut format = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the buffer holds exactly the rows and 32-bit pixels requested above.
    let rows = unsafe {
        GetDIBits(
            context,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &raw mut format,
            DIB_RGB_COLORS,
        )
    };
    (rows == height).then_some(pixels)
}

struct ComApartment;

impl ComApartment {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: the calling thread is new, and `Drop` balances this call.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok()?;
        Ok(Self)
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        // SAFETY: this balances the successful call in `new`.
        unsafe { CoUninitialize() };
    }
}

fn pick_file(owner: HWND, start_folder: Option<&Path>) -> windows::core::Result<Option<String>> {
    let _apartment = ComApartment::new()?;
    let programs = [COMDLG_FILTERSPEC {
        pszName: w!("Programs"),
        pszSpec: w!("*.exe"),
    }];
    // SAFETY: COM is initialised on this thread, and every pointer outlives the call it is used in.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_FORCEFILESYSTEM
                | FOS_FILEMUSTEXIST
                | FOS_NOCHANGEDIR
                | FOS_DONTADDTORECENT,
        )?;
        dialog.SetTitle(w!("Choose the game's program"))?;
        dialog.SetFileTypes(&programs)?;
        // Without this, Windows starts in the app's working folder, which can be System32.
        if let Ok(this_pc) = SHCreateItemFromParsingName::<_, _, IShellItem>(THIS_PC, None) {
            dialog.SetDefaultFolder(&this_pc)?;
        }
        if let Some(folder) = start_folder.and_then(shell_folder) {
            dialog.SetFolder(&folder)?;
        }
        match dialog.Show(Some(owner)) {
            Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            shown => shown?,
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = String::from_utf16_lossy(name.as_wide());
        CoTaskMemFree(Some(name.0.cast()));
        Ok(Some(path))
    }
}

/// The folder as the picker needs it, or `None` when it no longer exists.
fn shell_folder(folder: &Path) -> Option<IShellItem> {
    let folder: Vec<u16> = folder
        .as_os_str()
        .encode_wide()
        .map(|unit| {
            if unit == u16::from(b'/') {
                u16::from(b'\\')
            } else {
                unit
            }
        })
        .chain([0])
        .collect();
    // SAFETY: the path is terminated and outlives the call.
    unsafe { SHCreateItemFromParsingName(PCWSTR(folder.as_ptr()), None) }.ok()
}

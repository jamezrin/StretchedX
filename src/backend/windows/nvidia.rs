//! NVIDIA's own scaling setting, color vibrance and custom sizes, through NVAPI.
//!
//! The declarations follow `nvapi.h` from <https://github.com/NVIDIA/nvapi> (MIT) for 64-bit
//! Windows. Which calls and flags work was tried on an RTX 5080 with driver 621.47: without
//! `SAVE_TO_PERSISTENCE` the driver answers "OK" and may keep the old setting. **Adding sizes has not
//! been tried on a card yet.** It follows NVIDIA's own `CustomTiming` sample.

use std::{
    ffi::{CString, c_char, c_void},
    mem::{size_of, transmute},
    ptr,
    thread::sleep,
    time::Duration,
};

use serde_json::Value;
use windows::{
    Win32::System::LibraryLoader::GetProcAddress,
    core::{s, w},
};

use super::{
    display_config::{Monitor, connected_monitor, connected_monitors, lists_size_soon},
    load_system_library,
};
use crate::{
    backend::{scaling::ScalingDriver, sizes::SizeDriver, vibrance::VibranceDriver},
    domain::{DisplayMode, GpuVendor, Resolution},
    error::AppError,
};

type Status = i32;
const OK: Status = 0;
/// There are no more custom sizes.
const END_ENUMERATION: Status = -7;
/// The screen is still being switched.
const DEVICE_BUSY: Status = -108;
const BUSY_ATTEMPTS: u32 = 10;
const BUSY_WAIT: Duration = Duration::from_millis(100);

const SAVE_TO_PERSISTENCE: u32 = 2;
/// "Full-screen", performed on the display. The picture is stretched just the same.
const BALANCED_FULL_SCREEN: i32 = 1;
/// "Full-screen", performed on the GPU.
const GPU_FULL_SCREEN: i32 = 2;
const NOT_NVIDIA: u32 = 1;
/// The signal that the driver itself would send for a size.
const TIMING_AUTO: i32 = 1;
/// `NV_FORMAT_A8R8G8B8`, the desktop's own.
const COLOR_FORMAT: i32 = 21;
const COLOR_DEPTH: u32 = 32;
/// More than anyone adds. Only there so that the loop ends.
const MAX_CUSTOM_SIZES: u32 = 1024;

#[repr(C)]
struct PathInfo {
    version: u32,
    source_id: u32,
    target_count: u32,
    targets: *mut TargetInfo,
    source_mode: *mut SourceMode,
    /// [`NOT_NVIDIA`] and reserved bits.
    flags: u32,
    os_adapter: *mut c_void,
}

#[repr(C)]
#[derive(Clone)]
struct TargetInfo {
    display_id: u32,
    details: *mut TargetDetails,
    target_id: u32,
}

#[repr(C)]
#[derive(Clone, Default)]
struct TargetDetails {
    version: u32,
    rotation: i32,
    scaling: i32,
    refresh_rate: u32,
    flags: u32,
    connector: i32,
    tv_format: i32,
    timing_override: i32,
    /// `NV_TIMING`, which goes back as it came.
    timing: Timing,
}

#[repr(C)]
#[derive(Clone, Default)]
struct SourceMode {
    /// Size, format, position and flags, which go back as they came.
    contents: [u32; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct DvcInfoEx {
    version: u32,
    current_level: i32,
    min_level: i32,
    max_level: i32,
    default_level: i32,
}

/// `NV_TIMING`: what goes over the cable.
type Timing = [u32; 24];

#[repr(C)]
struct TimingInput {
    version: u32,
    width: u32,
    height: u32,
    refresh_rate: f32,
    flags: [u32; 3],
    kind: i32,
}

/// A size for the desktop, and the signal that the monitor gets for it.
#[repr(C)]
#[derive(Clone, Default)]
struct CustomDisplay {
    version: u32,
    width: u32,
    height: u32,
    depth: u32,
    color_format: i32,
    /// Left, top, width and height, as shares of the picture.
    partition: [f32; 4],
    ratio: [f32; 2],
    timing: Timing,
    flags: u32,
}

const _: () = {
    assert!(size_of::<TimingInput>() == 0x20);
    assert!(size_of::<CustomDisplay>() == 0x90);
    assert!(size_of::<PathInfo>() == 0x30);
    assert!(size_of::<TargetInfo>() == 0x18);
    assert!(size_of::<TargetDetails>() == 0x80);
    assert!(size_of::<SourceMode>() == 0x20);
    assert!(size_of::<DvcInfoEx>() == 0x14);
};

const fn version<T>(number: u32) -> u32 {
    size_of::<T>() as u32 | (number << 16)
}

type QueryInterface = unsafe extern "C" fn(u32) -> *const c_void;
type Initialize = unsafe extern "C" fn() -> Status;
type GetDisplayId = unsafe extern "C" fn(*const c_char, *mut u32) -> Status;
type GetDisplayConfig = unsafe extern "C" fn(*mut u32, *mut PathInfo) -> Status;
type SetDisplayConfig = unsafe extern "C" fn(u32, *mut PathInfo, u32) -> Status;
type DisplayHandle = *mut c_void;
type GetDisplayHandle = unsafe extern "C" fn(*const c_char, *mut DisplayHandle) -> Status;
type GetDvcInfoEx = unsafe extern "C" fn(DisplayHandle, u32, *mut DvcInfoEx) -> Status;
type SetDvcLevelEx = unsafe extern "C" fn(DisplayHandle, u32, *mut DvcInfoEx) -> Status;

struct DvcFunctions {
    get_display_handle: GetDisplayHandle,
    get_dvc_info: GetDvcInfoEx,
    set_dvc_level: SetDvcLevelEx,
}

type GetTiming = unsafe extern "C" fn(u32, *mut TimingInput, *mut Timing) -> Status;
type EnumCustomDisplay = unsafe extern "C" fn(u32, u32, *mut CustomDisplay) -> Status;
type ChangeCustomDisplay = unsafe extern "C" fn(*mut u32, u32, *mut CustomDisplay) -> Status;
type SaveCustomDisplay = unsafe extern "C" fn(*mut u32, u32, u32, u32) -> Status;
type RevertCustomDisplay = unsafe extern "C" fn(*mut u32, u32) -> Status;

struct SizeFunctions {
    get_timing: GetTiming,
    enumerate: EnumCustomDisplay,
    try_out: ChangeCustomDisplay,
    save: SaveCustomDisplay,
    revert: RevertCustomDisplay,
    delete: ChangeCustomDisplay,
}

pub struct NvidiaDriver {
    get_display_id: GetDisplayId,
    get_display_config: GetDisplayConfig,
    set_display_config: SetDisplayConfig,
    dvc: Option<DvcFunctions>,
    sizes: Option<SizeFunctions>,
}

/// The whole display setup as the driver has it. The paths point into the other lists.
struct Config {
    paths: Vec<PathInfo>,
    targets: Vec<Vec<TargetInfo>>,
    details: Vec<Vec<TargetDetails>>,
    _sources: Vec<SourceMode>,
    _adapters: Vec<[u32; 2]>,
}

impl NvidiaDriver {
    /// `None` on a computer without an NVIDIA driver.
    pub fn load() -> Option<Self> {
        let library = load_system_library(w!("nvapi64.dll"))?;
        // SAFETY: the library stays loaded, and these are the signatures that NVIDIA declares for
        // the function and for each of the identifiers below.
        unsafe {
            let query = GetProcAddress(library, s!("nvapi_QueryInterface"))?;
            let query = transmute::<unsafe extern "system" fn() -> isize, QueryInterface>(query);
            let function = |id| Some(query(id)).filter(|function| !function.is_null());
            let initialize = transmute::<*const c_void, Initialize>(function(0x0150_e828)?);
            let status = initialize();
            if status != OK {
                tracing::info!(status, "NVIDIA's driver is there, but not in use");
                return None;
            }
            let dvc = (|| {
                Some(DvcFunctions {
                    get_display_handle: transmute::<*const c_void, GetDisplayHandle>(function(
                        0x35c2_9134,
                    )?),
                    get_dvc_info: transmute::<*const c_void, GetDvcInfoEx>(function(0x0e45_002d)?),
                    set_dvc_level: transmute::<*const c_void, SetDvcLevelEx>(function(
                        0x4a82_c2b1,
                    )?),
                })
            })();
            let sizes = (|| {
                Some(SizeFunctions {
                    get_timing: transmute::<*const c_void, GetTiming>(function(0x1751_67e9)?),
                    enumerate: transmute::<*const c_void, EnumCustomDisplay>(function(
                        0xa207_2d59,
                    )?),
                    try_out: transmute::<*const c_void, ChangeCustomDisplay>(function(
                        0x1f7d_b630,
                    )?),
                    save: transmute::<*const c_void, SaveCustomDisplay>(function(0x4988_2876)?),
                    revert: transmute::<*const c_void, RevertCustomDisplay>(function(0xcbbd_40f0)?),
                    delete: transmute::<*const c_void, ChangeCustomDisplay>(function(0x552e_5b9b)?),
                })
            })();
            Some(Self {
                get_display_id: transmute::<*const c_void, GetDisplayId>(function(0xae45_7190)?),
                get_display_config: transmute::<*const c_void, GetDisplayConfig>(function(
                    0x11ab_ccf8,
                )?),
                set_display_config: transmute::<*const c_void, SetDisplayConfig>(function(
                    0x5d8c_f8de,
                )?),
                dvc,
                sizes,
            })
        }
    }

    /// What the driver calls a monitor, or `None` when it is on another card.
    fn display_id(&self, monitor: &Monitor) -> Option<u32> {
        let name = CString::new(monitor.source_device_name.as_str()).ok()?;
        let mut id = 0;
        // SAFETY: the name ends with a zero and both pointers are valid during the call.
        let status = unsafe { (self.get_display_id)(name.as_ptr(), &mut id) };
        (status == OK).then_some(id)
    }

    fn config(&self) -> Result<Config, AppError> {
        let mut count = 0;
        // SAFETY: without a list the driver only counts the paths.
        retry("NvAPI_DISP_GetDisplayConfig", || unsafe {
            (self.get_display_config)(&mut count, ptr::null_mut())
        })?;
        let length = count as usize;
        let mut sources = vec![SourceMode::default(); length];
        let mut adapters = vec![[0_u32; 2]; length];
        let mut paths: Vec<PathInfo> = sources
            .iter_mut()
            .map(|source| PathInfo {
                version: version::<PathInfo>(2),
                source_id: 0,
                target_count: 0,
                targets: ptr::null_mut(),
                source_mode: source,
                flags: 0,
                os_adapter: ptr::null_mut(),
            })
            .collect();
        self.fill(&mut paths)?;

        let mut targets = Vec::with_capacity(length);
        let mut details = Vec::with_capacity(length);
        for (path, adapter) in paths.iter_mut().zip(&mut adapters) {
            let nvidia = path.flags & NOT_NVIDIA == 0;
            let empty = TargetDetails {
                version: version::<TargetDetails>(1),
                ..TargetDetails::default()
            };
            let mut own_details = vec![empty; path.target_count as usize];
            let mut own_targets: Vec<TargetInfo> = own_details
                .iter_mut()
                .map(|details| TargetInfo {
                    display_id: 0,
                    // Other cards have no details here.
                    details: if nvidia { details } else { ptr::null_mut() },
                    target_id: 0,
                })
                .collect();
            path.targets = own_targets.as_mut_ptr();
            if !nvidia {
                path.os_adapter = adapter.as_mut_ptr().cast();
            }
            targets.push(own_targets);
            details.push(own_details);
        }
        self.fill(&mut paths)?;
        Ok(Config {
            paths,
            targets,
            details,
            _sources: sources,
            _adapters: adapters,
        })
    }

    fn fill(&self, paths: &mut [PathInfo]) -> Result<(), AppError> {
        let expected = paths.len() as u32;
        let mut count = expected;
        // SAFETY: the list has `count` paths, and everything they point to is alive and as long as
        // the driver said.
        retry("NvAPI_DISP_GetDisplayConfig", || unsafe {
            count = expected;
            (self.get_display_config)(&mut count, paths.as_mut_ptr())
        })?;
        if count == expected {
            Ok(())
        } else {
            Err(failure(
                "NvAPI_DISP_GetDisplayConfig: monitors changed",
                None,
            ))
        }
    }

    fn set(&self, display_id: &str, scaling: i32) -> Result<(), AppError> {
        let monitor = connected_monitor(display_id)?;
        let id = self
            .display_id(&monitor)
            .ok_or_else(|| failure("the monitor is not on an NVIDIA card", None))?;
        let mut config = self.config()?;
        let details = config
            .details_of(id)
            .ok_or_else(|| failure("the driver does not list the monitor", None))?;
        if details.scaling == scaling {
            return Ok(());
        }
        details.scaling = scaling;
        // SAFETY: the setup came from the driver just now, and all it points to is alive.
        retry("NvAPI_DISP_SetDisplayConfig", || unsafe {
            (self.set_display_config)(
                config.paths.len() as u32,
                config.paths.as_mut_ptr(),
                SAVE_TO_PERSISTENCE,
            )
        })?;
        // It has been seen to say "OK" and change nothing.
        let now = self.config()?.details_of(id).map(|details| details.scaling);
        if now == Some(scaling) {
            Ok(())
        } else {
            Err(failure(
                &format!("asked for scaling {scaling}, but the driver shows {now:?}"),
                None,
            ))
        }
    }

    fn dvc(&self) -> Result<&DvcFunctions, AppError> {
        self.dvc
            .as_ref()
            .ok_or_else(|| vibrance_failure("color vibrance is not supported by this driver", None))
    }

    fn display_handle(dvc: &DvcFunctions, monitor: &Monitor) -> Option<DisplayHandle> {
        let name = CString::new(monitor.source_device_name.as_str()).ok()?;
        let mut handle = ptr::null_mut();
        // SAFETY: the name ends with a zero and both pointers are valid during the call.
        let status = unsafe { (dvc.get_display_handle)(name.as_ptr(), &mut handle) };
        (status == OK && !handle.is_null()).then_some(handle)
    }

    fn dvc_info(dvc: &DvcFunctions, handle: DisplayHandle) -> Result<DvcInfoEx, AppError> {
        let mut info = DvcInfoEx {
            version: version::<DvcInfoEx>(1),
            ..DvcInfoEx::default()
        };
        // SAFETY: `info` carries its version and stays alive during the call.
        retry_vibrance("NvAPI_GetDVCInfoEx", || unsafe {
            (dvc.get_dvc_info)(handle, 0, &mut info)
        })?;
        Ok(info)
    }

    fn set_dvc(
        &self,
        display_id: &str,
        choose: impl FnOnce(&DvcInfoEx) -> i32,
    ) -> Result<(), AppError> {
        let dvc = self.dvc()?;
        let monitor = connected_monitor(display_id)?;
        let handle = Self::display_handle(dvc, &monitor)
            .ok_or_else(|| vibrance_failure("the monitor is not on an NVIDIA card", None))?;
        let mut info = Self::dvc_info(dvc, handle)?;
        if info.max_level <= info.min_level {
            return Err(vibrance_failure(
                "the monitor does not accept color vibrance",
                None,
            ));
        }
        let wanted = choose(&info).clamp(info.min_level, info.max_level);
        if info.current_level == wanted {
            return Ok(());
        }
        info.current_level = wanted;
        // SAFETY: `info` came from the driver just now and is valid during the call.
        retry_vibrance("NvAPI_SetDVCLevelEx", || unsafe {
            (dvc.set_dvc_level)(handle, 0, &mut info)
        })?;
        let now = Self::dvc_info(dvc, handle)?.current_level;
        if now == wanted {
            Ok(())
        } else {
            Err(vibrance_failure(
                &format!("asked for vibrance {wanted}, but the driver shows {now}"),
                None,
            ))
        }
    }
}

impl SizeFunctions {
    fn all(&self, id: u32) -> Result<Vec<CustomDisplay>, AppError> {
        let mut found = Vec::new();
        for index in 0..MAX_CUSTOM_SIZES {
            let mut custom = CustomDisplay {
                version: version::<CustomDisplay>(1),
                ..CustomDisplay::default()
            };
            // SAFETY: `custom` carries its version and stays alive during the call.
            let status = unsafe { (self.enumerate)(id, index, &mut custom) };
            match status {
                OK => found.push(custom),
                END_ENUMERATION => break,
                status => return Err(size_failure("NvAPI_DISP_EnumCustomDisplay", Some(status))),
            }
        }
        Ok(found)
    }

    /// How the driver sends this signal to the monitor.
    fn timing(&self, id: u32, signal: DisplayMode) -> Result<Timing, AppError> {
        let Resolution { width, height } = signal.resolution;
        let mut input = TimingInput {
            version: version::<TimingInput>(1),
            width,
            height,
            refresh_rate: signal.refresh_rate_millihertz as f32 / 1000.,
            flags: [0; 3],
            kind: TIMING_AUTO,
        };
        let mut timing = Timing::default();
        // SAFETY: both are valid during the call, and `input` carries its version.
        retry_with(size_failure, "NvAPI_DISP_GetTiming", || unsafe {
            (self.get_timing)(id, &mut input, &mut timing)
        })?;
        if visible(&timing) == (width, height) {
            Ok(timing)
        } else {
            // The monitor may not understand another signal than its own.
            Err(size_failure(
                &format!(
                    "asked for a {width}x{height} signal, got {:?}",
                    visible(&timing)
                ),
                None,
            ))
        }
    }

    /// The driver only saves a size that is on the screen, so it is there for a moment.
    fn add(&self, id: u32, custom: &mut CustomDisplay) -> Result<(), AppError> {
        let mut ids = [id];
        // SAFETY: the list has one monitor, and `custom` carries its version.
        let tried = retry_with(size_failure, "NvAPI_DISP_TryCustomDisplay", || unsafe {
            (self.try_out)(ids.as_mut_ptr(), 1, custom)
        });
        let saved = tried.and_then(|()| {
            // SAFETY: the list has one monitor. The size is for this monitor on this output only.
            retry_with(size_failure, "NvAPI_DISP_SaveCustomDisplay", || unsafe {
                (self.save)(ids.as_mut_ptr(), 1, 1, 1)
            })
        });
        // SAFETY: the list has one monitor. Without a trial this does nothing.
        let reverted = retry_with(
            size_failure,
            "NvAPI_DISP_RevertCustomDisplayTrial",
            || unsafe { (self.revert)(ids.as_mut_ptr(), 1) },
        );
        saved.and(reverted)
    }
}

/// The part of a timing that shows the picture.
fn visible(timing: &Timing) -> (u32, u32) {
    // Both are 16-bit numbers, at bytes 0 and 12.
    (timing[0] & 0xffff, timing[3] & 0xffff)
}

impl Config {
    fn details_of(&mut self, display_id: u32) -> Option<&mut TargetDetails> {
        self.targets
            .iter()
            .zip(&mut self.details)
            .flat_map(|(targets, details)| targets.iter().zip(details))
            .find(|(target, _)| target.display_id == display_id && !target.details.is_null())
            .map(|(_, details)| details)
    }
}

impl ScalingDriver for NvidiaDriver {
    fn vendor(&self) -> GpuVendor {
        GpuVendor::Nvidia
    }

    fn settings(&self) -> Result<Vec<(String, Value)>, AppError> {
        let mut config = self.config()?;
        let monitors = connected_monitors()?.into_iter();
        Ok(monitors
            .filter_map(|monitor| {
                let details = config.details_of(self.display_id(&monitor)?)?;
                Some((monitor.id, Value::from(details.scaling)))
            })
            .collect())
    }

    fn fills_screen(&self, setting: &Value) -> bool {
        is_full_screen(setting)
    }

    fn fill_screen(&self, display_id: &str) -> Result<(), AppError> {
        self.set(display_id, GPU_FULL_SCREEN)
    }

    fn put_back(&self, display_id: &str, setting: &Value) -> Result<(), AppError> {
        let scaling = serde_json::from_value(setting.clone())
            .map_err(|error| failure(&format!("the saved setting is damaged: {error}"), None))?;
        self.set(display_id, scaling)
    }
}

fn is_full_screen(setting: &Value) -> bool {
    [BALANCED_FULL_SCREEN, GPU_FULL_SCREEN]
        .iter()
        .any(|full_screen| *setting == *full_screen)
}

impl VibranceDriver for NvidiaDriver {
    fn vendor(&self) -> GpuVendor {
        GpuVendor::Nvidia
    }

    fn settings(&self) -> Result<Vec<(String, Value)>, AppError> {
        let Some(dvc) = &self.dvc else {
            return Ok(Vec::new());
        };
        let mut settings = Vec::new();
        for monitor in connected_monitors()? {
            let Some(handle) = Self::display_handle(dvc, &monitor) else {
                continue;
            };
            let info = Self::dvc_info(dvc, handle)?;
            if info.max_level > info.min_level {
                settings.push((monitor.id, Value::from(info.current_level)));
            }
        }
        Ok(settings)
    }

    fn set_vibrance(&self, display_id: &str, percent: u8) -> Result<(), AppError> {
        self.set_dvc(display_id, |info| dvc_level_for_percent(info, percent))
    }

    fn put_back(&self, display_id: &str, setting: &Value) -> Result<(), AppError> {
        let level: i32 = serde_json::from_value(setting.clone()).map_err(|error| {
            vibrance_failure(&format!("the saved setting is damaged: {error}"), None)
        })?;
        self.set_dvc(display_id, |_| level)
    }
}

impl NvidiaDriver {
    fn sizes_of(&self, display_id: &str) -> Result<(&SizeFunctions, Monitor, u32), AppError> {
        let sizes = self
            .sizes
            .as_ref()
            .ok_or_else(|| size_failure("this driver cannot add sizes", None))?;
        let monitor = connected_monitor(display_id)?;
        let id = self
            .display_id(&monitor)
            .ok_or_else(|| size_failure("the monitor is not on an NVIDIA card", None))?;
        Ok((sizes, monitor, id))
    }
}

impl SizeDriver for NvidiaDriver {
    fn vendor(&self) -> GpuVendor {
        GpuVendor::Nvidia
    }

    fn monitors(&self) -> Result<Vec<String>, AppError> {
        if self.sizes.is_none() {
            return Ok(Vec::new());
        }
        let monitors = connected_monitors()?.into_iter();
        Ok(monitors
            .filter(|monitor| self.display_id(monitor).is_some())
            .map(|monitor| monitor.id)
            .collect())
    }

    fn has(&self, display_id: &str, size: Resolution) -> Result<bool, AppError> {
        let (sizes, _, id) = self.sizes_of(display_id)?;
        Ok(sizes.all(id)?.iter().any(|custom| custom.is(size)))
    }

    fn add(&self, display_id: &str, size: Resolution, signal: DisplayMode) -> Result<(), AppError> {
        let (sizes, monitor, id) = self.sizes_of(display_id)?;
        let mut custom = CustomDisplay {
            version: version::<CustomDisplay>(1),
            width: size.width,
            height: size.height,
            depth: COLOR_DEPTH,
            color_format: COLOR_FORMAT,
            partition: [0., 0., 1., 1.],
            ratio: [1., 1.],
            timing: sizes.timing(id, signal)?,
            flags: 0,
        };
        sizes.add(id, &mut custom)?;
        if lists_size_soon(&monitor, size) {
            Ok(())
        } else {
            Err(size_failure("Windows does not list the added size", None))
        }
    }

    fn remove(&self, display_id: &str, size: Resolution) -> Result<(), AppError> {
        let (sizes, _, id) = self.sizes_of(display_id)?;
        for mut custom in sizes.all(id)?.into_iter().filter(|custom| custom.is(size)) {
            let mut ids = [id];
            // SAFETY: the list has one monitor, and `custom` came from the driver just now.
            retry_with(size_failure, "NvAPI_DISP_DeleteCustomDisplay", || unsafe {
                (sizes.delete)(ids.as_mut_ptr(), 1, &mut custom)
            })?;
        }
        Ok(())
    }
}

impl CustomDisplay {
    fn is(&self, size: Resolution) -> bool {
        (self.width, self.height) == (size.width, size.height)
    }
}

/// Maps a `0..=100` vibrance percentage (`50` is neutral) to the driver's own range.
fn dvc_level_for_percent(info: &DvcInfoEx, percent: u8) -> i32 {
    let percent = i64::from(percent.min(100));
    let min = i64::from(info.min_level);
    let max = i64::from(info.max_level);
    let neutral = i64::from(info.default_level).clamp(min, max);
    let raw = if percent >= 50 {
        neutral + ((max - neutral) * (percent - 50) + 25) / 50
    } else {
        neutral - ((neutral - min) * (50 - percent) + 25) / 50
    };
    raw.clamp(min, max) as i32
}

/// Calls the driver again while the screen is still being switched.
fn retry(operation: &str, call: impl FnMut() -> Status) -> Result<(), AppError> {
    retry_with(failure, operation, call)
}

fn retry_vibrance(operation: &str, call: impl FnMut() -> Status) -> Result<(), AppError> {
    retry_with(vibrance_failure, operation, call)
}

fn retry_with(
    make_error: fn(&str, Option<Status>) -> AppError,
    operation: &str,
    mut call: impl FnMut() -> Status,
) -> Result<(), AppError> {
    let mut status = call();
    for _ in 1..BUSY_ATTEMPTS {
        if status != DEVICE_BUSY {
            break;
        }
        sleep(BUSY_WAIT);
        status = call();
    }
    if status == OK {
        Ok(())
    } else {
        Err(make_error(operation, Some(status)))
    }
}

fn failure(what: &str, status: Option<Status>) -> AppError {
    driver_error("nvidia_scaling_failed", what, status)
}

fn vibrance_failure(what: &str, status: Option<Status>) -> AppError {
    driver_error("nvidia_vibrance_failed", what, status)
}

fn size_failure(what: &str, status: Option<Status>) -> AppError {
    driver_error("nvidia_size_failed", what, status)
}

fn driver_error(error_code: &'static str, what: &str, status: Option<Status>) -> AppError {
    let code = status.map_or_else(String::new, |status| {
        format!(" failed with status {status}")
    });
    AppError::backend(
        error_code,
        format!("NVIDIA's driver: {what}{code}."),
        status.map(i64::from),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_screen_counts_on_the_display_and_on_the_gpu() {
        assert!(is_full_screen(&Value::from(1)) && is_full_screen(&Value::from(2)));
        // The driver's default, no scaling, aspect ratio, and a damaged setting.
        for other in [Value::from(0), Value::from(3), Value::from(5), Value::Null] {
            assert!(!is_full_screen(&other), "{other}");
        }
    }

    #[test]
    fn the_visible_part_of_a_timing_is_read_from_its_place() {
        let mut timing = Timing::default();
        // Beside each lies another 16-bit number: the border.
        timing[0] = 2560 | 7 << 16;
        timing[3] = 1440 | 9 << 16;
        assert_eq!(visible(&timing), (2560, 1440));
    }

    #[test]
    fn vibrance_percentages_map_cleanly_to_modern_and_legacy_dvc_ranges() {
        let modern = DvcInfoEx {
            version: 0,
            current_level: 50,
            min_level: 0,
            max_level: 100,
            default_level: 50,
        };
        assert_eq!(dvc_level_for_percent(&modern, 0), 0);
        assert_eq!(dvc_level_for_percent(&modern, 50), 50);
        assert_eq!(dvc_level_for_percent(&modern, 75), 75);
        assert_eq!(dvc_level_for_percent(&modern, 100), 100);

        let asymmetric = DvcInfoEx {
            version: 0,
            current_level: 0,
            min_level: 0,
            max_level: 63,
            default_level: 0,
        };
        assert_eq!(dvc_level_for_percent(&asymmetric, 0), 0);
        assert_eq!(dvc_level_for_percent(&asymmetric, 50), 0);
        assert_eq!(dvc_level_for_percent(&asymmetric, 100), 63);
    }
}

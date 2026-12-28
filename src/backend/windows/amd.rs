//! AMD's own scaling setting, FreeSync, color saturation and custom sizes, through ADLX. **Nobody has tried
//! this on an AMD card yet**, which is why the window calls it experimental.
//!
//! The declarations follow the C interface of <https://github.com/GPUOpen-LibrariesAndSDKs/ADLX>
//! (MIT). Each table lists the functions before the ones used here only by their number.

use std::{
    ffi::{CStr, c_char, c_void},
    mem::transmute,
    ops::Deref,
    ptr::{self, NonNull},
    sync::{Mutex, PoisonError},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use windows::{
    Win32::System::LibraryLoader::GetProcAddress,
    core::{s, w},
};

use super::{
    display_config::{connected_monitor, connected_monitors, lists_size_soon},
    load_system_library,
};
use crate::{
    backend::{scaling::ScalingDriver, sizes::SizeDriver, vibrance::VibranceDriver},
    domain::{DisplayMode, GpuVendor, Resolution},
    error::AppError,
};

type Status = i32;
/// "OK", "already enabled" and "already initialized".
const SUCCESSES: [Status; 3] = [0, 1, 2];
const FULL_PANEL: i32 = 1;
/// The timing is given number by number.
const MANUAL_TIMING: i32 = 4;

/// Skips functions of a table.
type Skip<const COUNT: usize> = [*const c_void; COUNT];
/// Gets another object from one.
type Get<T> = unsafe extern "system" fn(*mut T, *mut *mut AnyObject) -> Status;
type GetOf<T> =
    unsafe extern "system" fn(*mut T, *mut Object<Display>, *mut *mut AnyObject) -> Status;
type Read<T, V> = unsafe extern "system" fn(*mut T, *mut V) -> Status;
type Write<T, V> = unsafe extern "system" fn(*mut T, V) -> Status;
/// Some object, whose kind follows from the function that returned it.
type AnyObject = c_void;

/// An ADLX object: a pointer to its table of functions.
#[repr(C)]
struct Object<Table> {
    table: *const Table,
}

/// What every object but the system starts with.
#[repr(C)]
struct Counted {
    _acquire: *const c_void,
    release: unsafe extern "system" fn(*mut c_void) -> i32,
    _query_interface: *const c_void,
}

#[repr(C)]
struct System {
    _before: Skip<3>,
    displays_services: Get<Object<System>>,
}

#[repr(C)]
struct DisplayServices {
    _counted: Counted,
    _number_of_displays: Skip<1>,
    displays: Get<Object<DisplayServices>>,
    _between: Skip<4>,
    free_sync: GetOf<Object<DisplayServices>>,
    _virtual_super_resolution: Skip<1>,
    gpu_scaling: GetOf<Object<DisplayServices>>,
    scaling_mode: GetOf<Object<DisplayServices>>,
    _after_scaling: Skip<3>,
    custom_color: GetOf<Object<DisplayServices>>,
    _hdcp: Skip<1>,
    custom_resolution: GetOf<Object<DisplayServices>>,
}

#[repr(C)]
struct DisplayList {
    _counted: Counted,
    size: unsafe extern "system" fn(*mut Object<DisplayList>) -> u32,
    _between: Skip<7>,
    at: unsafe extern "system" fn(*mut Object<DisplayList>, u32, *mut *mut AnyObject) -> Status,
}

#[repr(C)]
struct Display {
    _counted: Counted,
    _between: Skip<3>,
    name: Read<Object<Display>, *const c_char>,
}

#[repr(C)]
struct FreeSync {
    _counted: Counted,
    is_supported: Read<Object<FreeSync>, u8>,
    is_enabled: Read<Object<FreeSync>, u8>,
    set_enabled: Write<Object<FreeSync>, u8>,
}

#[repr(C)]
struct GpuScaling {
    _counted: Counted,
    is_supported: Read<Object<GpuScaling>, u8>,
    is_enabled: Read<Object<GpuScaling>, u8>,
    set_enabled: Write<Object<GpuScaling>, u8>,
}

#[repr(C)]
struct ScalingMode {
    _counted: Counted,
    is_supported: Read<Object<ScalingMode>, u8>,
    mode: Read<Object<ScalingMode>, i32>,
    set_mode: Write<Object<ScalingMode>, i32>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct IntRange {
    min_value: i32,
    max_value: i32,
    step: i32,
}

#[repr(C)]
struct CustomColor {
    _counted: Counted,
    _hue: Skip<4>,
    is_saturation_supported: Read<Object<CustomColor>, u8>,
    saturation_range: Read<Object<CustomColor>, IntRange>,
    saturation: Read<Object<CustomColor>, i32>,
    set_saturation: Write<Object<CustomColor>, i32>,
}

#[repr(C)]
struct CustomResolution {
    _counted: Counted,
    is_supported: Read<Object<CustomResolution>, u8>,
    list: Get<Object<CustomResolution>>,
    current: Get<Object<CustomResolution>>,
    create: Write<Object<CustomResolution>, *mut Object<SizeEntry>>,
    delete: Write<Object<CustomResolution>, *mut Object<SizeEntry>>,
}

#[repr(C)]
struct SizeList {
    _counted: Counted,
    size: unsafe extern "system" fn(*mut Object<SizeList>) -> u32,
    _between: Skip<7>,
    at: unsafe extern "system" fn(*mut Object<SizeList>, u32, *mut *mut AnyObject) -> Status,
}

#[repr(C)]
struct SizeEntry {
    _counted: Counted,
    value: Read<Object<SizeEntry>, SizeValue>,
    set_value: Write<Object<SizeEntry>, SizeValue>,
}

/// `ADLX_CustomResolution`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct SizeValue {
    width: i32,
    height: i32,
    refresh_rate: i32,
    presentation: i32,
    timing_standard: i32,
    pixel_clock: i32,
    timing_flags: i32,
    total: [i32; 2],
    visible: [i32; 2],
    front_porch: [i32; 2],
    sync_width: [i32; 2],
    polarity: [i32; 2],
}

impl SizeValue {
    /// The same signal with a smaller picture in it, as AMD's own sample makes one. `None` when the
    /// picture does not fit in it.
    fn resized(self, size: Resolution) -> Option<Self> {
        let width = i32::try_from(size.width).ok()?;
        let height = i32::try_from(size.height).ok()?;
        (width <= self.visible[0] && height <= self.visible[1]).then_some(Self {
            width,
            height,
            timing_standard: MANUAL_TIMING,
            visible: [width, height],
            ..self
        })
    }

    fn is(&self, size: Resolution) -> bool {
        i64::from(self.width) == i64::from(size.width)
            && i64::from(self.height) == i64::from(size.height)
    }
}

/// An object that is released when it is no longer used.
struct Owned<Table>(NonNull<Object<Table>>);

impl<Table> Owned<Table> {
    fn as_ptr(&self) -> *mut Object<Table> {
        self.0.as_ptr()
    }

    /// Takes the object that `get` hands over.
    ///
    /// # Safety
    /// `get` must return an object whose table is `Table`, which begins with [`Counted`], and leave
    /// the caller to release it.
    unsafe fn from(
        operation: &str,
        get: impl FnOnce(*mut *mut AnyObject) -> Status,
    ) -> Result<Self, AppError> {
        // SAFETY: upheld by the caller.
        unsafe { Self::from_with(failure, operation, get) }
    }

    unsafe fn from_vibrance(
        operation: &str,
        get: impl FnOnce(*mut *mut AnyObject) -> Status,
    ) -> Result<Self, AppError> {
        // SAFETY: upheld by the caller.
        unsafe { Self::from_with(vibrance_failure, operation, get) }
    }

    unsafe fn from_with(
        make_error: fn(&str, Option<Status>) -> AppError,
        operation: &str,
        get: impl FnOnce(*mut *mut AnyObject) -> Status,
    ) -> Result<Self, AppError> {
        let mut object = ptr::null_mut();
        check_with(make_error, operation, get(&mut object))?;
        NonNull::new(object.cast())
            .map(Self)
            .ok_or_else(|| make_error(&format!("{operation} returned nothing"), None))
    }
}

impl<Table> Deref for Owned<Table> {
    type Target = Table;

    fn deref(&self) -> &Table {
        // SAFETY: an object keeps its table for as long as it lives.
        unsafe { &*self.0.as_ref().table }
    }
}

impl<Table> Drop for Owned<Table> {
    fn drop(&mut self) {
        // SAFETY: every owned object's table begins with these functions, and this is its only
        // release.
        unsafe {
            let table = self.0.as_ref().table.cast::<Counted>();
            ((*table).release)(self.0.as_ptr().cast());
        }
    }
}

/// How the driver scales for one monitor, as it is kept in the recovery file.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Setting {
    gpu_scaling: bool,
    /// Unknown where the driver only tells it while the graphics card does the scaling.
    mode: Option<i32>,
}

pub struct AmdDriver {
    /// One call at a time.
    system: Mutex<SystemPointer>,
}

struct SystemPointer(NonNull<Object<System>>);

// SAFETY: the system lives until ADLX is ended, which never happens here, and the mutex around it
// lets one thread at a time use it.
unsafe impl Send for SystemPointer {}

/// A monitor's switches in the driver.
struct Controls {
    gpu_scaling: Owned<GpuScaling>,
    mode: Owned<ScalingMode>,
}

/// A monitor's color saturation control in the driver.
struct ColorControls {
    color: Owned<CustomColor>,
}

impl AmdDriver {
    /// `None` on a computer without an AMD driver.
    pub fn load() -> Option<Self> {
        type FullVersion = unsafe extern "C" fn(*mut u64) -> Status;
        type Initialize = unsafe extern "C" fn(u64, *mut *mut Object<System>) -> Status;

        let library = load_system_library(w!("amdadlx64.dll"))?;
        let mut version = 0;
        let mut system = ptr::null_mut();
        // SAFETY: the library stays loaded, and these are the signatures that AMD declares for the
        // two names. Both pointers are valid during the calls.
        let status = unsafe {
            let full_version = GetProcAddress(library, s!("ADLXQueryFullVersion"))?;
            let initialize = GetProcAddress(library, s!("ADLXInitialize"))?;
            let full_version =
                transmute::<unsafe extern "system" fn() -> isize, FullVersion>(full_version);
            let initialize =
                transmute::<unsafe extern "system" fn() -> isize, Initialize>(initialize);
            // Everything used here is in the first version, so the driver's own one will do.
            match full_version(&mut version) {
                0 => initialize(version, &mut system),
                status => status,
            }
        };
        if !SUCCESSES.contains(&status) {
            tracing::info!(status, "AMD's driver is there, but not in use");
            return None;
        }
        Some(Self {
            system: Mutex::new(SystemPointer(NonNull::new(system)?)),
        })
    }

    /// Does something with the driver's monitors, which it only knows by name.
    fn with_displays<T>(
        &self,
        work: impl FnOnce(&Owned<DisplayServices>, Vec<(String, Owned<Display>)>) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let system = self.system.lock().unwrap_or_else(PoisonError::into_inner);
        let system = system.0.as_ptr();
        // SAFETY: the objects are alive, and each function returns what its name in ADLX says.
        let (services, displays) = unsafe {
            let services = Owned::<DisplayServices>::from("GetDisplaysServices", |object| {
                ((*(*system).table).displays_services)(system, object)
            })?;
            let list = Owned::<DisplayList>::from("GetDisplays", |object| {
                (services.displays)(services.as_ptr(), object)
            })?;
            let displays = (0..(list.size)(list.as_ptr()))
                .map(|index| {
                    let display = Owned::<Display>::from("At_DisplayList", |object| {
                        (list.at)(list.as_ptr(), index, object)
                    })?;
                    let mut name = ptr::null();
                    check("Name", (display.name)(display.as_ptr(), &mut name))?;
                    let name = if name.is_null() {
                        String::new()
                    } else {
                        CStr::from_ptr(name).to_string_lossy().trim().to_owned()
                    };
                    Ok((name, display))
                })
                .collect::<Result<Vec<_>, AppError>>()?;
            (services, displays)
        };
        work(&services, displays)
    }

    fn change(
        &self,
        display_id: &str,
        change: impl FnOnce(&Controls) -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        let monitor = connected_monitor(display_id)?;
        let names = names(&connected_monitors()?);
        self.with_displays(|services, displays| {
            let display = the_only(&monitor.name, &names, &displays)
                .ok_or_else(|| failure("cannot tell which monitor this is", None))?;
            change(&Controls::of(services, display)?)
        })
    }

    fn change_color(
        &self,
        display_id: &str,
        change: impl FnOnce(&ColorControls) -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        let monitor = connected_monitor(display_id)?;
        let names = names(&connected_monitors()?);
        self.with_displays(|services, displays| {
            let display = the_only(&monitor.name, &names, &displays)
                .ok_or_else(|| vibrance_failure("cannot tell which monitor this is", None))?;
            change(&ColorControls::of(services, display)?)
        })
    }
}

fn names(monitors: &[super::display_config::Monitor]) -> Vec<String> {
    monitors
        .iter()
        .map(|monitor| monitor.name.clone())
        .collect()
}

/// The driver's monitor with this name, unless there are two alike.
fn the_only<'a, T>(name: &str, connected: &[String], displays: &'a [(String, T)]) -> Option<&'a T> {
    let alike = connected.iter().filter(|other| other.trim() == name.trim());
    let mut found = displays.iter().filter(|(other, _)| other == name.trim());
    let (_, display) = found.next()?;
    (alike.count() == 1 && found.next().is_none()).then_some(display)
}

impl Controls {
    fn of(services: &Owned<DisplayServices>, display: &Owned<Display>) -> Result<Self, AppError> {
        // SAFETY: both objects are alive, and each function returns what its name in ADLX says.
        unsafe {
            Ok(Self {
                gpu_scaling: Owned::from("GetGPUScaling", |object| {
                    (services.gpu_scaling)(services.as_ptr(), display.as_ptr(), object)
                })?,
                mode: Owned::from("GetScalingMode", |object| {
                    (services.scaling_mode)(services.as_ptr(), display.as_ptr(), object)
                })?,
            })
        }
    }

    fn supported(&self) -> Result<bool, AppError> {
        // SAFETY: the object is alive.
        read("GPU scaling: IsSupported", |supported| unsafe {
            (self.gpu_scaling.is_supported)(self.gpu_scaling.as_ptr(), supported)
        })
        .map(|supported: u8| supported != 0)
    }

    fn setting(&self) -> Result<Setting, AppError> {
        // SAFETY: the objects are alive.
        let (enabled, has_mode) = unsafe {
            (
                read("GPU scaling: IsEnabled", |enabled: *mut u8| {
                    (self.gpu_scaling.is_enabled)(self.gpu_scaling.as_ptr(), enabled)
                })?,
                read("Scaling mode: IsSupported", |supported: *mut u8| {
                    (self.mode.is_supported)(self.mode.as_ptr(), supported)
                })?,
            )
        };
        let mode = if has_mode == 0 {
            None
        } else {
            // SAFETY: the object is alive.
            Some(read("GetMode", |mode| unsafe {
                (self.mode.mode)(self.mode.as_ptr(), mode)
            })?)
        };
        Ok(Setting {
            gpu_scaling: enabled != 0,
            mode,
        })
    }

    fn set_gpu_scaling(&self, on: bool) -> Result<(), AppError> {
        // SAFETY: the object is alive.
        let status =
            unsafe { (self.gpu_scaling.set_enabled)(self.gpu_scaling.as_ptr(), u8::from(on)) };
        check("GPU scaling: SetEnabled", status)
    }

    fn set_mode(&self, mode: i32) -> Result<(), AppError> {
        // SAFETY: the object is alive.
        check("SetMode", unsafe {
            (self.mode.set_mode)(self.mode.as_ptr(), mode)
        })
    }
}

/// A monitor's own sizes in the driver.
struct SizeControls(Owned<CustomResolution>);

impl SizeControls {
    fn of(services: &Owned<DisplayServices>, display: &Owned<Display>) -> Result<Self, AppError> {
        // SAFETY: both objects are alive, and `GetCustomResolution` returns an
        // `IADLXDisplayCustomResolution`.
        let sizes = unsafe {
            Owned::from_with(size_failure, "GetCustomResolution", |object| {
                (services.custom_resolution)(services.as_ptr(), display.as_ptr(), object)
            })?
        };
        Ok(Self(sizes))
    }

    fn supported(&self) -> Result<bool, AppError> {
        // SAFETY: the object is alive.
        read_with(
            size_failure,
            "Custom sizes: IsSupported",
            |supported| unsafe { (self.0.is_supported)(self.0.as_ptr(), supported) },
        )
        .map(|supported: u8| supported != 0)
    }

    fn value(entry: &Owned<SizeEntry>) -> Result<SizeValue, AppError> {
        // SAFETY: the object is alive.
        read_with(size_failure, "Custom size: GetValue", |value| unsafe {
            (entry.value)(entry.as_ptr(), value)
        })
    }

    fn all(&self, size: Resolution) -> Result<Vec<Owned<SizeEntry>>, AppError> {
        // SAFETY: the objects are alive, and each function returns what its name in ADLX says.
        let entries = unsafe {
            let list = Owned::<SizeList>::from_with(size_failure, "GetResolutionList", |object| {
                (self.0.list)(self.0.as_ptr(), object)
            })?;
            (0..(list.size)(list.as_ptr()))
                .map(|index| {
                    Owned::<SizeEntry>::from_with(
                        size_failure,
                        "At_DisplayResolutionList",
                        |object| (list.at)(list.as_ptr(), index, object),
                    )
                })
                .collect::<Result<Vec<_>, _>>()?
        };
        let mut found = Vec::new();
        for entry in entries {
            if Self::value(&entry)?.is(size) {
                found.push(entry);
            }
        }
        Ok(found)
    }

    fn add(&self, size: Resolution) -> Result<(), AppError> {
        // SAFETY: the object is alive, and the function returns an `IADLXDisplayResolution`.
        let entry = unsafe {
            Owned::<SizeEntry>::from_with(size_failure, "GetCurrentAppliedResolution", |object| {
                (self.0.current)(self.0.as_ptr(), object)
            })?
        };
        let value = Self::value(&entry)?
            .resized(size)
            .ok_or_else(|| size_failure("the size is larger than the signal", None))?;
        // SAFETY: both objects are alive.
        unsafe {
            check_with(
                size_failure,
                "Custom size: SetValue",
                (entry.set_value)(entry.as_ptr(), value),
            )?;
            check_with(
                size_failure,
                "CreateNewResolution",
                (self.0.create)(self.0.as_ptr(), entry.as_ptr()),
            )
        }
    }

    fn remove(&self, size: Resolution) -> Result<(), AppError> {
        for entry in self.all(size)? {
            // SAFETY: both objects are alive.
            let status = unsafe { (self.0.delete)(self.0.as_ptr(), entry.as_ptr()) };
            check_with(size_failure, "DeleteResolution", status)?;
        }
        Ok(())
    }
}

impl ColorControls {
    fn of(services: &Owned<DisplayServices>, display: &Owned<Display>) -> Result<Self, AppError> {
        // SAFETY: both objects are alive, and `GetCustomColor` returns an `IADLXDisplayCustomColor`.
        unsafe {
            Ok(Self {
                color: Owned::from_vibrance("GetCustomColor", |object| {
                    (services.custom_color)(services.as_ptr(), display.as_ptr(), object)
                })?,
            })
        }
    }

    fn supported(&self) -> Result<bool, AppError> {
        // SAFETY: the object is alive.
        read_vibrance("IsSaturationSupported", |supported| unsafe {
            (self.color.is_saturation_supported)(self.color.as_ptr(), supported)
        })
        .map(|supported: u8| supported != 0)
    }

    fn range(&self) -> Result<IntRange, AppError> {
        // SAFETY: the object is alive.
        read_vibrance("GetSaturationRange", |range| unsafe {
            (self.color.saturation_range)(self.color.as_ptr(), range)
        })
    }

    fn saturation(&self) -> Result<i32, AppError> {
        // SAFETY: the object is alive.
        read_vibrance("GetSaturation", |value| unsafe {
            (self.color.saturation)(self.color.as_ptr(), value)
        })
    }

    fn set_saturation(&self, value: i32) -> Result<(), AppError> {
        // SAFETY: the object is alive.
        check_vibrance("SetSaturation", unsafe {
            (self.color.set_saturation)(self.color.as_ptr(), value)
        })
    }
}

impl AmdDriver {
    fn with_free_sync<T>(
        &self,
        id: &str,
        work: impl FnOnce(&Owned<FreeSync>) -> Result<T, AppError>,
    ) -> Result<Option<T>, AppError> {
        let monitors = connected_monitors()?;
        let Some(monitor) = monitors.iter().find(|monitor| monitor.id == id) else {
            return Ok(None);
        };
        if monitor.name.trim().is_empty() {
            return Ok(None);
        }
        self.with_displays(|services, displays| {
            let Some(display) = the_only(&monitor.name, &names(&monitors), &displays) else {
                return Ok(None);
            };
            // SAFETY: the live service returns a counted IADLXDisplayFreeSync for this display.
            let sync = unsafe {
                Owned::<FreeSync>::from("GetFreeSync", |out| {
                    (services.free_sync)(services.as_ptr(), display.as_ptr(), out)
                })?
            };
            // SAFETY: the counted interface stays alive throughout the query.
            let supported = read("FreeSync IsSupported", |out| unsafe {
                (sync.is_supported)(sync.as_ptr(), out)
            })?;
            if supported == 0 {
                return Ok(None);
            }
            work(&sync).map(Some)
        })
    }
}

impl crate::backend::vrr::VrrControl for AmdDriver {
    fn read(&self, id: &str) -> Result<Option<bool>, AppError> {
        self.with_free_sync(id, |sync| {
            // SAFETY: IsEnabled writes one adlx_bool on the live interface.
            read("FreeSync IsEnabled", |out| unsafe {
                (sync.is_enabled)(sync.as_ptr(), out)
            })
            .map(|enabled| enabled != 0)
        })
    }
    fn set(&self, id: &str, enabled: bool) -> Result<(), AppError> {
        self.with_free_sync(id, |sync| {
            // SAFETY: support was checked on this interface and adlx_bool is one byte.
            check("FreeSync SetEnabled", unsafe {
                (sync.set_enabled)(sync.as_ptr(), u8::from(enabled))
            })
        })?
        .ok_or_else(|| failure("FreeSync unavailable", None))
    }
}

impl ScalingDriver for AmdDriver {
    fn vendor(&self) -> GpuVendor {
        GpuVendor::Amd
    }

    fn settings(&self) -> Result<Vec<(String, Value)>, AppError> {
        let monitors = connected_monitors()?;
        let names = names(&monitors);
        self.with_displays(|services, displays| {
            let mut settings = Vec::new();
            for monitor in monitors {
                let Some(display) = the_only(&monitor.name, &names, &displays) else {
                    continue;
                };
                let controls = Controls::of(services, display)?;
                if controls.supported()? {
                    let setting = serde_json::to_value(controls.setting()?)
                        .map_err(|error| failure(&error.to_string(), None))?;
                    settings.push((monitor.id, setting));
                }
            }
            Ok(settings)
        })
    }

    fn fills_screen(&self, setting: &Value) -> bool {
        is_full_panel(setting)
    }

    fn fill_screen(&self, display_id: &str) -> Result<(), AppError> {
        self.change(display_id, |controls| {
            let now = controls.setting()?;
            if !now.gpu_scaling {
                controls.set_gpu_scaling(true)?;
            }
            if now.mode != Some(FULL_PANEL) {
                controls.set_mode(FULL_PANEL)?;
            }
            Ok(())
        })
    }

    fn put_back(&self, display_id: &str, setting: &Value) -> Result<(), AppError> {
        let before: Setting = serde_json::from_value(setting.clone())
            .map_err(|error| failure(&format!("the saved setting is damaged: {error}"), None))?;
        self.change(display_id, |controls| {
            let now = controls.setting()?;
            // The mode first: it may only be possible while the graphics card does the scaling.
            if let Some(mode) = before.mode.filter(|_| before.mode != now.mode) {
                controls.set_mode(mode)?;
            }
            if before.gpu_scaling != now.gpu_scaling {
                controls.set_gpu_scaling(before.gpu_scaling)?;
            }
            Ok(())
        })
    }
}

fn is_full_panel(setting: &Value) -> bool {
    Setting::deserialize(setting)
        .is_ok_and(|setting| setting.gpu_scaling && setting.mode == Some(FULL_PANEL))
}

impl VibranceDriver for AmdDriver {
    fn vendor(&self) -> GpuVendor {
        GpuVendor::Amd
    }

    fn settings(&self) -> Result<Vec<(String, Value)>, AppError> {
        let monitors = connected_monitors()?;
        let names = names(&monitors);
        self.with_displays(|services, displays| {
            let mut settings = Vec::new();
            for monitor in monitors {
                let Some(display) = the_only(&monitor.name, &names, &displays) else {
                    continue;
                };
                let Ok(controls) = ColorControls::of(services, display) else {
                    continue;
                };
                if controls.supported()? {
                    let range = controls.range()?;
                    if range.max_value > range.min_value {
                        settings.push((monitor.id, Value::from(controls.saturation()?)));
                    }
                }
            }
            Ok(settings)
        })
    }

    fn set_vibrance(&self, display_id: &str, percent: u8) -> Result<(), AppError> {
        self.change_color(display_id, |controls| {
            let range = controls.range()?;
            if range.max_value <= range.min_value {
                return Err(vibrance_failure(
                    "the monitor does not accept color saturation",
                    None,
                ));
            }
            let wanted = saturation_for_percent(range, percent);
            if controls.saturation()? != wanted {
                controls.set_saturation(wanted)?;
            }
            Ok(())
        })
    }

    fn put_back(&self, display_id: &str, setting: &Value) -> Result<(), AppError> {
        let before: i32 = serde_json::from_value(setting.clone()).map_err(|error| {
            vibrance_failure(&format!("the saved setting is damaged: {error}"), None)
        })?;
        self.change_color(display_id, |controls| {
            let range = controls.range()?;
            let wanted = before.clamp(range.min_value, range.max_value);
            if controls.saturation()? != wanted {
                controls.set_saturation(wanted)?;
            }
            Ok(())
        })
    }
}

impl AmdDriver {
    fn with_sizes<T>(
        &self,
        display_id: &str,
        work: impl FnOnce(&SizeControls) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let monitor = connected_monitor(display_id)?;
        let names = names(&connected_monitors()?);
        self.with_displays(|services, displays| {
            let display = the_only(&monitor.name, &names, &displays)
                .ok_or_else(|| size_failure("cannot tell which monitor this is", None))?;
            work(&SizeControls::of(services, display)?)
        })
    }
}

impl SizeDriver for AmdDriver {
    fn vendor(&self) -> GpuVendor {
        GpuVendor::Amd
    }

    fn monitors(&self) -> Result<Vec<String>, AppError> {
        let monitors = connected_monitors()?;
        let names = names(&monitors);
        self.with_displays(|services, displays| {
            let mut found = Vec::new();
            for monitor in monitors {
                let Some(display) = the_only(&monitor.name, &names, &displays) else {
                    continue;
                };
                let Ok(sizes) = SizeControls::of(services, display) else {
                    continue;
                };
                if sizes.supported()? {
                    found.push(monitor.id);
                }
            }
            Ok(found)
        })
    }

    fn has(&self, display_id: &str, size: Resolution) -> Result<bool, AppError> {
        self.with_sizes(display_id, |sizes| Ok(!sizes.all(size)?.is_empty()))
    }

    /// The driver only takes a signal of the same size, so `signal` is not used. The switch asks
    /// for the monitor's own signal all the same.
    fn add(
        &self,
        display_id: &str,
        size: Resolution,
        _signal: DisplayMode,
    ) -> Result<(), AppError> {
        self.with_sizes(display_id, |sizes| sizes.add(size))?;
        if lists_size_soon(&connected_monitor(display_id)?, size) {
            Ok(())
        } else {
            Err(size_failure("Windows does not list the added size", None))
        }
    }

    fn remove(&self, display_id: &str, size: Resolution) -> Result<(), AppError> {
        self.with_sizes(display_id, |sizes| sizes.remove(size))
    }
}

/// Maps a `0..=100` vibrance percentage (`50` is neutral) to AMD's saturation range.
fn saturation_for_percent(range: IntRange, percent: u8) -> i32 {
    let min = i64::from(range.min_value);
    let max = i64::from(range.max_value);
    if max <= min {
        return range.min_value;
    }
    let percent = i64::from(percent.min(100));
    let raw = min + ((max - min) * percent + 50) / 100;
    let step = i64::from(range.step.max(1));
    let snapped = min + ((raw - min + step / 2) / step) * step;
    snapped.clamp(min, max) as i32
}

fn read<V: Default>(operation: &str, get: impl FnOnce(*mut V) -> Status) -> Result<V, AppError> {
    read_with(failure, operation, get)
}

fn read_vibrance<V: Default>(
    operation: &str,
    get: impl FnOnce(*mut V) -> Status,
) -> Result<V, AppError> {
    read_with(vibrance_failure, operation, get)
}

fn read_with<V: Default>(
    make_error: fn(&str, Option<Status>) -> AppError,
    operation: &str,
    get: impl FnOnce(*mut V) -> Status,
) -> Result<V, AppError> {
    let mut value = V::default();
    check_with(make_error, operation, get(&mut value))?;
    Ok(value)
}

fn check(operation: &str, status: Status) -> Result<(), AppError> {
    check_with(failure, operation, status)
}

fn check_vibrance(operation: &str, status: Status) -> Result<(), AppError> {
    check_with(vibrance_failure, operation, status)
}

fn check_with(
    make_error: fn(&str, Option<Status>) -> AppError,
    operation: &str,
    status: Status,
) -> Result<(), AppError> {
    if SUCCESSES.contains(&status) {
        Ok(())
    } else {
        Err(make_error(operation, Some(status)))
    }
}

fn failure(what: &str, status: Option<Status>) -> AppError {
    driver_error("amd_scaling_failed", what, status)
}

fn vibrance_failure(what: &str, status: Option<Status>) -> AppError {
    driver_error("amd_vibrance_failed", what, status)
}

fn size_failure(what: &str, status: Option<Status>) -> AppError {
    driver_error("amd_size_failed", what, status)
}

fn driver_error(error_code: &'static str, what: &str, status: Option<Status>) -> AppError {
    let code = status.map_or_else(String::new, |status| {
        format!(" failed with status {status}")
    });
    AppError::backend(
        error_code,
        format!("AMD's driver: {what}{code}."),
        status.map(i64::from),
    )
}

#[cfg(test)]
mod tests {
    use std::mem::offset_of;

    use super::*;

    /// The place of a function in AMD's table.
    const fn number(offset: usize) -> usize {
        offset / size_of::<*const c_void>()
    }

    #[test]
    fn the_tables_match_the_c_headers() {
        assert_eq!(number(offset_of!(System, displays_services)), 3);
        assert_eq!(number(offset_of!(DisplayServices, displays)), 4);
        assert_eq!(number(offset_of!(DisplayServices, free_sync)), 9);
        assert_eq!(number(offset_of!(FreeSync, set_enabled)), 5);
        assert_eq!(number(offset_of!(DisplayServices, gpu_scaling)), 11);
        assert_eq!(number(offset_of!(DisplayServices, scaling_mode)), 12);
        assert_eq!(number(offset_of!(DisplayServices, custom_color)), 16);
        assert_eq!(number(offset_of!(DisplayServices, custom_resolution)), 18);
        assert_eq!(number(offset_of!(CustomResolution, list)), 4);
        assert_eq!(number(offset_of!(CustomResolution, current)), 5);
        assert_eq!(number(offset_of!(CustomResolution, create)), 6);
        assert_eq!(number(offset_of!(CustomResolution, delete)), 7);
        assert_eq!(number(offset_of!(SizeList, at)), 11);
        assert_eq!(number(offset_of!(SizeEntry, set_value)), 4);
        assert_eq!(size_of::<SizeValue>(), 17 * 4);
        assert_eq!(number(offset_of!(DisplayList, size)), 3);
        assert_eq!(number(offset_of!(DisplayList, at)), 11);
        assert_eq!(number(offset_of!(Display, name)), 6);
        assert_eq!(number(offset_of!(GpuScaling, set_enabled)), 5);
        assert_eq!(number(offset_of!(ScalingMode, set_mode)), 5);
        assert_eq!(number(offset_of!(CustomColor, is_saturation_supported)), 7);
        assert_eq!(number(offset_of!(CustomColor, saturation_range)), 8);
        assert_eq!(number(offset_of!(CustomColor, saturation)), 9);
        assert_eq!(number(offset_of!(CustomColor, set_saturation)), 10);
    }

    #[test]
    fn an_added_size_keeps_the_signals_totals() {
        let full = SizeValue {
            width: 1920,
            height: 1080,
            refresh_rate: 144,
            total: [2080, 1120],
            visible: [1920, 1080],
            ..SizeValue::default()
        };
        let size = |width, height| Resolution { width, height };

        let smaller = full.resized(size(1566, 1080)).unwrap();
        assert!(smaller.is(size(1566, 1080)) && !smaller.is(size(1920, 1080)));
        assert_eq!(smaller.visible, [1566, 1080]);
        assert_eq!((smaller.total, smaller.refresh_rate), ([2080, 1120], 144));
        assert_eq!(full.resized(size(2560, 1080)), None);
    }

    #[test]
    fn full_panel_counts_only_while_the_graphics_card_scales() {
        let set = |gpu_scaling, mode| {
            is_full_panel(&serde_json::to_value(Setting { gpu_scaling, mode }).unwrap())
        };
        assert!(set(true, Some(FULL_PANEL)));
        assert!(!set(false, Some(FULL_PANEL)));
        assert!(!set(true, Some(FULL_PANEL + 1)) && !set(true, None));
        assert!(!is_full_panel(&Value::Null));
    }

    #[test]
    fn vibrance_percentages_map_cleanly_to_amd_saturation_ranges() {
        let range = IntRange {
            min_value: 0,
            max_value: 200,
            step: 1,
        };
        assert_eq!(saturation_for_percent(range, 0), 0);
        assert_eq!(saturation_for_percent(range, 50), 100);
        assert_eq!(saturation_for_percent(range, 75), 150);
        assert_eq!(saturation_for_percent(range, 100), 200);

        let stepped = IntRange {
            min_value: 0,
            max_value: 200,
            step: 10,
        };
        assert_eq!(saturation_for_percent(stepped, 73), 150);
    }

    #[test]
    fn monitors_that_are_named_alike_are_left_alone() {
        let all = |names: &[&str]| {
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>()
        };
        let displays = [("LG".to_owned(), 1), ("Dell".to_owned(), 2)];

        assert_eq!(the_only("LG", &all(&["LG", "Dell"]), &displays), Some(&1));
        assert_eq!(the_only("LG", &all(&["LG", "LG"]), &displays), None);
        assert_eq!(the_only("BenQ", &all(&["BenQ"]), &displays), None);
    }
}

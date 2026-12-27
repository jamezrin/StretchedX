use std::{mem::size_of, thread::sleep, time::Duration};

use async_trait::async_trait;
use chrono::Utc;
use windows::{
    Win32::{
        Devices::Display::{
            DISPLAYCONFIG_2DREGION, DISPLAYCONFIG_DESKTOP_IMAGE_INFO,
            DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE, DISPLAYCONFIG_DEVICE_INFO_HEADER,
            DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_MODE_INFO_0,
            DISPLAYCONFIG_MODE_INFO_TYPE_DESKTOP_IMAGE, DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
            DISPLAYCONFIG_MODE_INFO_TYPE_TARGET, DISPLAYCONFIG_PATH_INFO,
            DISPLAYCONFIG_PATH_SOURCE_INFO, DISPLAYCONFIG_PATH_SOURCE_INFO_0,
            DISPLAYCONFIG_PATH_TARGET_INFO, DISPLAYCONFIG_PATH_TARGET_INFO_0,
            DISPLAYCONFIG_PIXELFORMAT, DISPLAYCONFIG_RATIONAL, DISPLAYCONFIG_ROTATION,
            DISPLAYCONFIG_SCALING, DISPLAYCONFIG_SCALING_ASPECTRATIOCENTEREDMAX,
            DISPLAYCONFIG_SCALING_IDENTITY, DISPLAYCONFIG_SCALING_STRETCHED,
            DISPLAYCONFIG_SCANLINE_ORDERING, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
            DISPLAYCONFIG_SOURCE_MODE, DISPLAYCONFIG_TARGET_DEVICE_NAME, DISPLAYCONFIG_TARGET_MODE,
            DISPLAYCONFIG_TARGET_PREFERRED_MODE, DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY,
            DISPLAYCONFIG_VIDEO_SIGNAL_INFO, DISPLAYCONFIG_VIDEO_SIGNAL_INFO_0,
            DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
            QDC_VIRTUAL_MODE_AWARE, QDC_VIRTUAL_REFRESH_RATE_AWARE, QUERY_DISPLAY_CONFIG_FLAGS,
            QueryDisplayConfig, SDC_APPLY, SDC_USE_SUPPLIED_DISPLAY_CONFIG, SDC_VALIDATE,
            SDC_VIRTUAL_MODE_AWARE, SDC_VIRTUAL_REFRESH_RATE_AWARE, SET_DISPLAY_CONFIG_FLAGS,
            SetDisplayConfig,
        },
        Foundation::{
            ERROR_BAD_CONFIGURATION, ERROR_GEN_FAILURE, ERROR_INSUFFICIENT_BUFFER,
            ERROR_INVALID_PARAMETER, ERROR_SUCCESS, LUID, POINTL, RECTL, WIN32_ERROR,
        },
        Graphics::{
            Dxgi::{
                Common::{
                    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_MODE_DESC,
                    DXGI_MODE_SCANLINE_ORDER_PROGRESSIVE,
                },
                CreateDXGIFactory1, DXGI_ENUM_MODES, IDXGIFactory1, IDXGIOutput,
            },
            Gdi::{DEVMODEW, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplaySettingsW},
        },
    },
    core::{BOOL, PCWSTR},
};

use super::conversion::{
    AdapterLuid, ConversionError, DesktopImageMode, ModeCandidate, ModeRecord, ModeRecordKind,
    PathRecord, Point, Rational, Rect, RefreshPrecision, RestorePreparation, Size, SourceMode,
    TargetKey, TargetMode, TargetRecord, WindowsDisplaySnapshot, applied_topology_difference,
    apply_mode_to_target, describe_topology, exact_topology_semantics_equal, millihertz,
    native_scaling_sizes_valid, prepare_restore, refused_switch, refused_unlisted_size,
    scaling_for_sizes, select_mode, undoing, with_exact_refresh,
};
use crate::{
    backend::{DisplayBackend, choice::SAVED_BY_ANOTHER},
    domain::{
        BackendCapabilities, Display, DisplayMode, DisplaySnapshot, GameProfile, Resolution,
        SCHEMA_VERSION, ScalingMode,
    },
    error::AppError,
};

const BACKEND_ID: &str = "windows-displayconfig";
const MAX_QUERY_ATTEMPTS: usize = 8;
const PATH_SUPPORT_VIRTUAL_MODE: u32 = 0x0000_0008;
const VIRTUAL_MODE_INDEX_INVALID: u32 = 0xffff;
const MAX_ENUMERATED_MODES: u32 = 16_384;
/// Windows takes a moment to list a size that was added to the driver.
const LISTING_ATTEMPTS: u32 = 20;
const LISTING_WAIT: Duration = Duration::from_millis(100);

/// Native Windows 10/11 backend built on Connecting and Configuring Displays (CCD).
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsDisplayBackend;

impl WindowsDisplayBackend {
    pub const fn new() -> Self {
        Self
    }

    fn capabilities_value() -> BackendCapabilities {
        BackendCapabilities {
            game_resolution: true,
            output_resolution: true,
            refresh_rate: true,
            scaling_stretch: true,
            scaling_fit: true,
            scaling_fill: false,
            scaling_integer: false,
            scaling_native: true,
            physical_switching: true,
            snapshot_restoration: true,
            launch_wrapping: false,
            signal_follows_game: false,
            desktop_scale: false,
            other_monitors_off: false,
            follows_front: true,
        }
    }
}

#[async_trait]
impl DisplayBackend for WindowsDisplayBackend {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        Ok(Self::capabilities_value())
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        let snapshot = capture_snapshot()?;
        snapshot
            .targets
            .iter()
            .map(|target| display_from_target(&snapshot, target))
            .collect()
    }

    async fn snapshot(&self, _profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        let snapshot = capture_snapshot()?;
        let path_count = snapshot.paths.len();
        let payload = serde_json::to_value(snapshot).map_err(|error| {
            AppError::backend(
                "windows_snapshot_serialization_failed",
                format!("Could not serialize the Windows DisplayConfig snapshot: {error}"),
                None,
            )
        })?;

        Ok(DisplaySnapshot {
            schema_version: SCHEMA_VERSION,
            backend_id: BACKEND_ID.into(),
            captured_at: Utc::now(),
            payload,
            summary: format!("Windows DisplayConfig snapshot with {path_count} active path(s)"),
            driver_scaling: Vec::new(),
            driver_vibrance: Vec::new(),
            hdr: Vec::new(),
            vrr: Vec::new(),
            added_sizes: Vec::new(),
        })
    }

    async fn apply(&self, profile: &GameProfile, before: &DisplaySnapshot) -> Result<(), AppError> {
        profile.validate(&Self::capabilities_value())?;

        let undo = undoing(&saved_desktop(before)?, &capture_snapshot()?).map_err(does_not_fit)?;
        let switch = Switch::plan(profile)?;
        switch.check()?;
        if switch.already_applied {
            return Ok(());
        }
        let switched = apply_native_configuration(&switch.native).and_then(|()| switch.verify());
        if switched.is_err() {
            undo_at_once(&undo);
        }
        switched
    }

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        let saved = saved_desktop(snapshot)?;
        let remapped = match prepare_restore(&saved, &capture_snapshot()?).map_err(does_not_fit)? {
            RestorePreparation::AlreadyRestored => return Ok(()),
            RestorePreparation::Apply(remapped) => remapped,
        };
        let native = native_from_snapshot(&remapped, Awareness::of(&remapped))?;
        validate_native_configuration(&native)?;
        apply_native_configuration(&native)
    }
}

fn saved_desktop(snapshot: &DisplaySnapshot) -> Result<WindowsDisplaySnapshot, AppError> {
    snapshot.validate()?;
    if snapshot.backend_id != BACKEND_ID {
        return Err(AppError::validation(
            SAVED_BY_ANOTHER,
            format!(
                "Expected a {BACKEND_ID} snapshot, but received {}.",
                snapshot.backend_id
            ),
        ));
    }
    serde_json::from_value(snapshot.payload.clone()).map_err(|error| {
        AppError::validation(
            "invalid_windows_snapshot",
            format!("The Windows DisplayConfig snapshot is invalid: {error}"),
        )
    })
}

fn does_not_fit(reason: ConversionError) -> AppError {
    AppError::validation(
        "unsafe_windows_restore_topology",
        format!("The saved Windows topology cannot be safely restored: {reason}"),
    )
}

/// A checked request to Windows, built from a profile. Building one changes nothing.
struct Switch {
    stable_id: String,
    game_size: Size,
    /// Whether Windows lists the game's size for this monitor.
    listed: bool,
    output: ModeCandidate,
    desired: WindowsDisplaySnapshot,
    native: NativeConfiguration,
    already_applied: bool,
}

impl Switch {
    fn plan(profile: &GameProfile) -> Result<Self, AppError> {
        let settings = &profile.display_settings;
        let current = capture_topology(Awareness::Plain)?;
        let target = current
            .targets
            .iter()
            .find(|target| {
                target
                    .stable_id
                    .eq_ignore_ascii_case(&profile.target_display_id)
            })
            .ok_or_else(|| {
                AppError::validation(
                    "display_target_not_found",
                    "The selected Windows display is not part of the active topology.",
                )
            })?;

        let mut enumerated_modes = enumerate_modes(&target.source_device_name);
        add_current_target_mode(&current, target.key, &mut enumerated_modes);
        deduplicate_modes(&mut enumerated_modes);

        let output_size = Size::new(
            settings.output_resolution.width,
            settings.output_resolution.height,
        );
        let game_size = Size::new(
            settings.game_resolution.width,
            settings.game_resolution.height,
        );

        // Windows has the last word, in `check`: a size it does not list can still work.
        let listed = enumerated_modes.iter().any(|mode| mode.size == game_size);

        let mut output = select_requested_output_mode(
            &enumerated_modes,
            output_size,
            settings.refresh_rate_millihertz,
            current_refresh_millihertz(&current, target.key),
        )
        .ok_or_else(|| {
            unsupported_mode("output mode", output_size, settings.refresh_rate_millihertz)
        })?;
        if output.refresh_precision == RefreshPrecision::Nominal {
            output = with_exact_refresh(
                output,
                settings.refresh_rate_millihertz,
                &exact_output_modes(&target.source_device_name),
            );
        }

        if !native_scaling_sizes_valid(
            game_size,
            output_size,
            settings.scaling_mode == ScalingMode::Native,
        ) {
            return Err(AppError::validation(
                "native_scaling_requires_matching_resolutions",
                "Windows Native scaling requires identical game/source and output resolutions; use Stretch or Fit when they differ.",
            ));
        }

        let mut desired = apply_mode_to_target(&current, &target.stable_id, game_size, output)
            .map_err(|error| match error {
                ConversionError::PortraitTarget => AppError::unsupported(
                    "portrait_monitor",
                    "Stretched X cannot switch a monitor that is turned to portrait yet. Choose another monitor.",
                ),
                error => AppError::validation(
                    "invalid_display_topology",
                    format!("Could not build the requested Windows display topology: {error}"),
                ),
            })?;
        let scaling = scaling_for_profile(settings.scaling_mode)?;
        desired
            .paths
            .iter_mut()
            .find(|path| path_target_key(path) == target.key)
            .ok_or_else(|| {
                AppError::validation(
                    "display_target_not_found",
                    "The selected Windows display path disappeared while applying the profile.",
                )
            })?
            .scaling = scaling_for_sizes(scaling, game_size, output_size);

        let already_applied = exact_topology_semantics_equal(&desired, &current);

        Ok(Self {
            stable_id: target.stable_id.clone(),
            game_size,
            listed,
            output,
            native: native_from_snapshot(&desired, Awareness::Plain)?,
            desired,
            already_applied,
        })
    }

    /// Asks Windows whether it would accept the switch, without changing anything.
    fn check(&self) -> Result<(), AppError> {
        validate_native_configuration(&self.native).map_err(|error| match error.platform_code {
            Some(code)
                if [
                    ERROR_BAD_CONFIGURATION,
                    ERROR_GEN_FAILURE,
                    ERROR_INVALID_PARAMETER,
                ]
                .iter()
                .any(|refusal| i64::from(refusal.0) == code) =>
            {
                if self.listed {
                    refused_switch(self.game_size, self.output, code)
                } else {
                    refused_unlisted_size(self.game_size, code)
                }
            }
            _ => error,
        })
    }

    fn verify(&self) -> Result<(), AppError> {
        let current = capture_topology(Awareness::Plain)?;
        let asked = describe_topology(&self.desired);
        let shown = describe_topology(&current);
        if let Some(difference) =
            applied_topology_difference(&self.desired, &current, &self.stable_id, self.output)
        {
            tracing::error!(difference, asked, shown, "the switch came out wrong");
            return Err(AppError::backend(
                "display_topology_verification_failed",
                format!(
                    "Windows changed the screen, but not as asked: {difference} came out differently."
                ),
                None,
            ));
        }
        tracing::info!(asked, shown, "switched the display");
        Ok(())
    }
}

/// A monitor that is on, by the names that graphics drivers know it by.
pub(super) struct Monitor {
    /// The same as `Display::id`.
    pub id: String,
    pub name: String,
    /// Such as `\\.\DISPLAY1`. It can change whenever monitors do.
    pub source_device_name: String,
}

pub(super) fn connected_monitors() -> Result<Vec<Monitor>, AppError> {
    let targets = capture_topology(Awareness::Plain)?.targets.into_iter();
    Ok(targets
        .map(|target| Monitor {
            id: target.stable_id,
            name: target.friendly_name,
            source_device_name: target.source_device_name,
        })
        .collect())
}

/// Windows can reassign adapter and target numbers after a display change.
pub(super) fn active_target(id: &str) -> Result<(LUID, u32), AppError> {
    let topology = capture_topology(Awareness::Plain)?;
    let mut matching = topology
        .targets
        .iter()
        .filter(|target| target.stable_id.eq_ignore_ascii_case(id));
    let (Some(target), None) = (matching.next(), matching.next()) else {
        return Err(AppError::validation(
            "display_target_not_found",
            "The monitor could not be identified in the active display configuration.",
        ));
    };
    Ok((luid(target.key.adapter_id), target.key.target_id))
}

/// Whether Windows lists a size for a monitor, soon after the driver was told about it.
pub(super) fn lists_size_soon(monitor: &Monitor, size: Resolution) -> bool {
    let size = Size::new(size.width, size.height);
    for attempt in 0..LISTING_ATTEMPTS {
        if attempt > 0 {
            sleep(LISTING_WAIT);
        }
        let modes = enumerate_modes(&monitor.source_device_name);
        if modes.iter().any(|mode| mode.size == size) {
            return true;
        }
    }
    false
}

pub(super) fn connected_monitor(id: &str) -> Result<Monitor, AppError> {
    connected_monitors()?
        .into_iter()
        .find(|monitor| monitor.id == id)
        .ok_or_else(|| {
            AppError::validation(
                "display_target_not_found",
                "The monitor is not part of the active topology.",
            )
        })
}

/// How much of the newer Windows display model a query or a request uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Awareness {
    /// One picture size and one signal per monitor. Switches use this: with the newer model,
    /// Windows refuses to scale most smaller pictures up to the monitor's own signal.
    Plain,
    VirtualModes,
    VirtualRefreshRates,
}

impl Awareness {
    /// The model a saved state was captured with.
    fn of(snapshot: &WindowsDisplaySnapshot) -> Self {
        if snapshot.virtual_refresh_rate_aware {
            Self::VirtualRefreshRates
        } else {
            Self::VirtualModes
        }
    }
}

struct NativeConfiguration {
    paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
    awareness: Awareness,
}

fn query_active_configuration(awareness: Awareness) -> Result<NativeConfiguration, AppError> {
    let flags = QDC_ONLY_ACTIVE_PATHS
        | match awareness {
            Awareness::Plain => QUERY_DISPLAY_CONFIG_FLAGS(0),
            Awareness::VirtualModes => QDC_VIRTUAL_MODE_AWARE,
            Awareness::VirtualRefreshRates => {
                QDC_VIRTUAL_MODE_AWARE | QDC_VIRTUAL_REFRESH_RATE_AWARE
            }
        };

    for _ in 0..MAX_QUERY_ATTEMPTS {
        let mut path_count = 0;
        let mut mode_count = 0;
        // SAFETY: Both output pointers are valid for the duration of the call.
        let status =
            unsafe { GetDisplayConfigBufferSizes(flags, &mut path_count, &mut mode_count) };
        ensure_win32_success("GetDisplayConfigBufferSizes", status)?;

        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        // SAFETY: The vectors own initialized buffers with the capacities reported by the
        // immediately preceding size query. The counts are in/out values for those buffers.
        let status = unsafe {
            QueryDisplayConfig(
                flags,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        };

        if status == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        ensure_win32_success("QueryDisplayConfig", status)?;
        paths.truncate(path_count as usize);
        modes.truncate(mode_count as usize);
        return Ok(NativeConfiguration {
            paths,
            modes,
            awareness,
        });
    }

    Err(platform_error(
        "QueryDisplayConfig",
        i64::from(ERROR_INSUFFICIENT_BUFFER.0),
    ))
}

/// Everything Windows knows about the active monitors, for putting it back later.
fn capture_snapshot() -> Result<WindowsDisplaySnapshot, AppError> {
    match capture_topology(Awareness::VirtualRefreshRates) {
        Err(error) if error.platform_code == Some(i64::from(ERROR_INVALID_PARAMETER.0)) => {
            capture_topology(Awareness::VirtualModes)
        }
        result => result,
    }
}

fn capture_topology(awareness: Awareness) -> Result<WindowsDisplaySnapshot, AppError> {
    snapshot_from_native(&query_active_configuration(awareness)?)
}

fn snapshot_from_native(native: &NativeConfiguration) -> Result<WindowsDisplaySnapshot, AppError> {
    let paths = native.paths.iter().map(path_record_from_native).collect();
    let modes = native
        .modes
        .iter()
        .map(mode_record_from_native)
        .collect::<Result<Vec<_>, _>>()?;
    let mut targets = Vec::new();

    for path in &native.paths {
        let key = TargetKey {
            adapter_id: adapter_luid(path.targetInfo.adapterId),
            target_id: path.targetInfo.id,
        };
        if targets
            .iter()
            .any(|target: &TargetRecord| target.key == key)
        {
            continue;
        }
        targets.push(target_record_from_native(path)?);
    }

    Ok(WindowsDisplaySnapshot {
        virtual_refresh_rate_aware: native.awareness == Awareness::VirtualRefreshRates,
        paths,
        modes,
        targets,
    })
}

fn path_record_from_native(path: &DISPLAYCONFIG_PATH_INFO) -> PathRecord {
    // SAFETY: QueryDisplayConfig initializes the active member of both anonymous unions. Their
    // raw u32 representation is intentionally preserved without interpreting the bitfields.
    let source_mode_info = unsafe { path.sourceInfo.Anonymous.modeInfoIdx };
    // SAFETY: Same rationale as source_mode_info above.
    let target_mode_info = unsafe { path.targetInfo.Anonymous.modeInfoIdx };

    PathRecord {
        source_adapter_id: adapter_luid(path.sourceInfo.adapterId),
        source_id: path.sourceInfo.id,
        source_mode_info,
        source_status_flags: path.sourceInfo.statusFlags,
        target_adapter_id: adapter_luid(path.targetInfo.adapterId),
        target_id: path.targetInfo.id,
        target_mode_info,
        output_technology: path.targetInfo.outputTechnology.0,
        rotation: path.targetInfo.rotation.0 as u32,
        scaling: path.targetInfo.scaling.0 as u32,
        refresh_rate: rational(path.targetInfo.refreshRate),
        scan_line_ordering: path.targetInfo.scanLineOrdering.0 as u32,
        target_available: path.targetInfo.targetAvailable.as_bool(),
        target_status_flags: path.targetInfo.statusFlags,
        flags: path.flags,
    }
}

fn mode_record_from_native(mode: &DISPLAYCONFIG_MODE_INFO) -> Result<ModeRecord, AppError> {
    let kind = if mode.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
        // SAFETY: infoType identifies the initialized union member.
        let source = unsafe { mode.Anonymous.sourceMode };
        ModeRecordKind::Source(SourceMode {
            width: source.width,
            height: source.height,
            pixel_format: source.pixelFormat.0 as u32,
            position: Point {
                x: source.position.x,
                y: source.position.y,
            },
        })
    } else if mode.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_TARGET {
        // SAFETY: infoType identifies the initialized union member.
        let target = unsafe { mode.Anonymous.targetMode };
        let signal = target.targetVideoSignalInfo;
        // SAFETY: videoStandard is the raw u32 view of the initialized signal-info union.
        let video_standard = unsafe { signal.Anonymous.videoStandard };
        ModeRecordKind::Target(TargetMode {
            pixel_rate: signal.pixelRate,
            horizontal_sync_frequency: rational(signal.hSyncFreq),
            vertical_sync_frequency: rational(signal.vSyncFreq),
            active_size: Size::new(signal.activeSize.cx, signal.activeSize.cy),
            total_size: Size::new(signal.totalSize.cx, signal.totalSize.cy),
            video_standard,
            scan_line_ordering: signal.scanLineOrdering.0 as u32,
        })
    } else if mode.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_DESKTOP_IMAGE {
        // SAFETY: infoType identifies the initialized union member.
        let desktop = unsafe { mode.Anonymous.desktopImageInfo };
        ModeRecordKind::DesktopImage(DesktopImageMode {
            path_source_size: Size::new(
                u32_from_i32(desktop.PathSourceSize.x, "desktop path source width")?,
                u32_from_i32(desktop.PathSourceSize.y, "desktop path source height")?,
            ),
            desktop_image_region: rect(desktop.DesktopImageRegion),
            desktop_image_clip: rect(desktop.DesktopImageClip),
        })
    } else {
        return Err(AppError::backend(
            "unsupported_display_mode_info",
            format!(
                "QueryDisplayConfig returned unsupported mode information type {}.",
                mode.infoType.0
            ),
            None,
        ));
    };

    Ok(ModeRecord {
        adapter_id: adapter_luid(mode.adapterId),
        id: mode.id,
        kind,
    })
}

fn target_record_from_native(path: &DISPLAYCONFIG_PATH_INFO) -> Result<TargetRecord, AppError> {
    let target_name = target_device_name(path)?;
    let source_name = source_device_name(path)?;
    let monitor_device_path = utf16_string(&target_name.monitorDevicePath);
    let stable_id = super::conversion::stable_target_id(&monitor_device_path).ok_or_else(|| {
        AppError::backend(
            "missing_monitor_device_path",
            "DisplayConfig returned an active target without a stable monitor device path.",
            None,
        )
    })?;
    let friendly_name = utf16_string(&target_name.monitorFriendlyDeviceName);

    Ok(TargetRecord {
        key: TargetKey {
            adapter_id: adapter_luid(path.targetInfo.adapterId),
            target_id: path.targetInfo.id,
        },
        stable_id,
        friendly_name: if friendly_name.is_empty() {
            format!("Display {}", path.targetInfo.id)
        } else {
            friendly_name
        },
        monitor_device_path,
        source_device_name: utf16_string(&source_name.viewGdiDeviceName),
    })
}

fn target_device_name(
    path: &DISPLAYCONFIG_PATH_INFO,
) -> Result<DISPLAYCONFIG_TARGET_DEVICE_NAME, AppError> {
    let mut name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        },
        ..Default::default()
    };
    // SAFETY: DISPLAYCONFIG_TARGET_DEVICE_NAME begins with its initialized header and the pointer
    // stays valid for the entire call.
    let status = unsafe { DisplayConfigGetDeviceInfo(&mut name.header) };
    ensure_long_success("DisplayConfigGetDeviceInfo(target name)", status)?;
    Ok(name)
}

fn source_device_name(
    path: &DISPLAYCONFIG_PATH_INFO,
) -> Result<DISPLAYCONFIG_SOURCE_DEVICE_NAME, AppError> {
    let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        },
        ..Default::default()
    };
    // SAFETY: DISPLAYCONFIG_SOURCE_DEVICE_NAME begins with its initialized header and the pointer
    // stays valid for the entire call.
    let status = unsafe { DisplayConfigGetDeviceInfo(&mut name.header) };
    ensure_long_success("DisplayConfigGetDeviceInfo(source name)", status)?;
    Ok(name)
}

/// The monitor's own preferred resolution. `None` when Windows or the monitor does not say.
fn preferred_resolution(key: TargetKey) -> Option<Resolution> {
    let mut preferred = DISPLAYCONFIG_TARGET_PREFERRED_MODE {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE,
            size: size_of::<DISPLAYCONFIG_TARGET_PREFERRED_MODE>() as u32,
            adapterId: luid(key.adapter_id),
            id: key.target_id,
        },
        ..Default::default()
    };
    // SAFETY: DISPLAYCONFIG_TARGET_PREFERRED_MODE begins with its initialized header and the
    // pointer stays valid for the entire call.
    let status = unsafe { DisplayConfigGetDeviceInfo(&mut preferred.header) };
    ensure_long_success("DisplayConfigGetDeviceInfo(preferred mode)", status).ok()?;
    Resolution::new(preferred.width, preferred.height).ok()
}

fn enumerate_modes(source_device_name: &str) -> Vec<ModeCandidate> {
    if source_device_name.is_empty() {
        return Vec::new();
    }
    let mut wide_name: Vec<u16> = source_device_name.encode_utf16().collect();
    wide_name.push(0);
    let mut modes = Vec::new();

    for index in 0..MAX_ENUMERATED_MODES {
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        // SAFETY: wide_name is null-terminated and mode points to a correctly sized DEVMODEW.
        let found = unsafe {
            EnumDisplaySettingsW(
                PCWSTR(wide_name.as_ptr()),
                ENUM_DISPLAY_SETTINGS_MODE(index),
                &mut mode,
            )
        };
        if !found.as_bool() {
            break;
        }
        if mode.dmBitsPerPel < 32
            || mode.dmPelsWidth == 0
            || mode.dmPelsHeight == 0
            || mode.dmDisplayFrequency <= 1
        {
            continue;
        }
        modes.push(ModeCandidate::nominal(
            mode.dmPelsWidth,
            mode.dmPelsHeight,
            mode.dmDisplayFrequency,
        ));
    }

    deduplicate_modes(&mut modes);
    modes
}

/// The signals the monitor takes, with exact refresh rates. The list from `enumerate_modes` rounds
/// them. Empty when DirectX cannot say; the switch is then refused by Windows, not guessed.
fn exact_output_modes(source_device_name: &str) -> Vec<ModeCandidate> {
    let Some(output) = dxgi_output(source_device_name) else {
        return Vec::new();
    };
    let mut count = 0;
    // SAFETY: count is a valid output pointer, and leaving the buffer out asks only for the size.
    let sized = unsafe {
        output.GetDisplayModeList(
            DXGI_FORMAT_R8G8B8A8_UNORM,
            DXGI_ENUM_MODES(0),
            &mut count,
            None,
        )
    };
    if sized.is_err() {
        return Vec::new();
    }
    let mut modes = vec![DXGI_MODE_DESC::default(); count as usize];
    // SAFETY: the buffer holds the number of entries passed in count.
    let listed = unsafe {
        output.GetDisplayModeList(
            DXGI_FORMAT_R8G8B8A8_UNORM,
            DXGI_ENUM_MODES(0),
            &mut count,
            Some(modes.as_mut_ptr()),
        )
    };
    if listed.is_err() {
        return Vec::new();
    }
    modes.truncate(count as usize);
    modes
        .iter()
        .filter(|mode| mode.ScanlineOrdering == DXGI_MODE_SCANLINE_ORDER_PROGRESSIVE)
        .map(|mode| {
            ModeCandidate::new(
                mode.Width,
                mode.Height,
                Rational::new(mode.RefreshRate.Numerator, mode.RefreshRate.Denominator),
            )
        })
        .collect()
}

fn dxgi_output(source_device_name: &str) -> Option<IDXGIOutput> {
    // SAFETY: these calls only read the list of adapters and outputs. Each one ends its loop with
    // an error once the index is past the last entry.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        (0..)
            .map_while(|index| factory.EnumAdapters1(index).ok())
            .flat_map(|adapter| (0..).map_while(move |index| adapter.EnumOutputs(index).ok()))
            .find(|output| {
                output.GetDesc().is_ok_and(|description| {
                    utf16_string(&description.DeviceName).eq_ignore_ascii_case(source_device_name)
                })
            })
    }
}

fn deduplicate_modes(modes: &mut Vec<ModeCandidate>) {
    modes.sort_by_key(|mode| {
        (
            mode.size.width,
            mode.size.height,
            millihertz(mode.refresh_rate).unwrap_or(0),
            match mode.refresh_precision {
                RefreshPrecision::Exact => 0,
                RefreshPrecision::Nominal => 1,
            },
        )
    });
    modes.dedup();
}

fn add_current_target_mode(
    snapshot: &WindowsDisplaySnapshot,
    key: TargetKey,
    modes: &mut Vec<ModeCandidate>,
) {
    if let Some(mode) = current_target_mode(snapshot, key) {
        modes.push(mode);
    }
}

fn select_requested_output_mode(
    modes: &[ModeCandidate],
    size: Size,
    requested_refresh_millihertz: Option<u32>,
    current_refresh_millihertz: Option<u32>,
) -> Option<ModeCandidate> {
    if let Some(refresh) = requested_refresh_millihertz {
        return select_mode(modes, size, refresh);
    }
    if let Some(refresh) = current_refresh_millihertz
        && let Some(mode) = select_mode(modes, size, refresh)
    {
        return Some(mode);
    }

    modes
        .iter()
        .copied()
        .filter(|mode| mode.size == size)
        .max_by_key(|mode| millihertz(mode.refresh_rate).unwrap_or(0))
}

fn display_from_target(
    snapshot: &WindowsDisplaySnapshot,
    target: &TargetRecord,
) -> Result<Display, AppError> {
    let path = snapshot
        .paths
        .iter()
        .find(|path| path_target_key(path) == target.key)
        .ok_or_else(|| {
            AppError::backend(
                "display_path_not_found",
                "An enumerated Windows display has no active DisplayConfig path.",
                None,
            )
        })?;
    let current = current_target_mode(snapshot, target.key).ok_or_else(|| {
        AppError::backend(
            "display_mode_not_found",
            format!(
                "Windows did not report a current mode for {}.",
                target.friendly_name
            ),
            None,
        )
    })?;
    let mut modes = enumerate_modes(&target.source_device_name);
    modes.push(current);
    deduplicate_modes(&mut modes);
    let available_modes = modes
        .into_iter()
        .filter_map(domain_display_mode)
        .collect::<Vec<_>>();
    let current_mode = domain_display_mode(current).ok_or_else(|| {
        AppError::backend(
            "invalid_current_display_mode",
            format!(
                "Windows reported an invalid current mode for {}.",
                target.friendly_name
            ),
            None,
        )
    })?;
    let position = source_mode(snapshot, path).map(|mode| (mode.position.x, mode.position.y));

    Ok(Display {
        id: target.stable_id.clone(),
        name: target.friendly_name.clone(),
        native_resolution: Resolution::native_from(
            preferred_resolution(target.key),
            current_mode.resolution,
        ),
        current_mode,
        available_modes,
        primary: position == Some((0, 0)),
        position,
        scaling_driver: None,
        scaling_on: false,
        vibrance_driver: None,
        size_driver: None,
        hdr: None,
        vrr: None,
    })
}

fn domain_display_mode(mode: ModeCandidate) -> Option<DisplayMode> {
    let refresh = millihertz(mode.refresh_rate)?;
    let resolution = Resolution::new(mode.size.width, mode.size.height).ok()?;
    DisplayMode::new(resolution, refresh).ok()
}

fn current_target_mode(snapshot: &WindowsDisplaySnapshot, key: TargetKey) -> Option<ModeCandidate> {
    let path = snapshot
        .paths
        .iter()
        .find(|path| path_target_key(path) == key)?;
    if let Some(index) = target_mode_index(path)
        && let Some(ModeRecord {
            adapter_id,
            id,
            kind: ModeRecordKind::Target(mode),
        }) = snapshot.modes.get(index)
        && *adapter_id == key.adapter_id
        && *id == key.target_id
    {
        return Some(ModeCandidate {
            size: mode.active_size,
            refresh_rate: mode.vertical_sync_frequency,
            refresh_precision: RefreshPrecision::Exact,
        });
    }

    let source = source_mode(snapshot, path)?;
    Some(ModeCandidate::new(
        source.width,
        source.height,
        path.refresh_rate,
    ))
}

fn current_refresh_millihertz(snapshot: &WindowsDisplaySnapshot, key: TargetKey) -> Option<u32> {
    millihertz(current_target_mode(snapshot, key)?.refresh_rate)
}

fn source_mode<'a>(
    snapshot: &'a WindowsDisplaySnapshot,
    path: &PathRecord,
) -> Option<&'a SourceMode> {
    let index = source_mode_index(path)?;
    let mode = snapshot.modes.get(index)?;
    if mode.adapter_id != path.source_adapter_id || mode.id != path.source_id {
        return None;
    }
    let ModeRecordKind::Source(source) = &mode.kind else {
        return None;
    };
    Some(source)
}

fn source_mode_index(path: &PathRecord) -> Option<usize> {
    mode_index(path.source_mode_info, path.flags)
}

fn target_mode_index(path: &PathRecord) -> Option<usize> {
    mode_index(path.target_mode_info, path.flags)
}

fn mode_index(raw: u32, flags: u32) -> Option<usize> {
    if flags & PATH_SUPPORT_VIRTUAL_MODE == 0 {
        return (raw != u32::MAX).then_some(raw as usize);
    }
    let index = raw >> 16;
    (index != VIRTUAL_MODE_INDEX_INVALID).then_some(index as usize)
}

fn native_from_snapshot(
    snapshot: &WindowsDisplaySnapshot,
    awareness: Awareness,
) -> Result<NativeConfiguration, AppError> {
    if snapshot.paths.is_empty() || snapshot.modes.is_empty() {
        return Err(AppError::validation(
            "invalid_windows_snapshot",
            "A Windows DisplayConfig snapshot must contain active paths and modes.",
        ));
    }

    let paths = snapshot
        .paths
        .iter()
        .map(path_record_to_native)
        .collect::<Result<Vec<_>, _>>()?;
    let modes = snapshot
        .modes
        .iter()
        .map(mode_record_to_native)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(NativeConfiguration {
        paths,
        modes,
        awareness,
    })
}

fn path_record_to_native(path: &PathRecord) -> Result<DISPLAYCONFIG_PATH_INFO, AppError> {
    Ok(DISPLAYCONFIG_PATH_INFO {
        sourceInfo: DISPLAYCONFIG_PATH_SOURCE_INFO {
            adapterId: luid(path.source_adapter_id),
            id: path.source_id,
            Anonymous: DISPLAYCONFIG_PATH_SOURCE_INFO_0 {
                modeInfoIdx: path.source_mode_info,
            },
            statusFlags: path.source_status_flags,
        },
        targetInfo: DISPLAYCONFIG_PATH_TARGET_INFO {
            adapterId: luid(path.target_adapter_id),
            id: path.target_id,
            Anonymous: DISPLAYCONFIG_PATH_TARGET_INFO_0 {
                modeInfoIdx: path.target_mode_info,
            },
            outputTechnology: DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY(path.output_technology),
            rotation: DISPLAYCONFIG_ROTATION(i32_from_u32(path.rotation, "rotation")?),
            scaling: DISPLAYCONFIG_SCALING(i32_from_u32(path.scaling, "scaling")?),
            refreshRate: display_rational(path.refresh_rate),
            scanLineOrdering: DISPLAYCONFIG_SCANLINE_ORDERING(i32_from_u32(
                path.scan_line_ordering,
                "scan-line ordering",
            )?),
            targetAvailable: BOOL::from(path.target_available),
            statusFlags: path.target_status_flags,
        },
        flags: path.flags,
    })
}

fn mode_record_to_native(mode: &ModeRecord) -> Result<DISPLAYCONFIG_MODE_INFO, AppError> {
    let (info_type, value) = match mode.kind {
        ModeRecordKind::Source(source) => (
            DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
            DISPLAYCONFIG_MODE_INFO_0 {
                sourceMode: DISPLAYCONFIG_SOURCE_MODE {
                    width: source.width,
                    height: source.height,
                    pixelFormat: DISPLAYCONFIG_PIXELFORMAT(i32_from_u32(
                        source.pixel_format,
                        "pixel format",
                    )?),
                    position: POINTL {
                        x: source.position.x,
                        y: source.position.y,
                    },
                },
            },
        ),
        ModeRecordKind::Target(target) => (
            DISPLAYCONFIG_MODE_INFO_TYPE_TARGET,
            DISPLAYCONFIG_MODE_INFO_0 {
                targetMode: DISPLAYCONFIG_TARGET_MODE {
                    targetVideoSignalInfo: DISPLAYCONFIG_VIDEO_SIGNAL_INFO {
                        pixelRate: target.pixel_rate,
                        hSyncFreq: display_rational(target.horizontal_sync_frequency),
                        vSyncFreq: display_rational(target.vertical_sync_frequency),
                        activeSize: region(target.active_size),
                        totalSize: region(target.total_size),
                        Anonymous: DISPLAYCONFIG_VIDEO_SIGNAL_INFO_0 {
                            videoStandard: target.video_standard,
                        },
                        scanLineOrdering: DISPLAYCONFIG_SCANLINE_ORDERING(i32_from_u32(
                            target.scan_line_ordering,
                            "target scan-line ordering",
                        )?),
                    },
                },
            },
        ),
        ModeRecordKind::DesktopImage(desktop) => (
            DISPLAYCONFIG_MODE_INFO_TYPE_DESKTOP_IMAGE,
            DISPLAYCONFIG_MODE_INFO_0 {
                desktopImageInfo: DISPLAYCONFIG_DESKTOP_IMAGE_INFO {
                    PathSourceSize: POINTL {
                        x: i32_from_u32(
                            desktop.path_source_size.width,
                            "desktop path source width",
                        )?,
                        y: i32_from_u32(
                            desktop.path_source_size.height,
                            "desktop path source height",
                        )?,
                    },
                    DesktopImageRegion: rectl(desktop.desktop_image_region),
                    DesktopImageClip: rectl(desktop.desktop_image_clip),
                },
            },
        ),
    };

    Ok(DISPLAYCONFIG_MODE_INFO {
        infoType: info_type,
        id: mode.id,
        adapterId: luid(mode.adapter_id),
        Anonymous: value,
    })
}

fn validate_native_configuration(native: &NativeConfiguration) -> Result<(), AppError> {
    set_display_config(native, SDC_VALIDATE, "SetDisplayConfig validation")
}

fn apply_native_configuration(native: &NativeConfiguration) -> Result<(), AppError> {
    set_display_config(native, SDC_APPLY, "SetDisplayConfig apply")
}

// SDC_ALLOW_CHANGES is left out on purpose. With it Windows says yes to anything, even a refresh
// rate the monitor does not have, and then picks something else.
fn set_display_config(
    native: &NativeConfiguration,
    action: SET_DISPLAY_CONFIG_FLAGS,
    operation: &str,
) -> Result<(), AppError> {
    let flags = action
        | SDC_USE_SUPPLIED_DISPLAY_CONFIG
        | match native.awareness {
            Awareness::Plain => SET_DISPLAY_CONFIG_FLAGS(0),
            Awareness::VirtualModes => SDC_VIRTUAL_MODE_AWARE,
            Awareness::VirtualRefreshRates => {
                SDC_VIRTUAL_MODE_AWARE | SDC_VIRTUAL_REFRESH_RATE_AWARE
            }
        };
    // SAFETY: Both slices contain repr(C) structures owned for the duration of the call.
    let status = unsafe { SetDisplayConfig(Some(&native.paths), Some(&native.modes), flags) };
    ensure_long_success(operation, status)
}

/// Undoes a switch that failed, without looking at what became of the monitors.
///
/// The caller puts the desktop back too, but that is refused while the monitors are not the same as
/// before. Only this brings back one that the switch itself turned off.
fn undo_at_once(undo: &WindowsDisplaySnapshot) {
    let undone = native_from_snapshot(undo, Awareness::of(undo))
        .and_then(|native| apply_native_configuration(&native));
    if let Err(error) = undone {
        tracing::warn!(%error, "could not undo the switch at once");
    }
}

fn scaling_for_profile(scaling: ScalingMode) -> Result<u32, AppError> {
    match scaling {
        ScalingMode::Stretch => Ok(DISPLAYCONFIG_SCALING_STRETCHED.0 as u32),
        ScalingMode::Fit => Ok(DISPLAYCONFIG_SCALING_ASPECTRATIOCENTEREDMAX.0 as u32),
        ScalingMode::Native => Ok(DISPLAYCONFIG_SCALING_IDENTITY.0 as u32),
        ScalingMode::Fill => Err(AppError::unsupported(
            "unsupported_scaling",
            "Windows DisplayConfig cannot request crop/fill scaling in v0.1.",
        )),
        ScalingMode::Integer => Err(AppError::unsupported(
            "unsupported_scaling",
            "Windows DisplayConfig cannot request integer scaling in v0.1.",
        )),
    }
}

fn unsupported_mode(label: &str, size: Size, refresh: Option<u32>) -> AppError {
    let refresh = refresh
        .map(|value| format!(" at {value} mHz"))
        .unwrap_or_default();
    AppError::validation(
        "unsupported_display_mode",
        format!(
            "The requested {label} {}x{}{refresh} was not returned by Windows mode enumeration.",
            size.width, size.height
        ),
    )
}

fn path_target_key(path: &PathRecord) -> TargetKey {
    TargetKey {
        adapter_id: path.target_adapter_id,
        target_id: path.target_id,
    }
}

fn adapter_luid(value: LUID) -> AdapterLuid {
    AdapterLuid {
        low_part: value.LowPart,
        high_part: value.HighPart,
    }
}

fn luid(value: AdapterLuid) -> LUID {
    LUID {
        LowPart: value.low_part,
        HighPart: value.high_part,
    }
}

fn rational(value: DISPLAYCONFIG_RATIONAL) -> Rational {
    Rational::new(value.Numerator, value.Denominator)
}

fn display_rational(value: Rational) -> DISPLAYCONFIG_RATIONAL {
    DISPLAYCONFIG_RATIONAL {
        Numerator: value.numerator,
        Denominator: value.denominator,
    }
}

fn region(value: Size) -> DISPLAYCONFIG_2DREGION {
    DISPLAYCONFIG_2DREGION {
        cx: value.width,
        cy: value.height,
    }
}

fn rect(value: RECTL) -> Rect {
    Rect {
        left: value.left,
        top: value.top,
        right: value.right,
        bottom: value.bottom,
    }
}

fn rectl(value: Rect) -> RECTL {
    RECTL {
        left: value.left,
        top: value.top,
        right: value.right,
        bottom: value.bottom,
    }
}

fn utf16_string(value: &[u16]) -> String {
    let length = value
        .iter()
        .position(|character| *character == 0)
        .unwrap_or(value.len());
    String::from_utf16_lossy(&value[..length])
}

fn ensure_win32_success(operation: &str, status: WIN32_ERROR) -> Result<(), AppError> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(platform_error(operation, i64::from(status.0)))
    }
}

fn ensure_long_success(operation: &str, status: i32) -> Result<(), AppError> {
    if status == 0 {
        Ok(())
    } else {
        Err(platform_error(operation, i64::from(status)))
    }
}

fn platform_error(operation: &str, code: i64) -> AppError {
    AppError::backend(
        "windows_display_config_failed",
        format!("{operation} failed with Windows status {code}."),
        Some(code),
    )
}

fn i32_from_u32(value: u32, field: &str) -> Result<i32, AppError> {
    i32::try_from(value).map_err(|_| {
        AppError::validation(
            "invalid_windows_snapshot",
            format!("The snapshot contains an invalid {field} value."),
        )
    })
}

fn u32_from_i32(value: i32, field: &str) -> Result<u32, AppError> {
    u32::try_from(value).map_err(|_| {
        AppError::backend(
            "invalid_display_config_value",
            format!("Windows returned a negative {field}."),
            None,
        )
    })
}

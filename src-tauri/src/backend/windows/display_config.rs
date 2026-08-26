use std::mem::size_of;

use async_trait::async_trait;
use chrono::Utc;
use windows::{
    Win32::{
        Devices::Display::{
            DISPLAYCONFIG_2DREGION, DISPLAYCONFIG_DESKTOP_IMAGE_INFO,
            DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_MODE_INFO_0,
            DISPLAYCONFIG_MODE_INFO_TYPE_DESKTOP_IMAGE, DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
            DISPLAYCONFIG_MODE_INFO_TYPE_TARGET, DISPLAYCONFIG_PATH_INFO,
            DISPLAYCONFIG_PATH_SOURCE_INFO, DISPLAYCONFIG_PATH_SOURCE_INFO_0,
            DISPLAYCONFIG_PATH_TARGET_INFO, DISPLAYCONFIG_PATH_TARGET_INFO_0,
            DISPLAYCONFIG_PIXELFORMAT, DISPLAYCONFIG_RATIONAL, DISPLAYCONFIG_ROTATION,
            DISPLAYCONFIG_SCALING, DISPLAYCONFIG_SCALING_ASPECTRATIOCENTEREDMAX,
            DISPLAYCONFIG_SCALING_IDENTITY, DISPLAYCONFIG_SCALING_STRETCHED,
            DISPLAYCONFIG_SCANLINE_ORDERING, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
            DISPLAYCONFIG_SOURCE_MODE, DISPLAYCONFIG_TARGET_DEVICE_NAME, DISPLAYCONFIG_TARGET_MODE,
            DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY, DISPLAYCONFIG_VIDEO_SIGNAL_INFO,
            DISPLAYCONFIG_VIDEO_SIGNAL_INFO_0, DisplayConfigGetDeviceInfo,
            GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QDC_VIRTUAL_MODE_AWARE,
            QueryDisplayConfig, SDC_ALLOW_CHANGES, SDC_APPLY, SDC_USE_SUPPLIED_DISPLAY_CONFIG,
            SDC_VALIDATE, SDC_VIRTUAL_MODE_AWARE, SET_DISPLAY_CONFIG_FLAGS, SetDisplayConfig,
        },
        Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LUID, POINTL, RECTL, WIN32_ERROR},
        Graphics::Gdi::{DEVMODEW, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplaySettingsW},
    },
    core::{BOOL, PCWSTR},
};

use super::conversion::{
    AdapterLuid, DesktopImageMode, ModeCandidate, ModeRecord, ModeRecordKind, PathRecord, Point,
    Rational, Rect, Size, SourceMode, TargetKey, TargetMode, TargetRecord, WindowsDisplaySnapshot,
    apply_mode_to_target, millihertz, select_mode, unrelated_paths_preserved,
};
use crate::{
    backend::DisplayBackend,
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
const REFRESH_VERIFICATION_TOLERANCE_MILLIHERTZ: u32 = 100;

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

    async fn snapshot(&self) -> Result<DisplaySnapshot, AppError> {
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
        })
    }

    async fn apply(&self, profile: &GameProfile) -> Result<(), AppError> {
        let capabilities = Self::capabilities_value();
        profile.validate(&capabilities)?;

        let original = capture_snapshot()?;
        let target = original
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
        add_current_target_mode(&original, target.key, &mut enumerated_modes);
        deduplicate_modes(&mut enumerated_modes);

        let output_size = Size::new(
            profile.display_settings.output_resolution.width,
            profile.display_settings.output_resolution.height,
        );
        let game_size = Size::new(
            profile.display_settings.game_resolution.width,
            profile.display_settings.game_resolution.height,
        );

        if !enumerated_modes.iter().any(|mode| mode.size == game_size) {
            return Err(unsupported_mode(
                "game resolution",
                game_size,
                profile.display_settings.refresh_rate_millihertz,
            ));
        }

        let selected_output = select_requested_output_mode(
            &enumerated_modes,
            output_size,
            profile.display_settings.refresh_rate_millihertz,
            current_refresh_millihertz(&original, target.key),
        )
        .ok_or_else(|| {
            unsupported_mode(
                "output mode",
                output_size,
                profile.display_settings.refresh_rate_millihertz,
            )
        })?;

        let mut desired =
            apply_mode_to_target(&original, &target.stable_id, game_size, selected_output)
                .map_err(|error| {
                    AppError::validation(
                        "invalid_display_topology",
                        format!("Could not build the requested Windows display topology: {error}"),
                    )
                })?;
        let scaling = scaling_for_profile(profile.display_settings.scaling_mode)?;
        let desired_path = desired
            .paths
            .iter_mut()
            .find(|path| path_target_key(path) == target.key)
            .ok_or_else(|| {
                AppError::validation(
                    "display_target_not_found",
                    "The selected Windows display path disappeared while applying the profile.",
                )
            })?;
        desired_path.scaling = scaling;

        let desired_native = native_from_snapshot(&desired)?;
        validate_native_configuration(&desired_native, true)?;
        if let Err(apply_error) = apply_native_configuration(&desired_native, true) {
            return rollback_after_failure(&original, apply_error);
        }

        let verification = verify_applied_mode(
            &original,
            &target.stable_id,
            game_size,
            selected_output.size,
            millihertz(selected_output.refresh_rate).ok_or_else(|| {
                AppError::validation(
                    "invalid_refresh_rate",
                    "The selected Windows refresh rate could not be represented in millihertz.",
                )
            })?,
        );
        if let Err(verification_error) = verification {
            return rollback_after_failure(&original, verification_error);
        }

        Ok(())
    }

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        snapshot.validate()?;
        if snapshot.backend_id != BACKEND_ID {
            return Err(AppError::validation(
                "wrong_snapshot_backend",
                format!(
                    "Expected a {BACKEND_ID} snapshot, but received {}.",
                    snapshot.backend_id
                ),
            ));
        }

        let snapshot: WindowsDisplaySnapshot = serde_json::from_value(snapshot.payload.clone())
            .map_err(|error| {
                AppError::validation(
                    "invalid_windows_snapshot",
                    format!("The Windows DisplayConfig snapshot is invalid: {error}"),
                )
            })?;
        let native = native_from_snapshot(&snapshot)?;
        validate_native_configuration(&native, false)?;
        apply_native_configuration(&native, false)
    }
}

struct NativeConfiguration {
    paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
}

fn query_active_configuration() -> Result<NativeConfiguration, AppError> {
    let flags = QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_MODE_AWARE;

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
        return Ok(NativeConfiguration { paths, modes });
    }

    Err(platform_error(
        "QueryDisplayConfig",
        i64::from(ERROR_INSUFFICIENT_BUFFER.0),
    ))
}

fn capture_snapshot() -> Result<WindowsDisplaySnapshot, AppError> {
    let native = query_active_configuration()?;
    snapshot_from_native(&native)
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
        modes.push(ModeCandidate::new(
            mode.dmPelsWidth,
            mode.dmPelsHeight,
            Rational::new(mode.dmDisplayFrequency, 1),
        ));
    }

    deduplicate_modes(&mut modes);
    modes
}

fn deduplicate_modes(modes: &mut Vec<ModeCandidate>) {
    modes.sort_by_key(|mode| {
        (
            mode.size.width,
            mode.size.height,
            millihertz(mode.refresh_rate).unwrap_or(0),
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
    let primary = source_mode(snapshot, path)
        .is_some_and(|mode| mode.position.x == 0 && mode.position.y == 0);

    Ok(Display {
        id: target.stable_id.clone(),
        name: target.friendly_name.clone(),
        current_mode,
        available_modes,
        primary,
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

fn verify_applied_mode(
    original: &WindowsDisplaySnapshot,
    stable_id: &str,
    expected_source_size: Size,
    expected_target_size: Size,
    expected_refresh_millihertz: u32,
) -> Result<(), AppError> {
    let current = capture_snapshot()?;
    if !unrelated_paths_preserved(original, &current, stable_id) {
        return Err(AppError::backend(
            "unrelated_display_topology_changed",
            "Windows changed an unrelated display path while applying the selected profile.",
            None,
        ));
    }
    let target = current
        .targets
        .iter()
        .find(|target| target.stable_id.eq_ignore_ascii_case(stable_id))
        .ok_or_else(|| {
            AppError::backend(
                "display_mode_verification_failed",
                "The target display disappeared after SetDisplayConfig applied the profile.",
                None,
            )
        })?;
    let path = current
        .paths
        .iter()
        .find(|path| path_target_key(path) == target.key)
        .ok_or_else(|| {
            AppError::backend(
                "display_mode_verification_failed",
                "The target display path disappeared after SetDisplayConfig applied the profile.",
                None,
            )
        })?;
    let source = source_mode(&current, path).ok_or_else(|| {
        AppError::backend(
            "display_mode_verification_failed",
            "Windows did not report the applied source mode.",
            None,
        )
    })?;
    let target_mode = current_target_mode(&current, target.key).ok_or_else(|| {
        AppError::backend(
            "display_mode_verification_failed",
            "Windows did not report the applied target mode.",
            None,
        )
    })?;
    let actual_refresh = millihertz(target_mode.refresh_rate).ok_or_else(|| {
        AppError::backend(
            "display_mode_verification_failed",
            "Windows reported an invalid applied refresh rate.",
            None,
        )
    })?;
    let refresh_difference = actual_refresh.abs_diff(expected_refresh_millihertz);

    if Size::new(source.width, source.height) != expected_source_size
        || target_mode.size != expected_target_size
        || refresh_difference > REFRESH_VERIFICATION_TOLERANCE_MILLIHERTZ
    {
        return Err(AppError::backend(
            "display_mode_verification_failed",
            format!(
                "Windows applied source {}x{}, target {}x{} at {} mHz instead of source {}x{}, target {}x{} at {} mHz.",
                source.width,
                source.height,
                target_mode.size.width,
                target_mode.size.height,
                actual_refresh,
                expected_source_size.width,
                expected_source_size.height,
                expected_target_size.width,
                expected_target_size.height,
                expected_refresh_millihertz,
            ),
            None,
        ));
    }

    Ok(())
}

fn native_from_snapshot(
    snapshot: &WindowsDisplaySnapshot,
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
    Ok(NativeConfiguration { paths, modes })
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

fn validate_native_configuration(
    native: &NativeConfiguration,
    allow_changes: bool,
) -> Result<(), AppError> {
    let mut flags = SDC_VALIDATE | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_VIRTUAL_MODE_AWARE;
    if allow_changes {
        flags |= SDC_ALLOW_CHANGES;
    }
    set_display_config(native, flags, "SetDisplayConfig validation")
}

fn apply_native_configuration(
    native: &NativeConfiguration,
    allow_changes: bool,
) -> Result<(), AppError> {
    let mut flags = SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_VIRTUAL_MODE_AWARE;
    if allow_changes {
        flags |= SDC_ALLOW_CHANGES;
    }
    set_display_config(native, flags, "SetDisplayConfig apply")
}

fn set_display_config(
    native: &NativeConfiguration,
    flags: SET_DISPLAY_CONFIG_FLAGS,
    operation: &str,
) -> Result<(), AppError> {
    // SAFETY: Both slices contain repr(C) structures owned for the duration of the call.
    let status = unsafe { SetDisplayConfig(Some(&native.paths), Some(&native.modes), flags) };
    ensure_long_success(operation, status)
}

fn rollback_after_failure(
    original: &WindowsDisplaySnapshot,
    original_error: AppError,
) -> Result<(), AppError> {
    let rollback_result = native_from_snapshot(original)
        .and_then(|native| apply_native_configuration(&native, false));
    match rollback_result {
        Ok(()) => Err(original_error),
        Err(rollback_error) => Err(AppError::backend(
            "display_apply_and_rollback_failed",
            format!(
                "{} Immediate DisplayConfig rollback also failed: {}",
                original_error, rollback_error
            ),
            original_error.platform_code,
        )),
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

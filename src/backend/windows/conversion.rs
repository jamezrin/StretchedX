use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::error::AppError;

const SCALING_IDENTITY: u32 = 1;
const SCAN_LINE_PROGRESSIVE: u32 = 1;
const VIDEO_STANDARD_OTHER: u32 = 255;
const PATH_ACTIVE: u32 = 0x0000_0001;
const ROTATE_90: u32 = 2;
const ROTATE_270: u32 = 4;
const PATH_SUPPORT_VIRTUAL_MODE: u32 = 0x0000_0008;
const VIRTUAL_MODE_INDEX_INVALID: u32 = 0xffff;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterLuid {
    pub low_part: u32,
    pub high_part: i32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetKey {
    pub adapter_id: AdapterLuid,
    pub target_id: u32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rational {
    pub numerator: u32,
    pub denominator: u32,
}

impl Rational {
    pub const fn new(numerator: u32, denominator: u32) -> Self {
        Self {
            numerator,
            denominator,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    const fn is_valid(self) -> bool {
        self.width > 0 && self.height > 0
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeCandidate {
    pub size: Size,
    pub refresh_rate: Rational,
    #[serde(default)]
    pub refresh_precision: RefreshPrecision,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RefreshPrecision {
    #[default]
    Exact,
    Nominal,
}

impl ModeCandidate {
    pub const fn new(width: u32, height: u32, refresh_rate: Rational) -> Self {
        Self {
            size: Size::new(width, height),
            refresh_rate,
            refresh_precision: RefreshPrecision::Exact,
        }
    }

    pub const fn nominal(width: u32, height: u32, refresh_hertz: u32) -> Self {
        Self {
            size: Size::new(width, height),
            refresh_rate: Rational::new(refresh_hertz, 1),
            refresh_precision: RefreshPrecision::Nominal,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PathRecord {
    pub source_adapter_id: AdapterLuid,
    pub source_id: u32,
    /// Raw DisplayConfig source mode union value, retained losslessly for restoration.
    pub source_mode_info: u32,
    pub source_status_flags: u32,
    pub target_adapter_id: AdapterLuid,
    pub target_id: u32,
    /// Raw DisplayConfig target mode union value, retained losslessly for restoration.
    pub target_mode_info: u32,
    pub output_technology: i32,
    pub rotation: u32,
    pub scaling: u32,
    pub refresh_rate: Rational,
    pub scan_line_ordering: u32,
    pub target_available: bool,
    pub target_status_flags: u32,
    pub flags: u32,
}

impl PathRecord {
    fn target_key(&self) -> TargetKey {
        TargetKey {
            adapter_id: self.target_adapter_id,
            target_id: self.target_id,
        }
    }

    pub fn source_mode_index(&self) -> Option<usize> {
        self.mode_index(self.source_mode_info)
    }

    pub fn target_mode_index(&self) -> Option<usize> {
        self.mode_index(self.target_mode_info)
    }

    pub fn clone_group_id(&self) -> Option<u16> {
        if self.flags & PATH_SUPPORT_VIRTUAL_MODE == 0 {
            return None;
        }
        let id = self.source_mode_info as u16;
        (id != VIRTUAL_MODE_INDEX_INVALID as u16).then_some(id)
    }

    pub fn desktop_image_index(&self) -> Option<usize> {
        if self.flags & PATH_SUPPORT_VIRTUAL_MODE == 0 {
            return None;
        }
        let index = self.target_mode_info & VIRTUAL_MODE_INDEX_INVALID;
        (index != VIRTUAL_MODE_INDEX_INVALID).then_some(index as usize)
    }

    fn mode_index(&self, raw_mode_info: u32) -> Option<usize> {
        let index = if self.flags & PATH_SUPPORT_VIRTUAL_MODE == 0 {
            raw_mode_info
        } else {
            raw_mode_info >> 16
        };
        let invalid = if self.flags & PATH_SUPPORT_VIRTUAL_MODE == 0 {
            u32::MAX
        } else {
            VIRTUAL_MODE_INDEX_INVALID
        };

        (index != invalid).then_some(index as usize)
    }

    fn set_target_mode_index(&mut self, index: usize) -> Result<(), ConversionError> {
        if self.flags & PATH_SUPPORT_VIRTUAL_MODE == 0 {
            self.target_mode_info =
                u32::try_from(index).map_err(|_| ConversionError::InvalidMode)?;
        } else {
            let index = u32::try_from(index).map_err(|_| ConversionError::InvalidMode)?;
            if index >= VIRTUAL_MODE_INDEX_INVALID {
                return Err(ConversionError::InvalidMode);
            }
            self.target_mode_info =
                (self.target_mode_info & VIRTUAL_MODE_INDEX_INVALID) | (index << 16);
        }

        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeRecord {
    pub adapter_id: AdapterLuid,
    pub id: u32,
    pub kind: ModeRecordKind,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum ModeRecordKind {
    Source(SourceMode),
    Target(TargetMode),
    DesktopImage(DesktopImageMode),
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceMode {
    pub width: u32,
    pub height: u32,
    pub pixel_format: u32,
    pub position: Point,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetMode {
    pub pixel_rate: u64,
    pub horizontal_sync_frequency: Rational,
    pub vertical_sync_frequency: Rational,
    pub active_size: Size,
    pub total_size: Size,
    pub video_standard: u32,
    pub scan_line_ordering: u32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopImageMode {
    pub path_source_size: Size,
    pub desktop_image_region: Rect,
    pub desktop_image_clip: Rect,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetRecord {
    pub key: TargetKey,
    pub stable_id: String,
    pub friendly_name: String,
    pub monitor_device_path: String,
    pub source_device_name: String,
}

/// Serializable representation of every active path and referenced mode returned by CCD.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowsDisplaySnapshot {
    #[serde(default)]
    pub virtual_refresh_rate_aware: bool,
    pub paths: Vec<PathRecord>,
    pub modes: Vec<ModeRecord>,
    pub targets: Vec<TargetRecord>,
}

#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ConversionError {
    #[error("the selected display target is not present in the active topology")]
    TargetNotFound,
    #[error("the selected display path has no valid source mode")]
    SourceModeNotFound,
    #[error("the selected source mode is shared by a cloned display path")]
    SharedSourceMode,
    #[error("the selected monitor is turned to portrait, which Stretched X cannot switch yet")]
    PortraitTarget,
    #[error("the selected display mode is invalid")]
    InvalidMode,
    #[error("the connected monitor set differs from the saved snapshot")]
    ChangedMonitorSet,
    #[error("the display topology cannot be mapped unambiguously")]
    AmbiguousTopology,
    #[error("virtual refresh-rate awareness differs from the saved snapshot")]
    VirtualRefreshAwarenessChanged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestorePreparation {
    AlreadyRestored,
    Apply(WindowsDisplaySnapshot),
}

/// Produces a stable, case-insensitive profile identifier from the CCD monitor path.
pub fn stable_target_id(monitor_device_path: &str) -> Option<String> {
    let path = monitor_device_path.trim();
    (!path.is_empty()).then(|| format!("windows:{}", path.to_lowercase()))
}

/// Converts a DisplayConfig rational refresh rate to rounded integer millihertz.
pub fn millihertz(refresh_rate: Rational) -> Option<u32> {
    if refresh_rate.denominator == 0 {
        return None;
    }

    let numerator = u64::from(refresh_rate.numerator).checked_mul(1_000)?;
    let rounded = numerator.checked_add(u64::from(refresh_rate.denominator) / 2)?
        / u64::from(refresh_rate.denominator);
    u32::try_from(rounded).ok()
}

/// Selects only an exact resolution and millihertz pair returned by enumeration.
pub fn select_mode(
    modes: &[ModeCandidate],
    requested_size: Size,
    requested_refresh_millihertz: u32,
) -> Option<ModeCandidate> {
    let requested = Rational::new(requested_refresh_millihertz, 1_000);
    modes
        .iter()
        .copied()
        .filter(|mode| mode.size == requested_size && mode_refresh_matches(*mode, requested))
        .min_by_key(|mode| match mode.refresh_precision {
            RefreshPrecision::Exact => 0,
            RefreshPrecision::Nominal => 1,
        })
}

/// Matches exact CCD rationals exactly and GDI nominal rates by their rounded whole-Hz bucket.
pub fn mode_refresh_matches(expected: ModeCandidate, actual: Rational) -> bool {
    let Some(expected_millihertz) = millihertz(expected.refresh_rate) else {
        return false;
    };
    let Some(actual_millihertz) = millihertz(actual) else {
        return false;
    };

    match expected.refresh_precision {
        RefreshPrecision::Exact => expected_millihertz == actual_millihertz,
        RefreshPrecision::Nominal => {
            rounded_hertz(expected_millihertz) == rounded_hertz(actual_millihertz)
        }
    }
}

/// Swaps a listed whole-number rate for the monitor's own one, such as 119.998 Hz for 120 Hz.
/// Windows lists the first and only accepts the second.
pub fn with_exact_refresh(
    mode: ModeCandidate,
    requested_millihertz: Option<u32>,
    exact_modes: &[ModeCandidate],
) -> ModeCandidate {
    if mode.refresh_precision == RefreshPrecision::Exact {
        return mode;
    }
    let Some(wanted) = requested_millihertz.or_else(|| millihertz(mode.refresh_rate)) else {
        return mode;
    };

    exact_modes
        .iter()
        .filter(|exact| exact.size == mode.size)
        .filter_map(|exact| Some((millihertz(exact.refresh_rate)?.abs_diff(wanted), *exact)))
        .filter(|(distance, _)| *distance < 1_000)
        .min_by_key(|(distance, _)| *distance)
        .map_or(mode, |(_, exact)| exact)
}

/// Windows drops the scaling by itself when the picture already fits, so it is not asked for.
pub fn scaling_for_sizes(requested: u32, source_size: Size, output_size: Size) -> u32 {
    if source_size == output_size {
        SCALING_IDENTITY
    } else {
        requested
    }
}

/// The error for settings that Windows turned down before anything was changed.
pub fn refused_switch(game_size: Size, output: ModeCandidate, platform_code: i64) -> AppError {
    let rate = millihertz(output.refresh_rate)
        .map(|rate| format!(" at {} Hz", rounded_hertz(rate)))
        .unwrap_or_default();
    AppError::backend(
        "windows_refused_display_mode",
        format!(
            "Windows does not accept a {} × {} game on a {} × {} signal{rate} for this monitor. The screen was not changed.",
            game_size.width, game_size.height, output.size.width, output.size.height,
        ),
        Some(platform_code),
    )
}

/// Windows refused a game size that it does not list for the monitor either.
pub fn refused_unlisted_size(game_size: Size, platform_code: i64) -> AppError {
    AppError::backend(
        "unlisted_game_size",
        format!(
            "Windows does not list {} × {} for this monitor, and does not accept it. The screen was not changed.",
            game_size.width, game_size.height,
        ),
        Some(platform_code),
    )
}

fn rounded_hertz(millihertz: u32) -> u32 {
    millihertz.saturating_add(500) / 1_000
}

pub fn native_scaling_sizes_valid(source_size: Size, output_size: Size, native: bool) -> bool {
    !native || source_size == output_size
}

/// Rebinds persisted runtime identifiers to the current devices using monitor device paths.
pub fn prepare_restore(
    saved: &WindowsDisplaySnapshot,
    current: &WindowsDisplaySnapshot,
) -> Result<RestorePreparation, ConversionError> {
    if saved.virtual_refresh_rate_aware != current.virtual_refresh_rate_aware {
        return Err(ConversionError::VirtualRefreshAwarenessChanged);
    }
    if saved.targets.len() != current.targets.len()
        || saved.paths.len() != current.paths.len()
        || saved.targets.len() != saved.paths.len()
    {
        return Err(ConversionError::ChangedMonitorSet);
    }
    if !monitor_identities_unique(&saved.targets)
        || !monitor_identities_unique(&current.targets)
        || !mode_identifiers_unique(&saved.modes)
        || !mode_identifiers_unique(&current.modes)
        || !all_modes_referenced(saved)
        || !all_modes_referenced(current)
    {
        return Err(ConversionError::AmbiguousTopology);
    }

    let mut mappings = Vec::with_capacity(saved.targets.len());
    for saved_target in &saved.targets {
        let saved_monitor_identity =
            monitor_identity(saved_target).ok_or(ConversionError::AmbiguousTopology)?;
        let current_matches = current
            .targets
            .iter()
            .filter(|target| monitor_identity(target).as_deref() == Some(&saved_monitor_identity))
            .collect::<Vec<_>>();
        let [current_target] = current_matches.as_slice() else {
            return Err(ConversionError::ChangedMonitorSet);
        };
        let saved_path = unique_path_for_target(saved, saved_target.key)?;
        let current_path = unique_path_for_target(current, current_target.key)?;
        mappings.push(RuntimeMapping {
            old_target: saved_target.key,
            new_target: current_target.key,
            old_source_adapter: saved_path.source_adapter_id,
            old_source_id: saved_path.source_id,
            new_source_adapter: current_path.source_adapter_id,
            new_source_id: current_path.source_id,
            current_target: (*current_target).clone(),
        });
    }

    let mut remapped = saved.clone();
    for path in &mut remapped.paths {
        let mapping = mapping_for_target(&mappings, path.target_key())?;
        path.source_adapter_id = mapping.new_source_adapter;
        path.source_id = mapping.new_source_id;
        path.target_adapter_id = mapping.new_target.adapter_id;
        path.target_id = mapping.new_target.target_id;
    }
    for mode in &mut remapped.modes {
        match mode.kind {
            ModeRecordKind::Source(_) => {
                let source_matches = mappings
                    .iter()
                    .filter(|mapping| {
                        mapping.old_source_adapter == mode.adapter_id
                            && mapping.old_source_id == mode.id
                    })
                    .collect::<Vec<_>>();
                let Some(first) = source_matches.first() else {
                    return Err(ConversionError::AmbiguousTopology);
                };
                if source_matches.iter().any(|mapping| {
                    mapping.new_source_adapter != first.new_source_adapter
                        || mapping.new_source_id != first.new_source_id
                }) {
                    return Err(ConversionError::AmbiguousTopology);
                }
                mode.adapter_id = first.new_source_adapter;
                mode.id = first.new_source_id;
            }
            ModeRecordKind::Target(_) | ModeRecordKind::DesktopImage(_) => {
                let mapping =
                    unique_mapping_for_old_target_identity(&mappings, mode.adapter_id, mode.id)?;
                mode.adapter_id = mapping.new_target.adapter_id;
                mode.id = mapping.new_target.target_id;
            }
        }
    }
    remapped.targets = mappings
        .iter()
        .map(|mapping| mapping.current_target.clone())
        .collect();

    if !mode_identifiers_unique(&remapped.modes) || !all_modes_referenced(&remapped) {
        return Err(ConversionError::AmbiguousTopology);
    }
    if exact_topology_semantics_equal(&remapped, current) {
        Ok(RestorePreparation::AlreadyRestored)
    } else {
        Ok(RestorePreparation::Apply(remapped))
    }
}

/// What undoes a switch from `current`, where `saved` is the desktop to go back to. An error means
/// that nothing would, so the screen must not be changed.
pub fn undoing(
    saved: &WindowsDisplaySnapshot,
    current: &WindowsDisplaySnapshot,
) -> Result<WindowsDisplaySnapshot, ConversionError> {
    Ok(match prepare_restore(saved, current)? {
        // The same desktop, by the names that Windows has for it now.
        RestorePreparation::AlreadyRestored => current.clone(),
        RestorePreparation::Apply(remapped) => remapped,
    })
}

#[derive(Clone, Debug)]
struct RuntimeMapping {
    old_target: TargetKey,
    new_target: TargetKey,
    old_source_adapter: AdapterLuid,
    old_source_id: u32,
    new_source_adapter: AdapterLuid,
    new_source_id: u32,
    current_target: TargetRecord,
}

fn monitor_identity(target: &TargetRecord) -> Option<String> {
    let path = target.monitor_device_path.trim();
    (!path.is_empty()).then(|| path.to_lowercase())
}

fn monitor_identities_unique(targets: &[TargetRecord]) -> bool {
    targets.iter().enumerate().all(|(index, target)| {
        let Some(identity) = monitor_identity(target) else {
            return false;
        };
        targets[index + 1..]
            .iter()
            .all(|other| monitor_identity(other).as_deref() != Some(&identity))
    })
}

fn unique_path_for_target(
    snapshot: &WindowsDisplaySnapshot,
    key: TargetKey,
) -> Result<&PathRecord, ConversionError> {
    let paths = snapshot
        .paths
        .iter()
        .filter(|path| path.target_key() == key)
        .collect::<Vec<_>>();
    let [path] = paths.as_slice() else {
        return Err(ConversionError::AmbiguousTopology);
    };
    Ok(path)
}

fn mapping_for_target(
    mappings: &[RuntimeMapping],
    key: TargetKey,
) -> Result<&RuntimeMapping, ConversionError> {
    let matches = mappings
        .iter()
        .filter(|mapping| mapping.old_target == key)
        .collect::<Vec<_>>();
    let [mapping] = matches.as_slice() else {
        return Err(ConversionError::AmbiguousTopology);
    };
    Ok(mapping)
}

fn unique_mapping_for_old_target_identity(
    mappings: &[RuntimeMapping],
    adapter_id: AdapterLuid,
    target_id: u32,
) -> Result<&RuntimeMapping, ConversionError> {
    mapping_for_target(
        mappings,
        TargetKey {
            adapter_id,
            target_id,
        },
    )
}

fn all_modes_referenced(snapshot: &WindowsDisplaySnapshot) -> bool {
    let mut referenced = vec![false; snapshot.modes.len()];
    for path in &snapshot.paths {
        let Some(source_index) = path.source_mode_index() else {
            return false;
        };
        let Some(ModeRecord {
            adapter_id,
            id,
            kind: ModeRecordKind::Source(_),
        }) = snapshot.modes.get(source_index)
        else {
            return false;
        };
        if *adapter_id != path.source_adapter_id || *id != path.source_id {
            return false;
        }
        referenced[source_index] = true;

        if let Some(target_index) = path.target_mode_index() {
            let Some(ModeRecord {
                adapter_id,
                id,
                kind: ModeRecordKind::Target(_),
            }) = snapshot.modes.get(target_index)
            else {
                return false;
            };
            if *adapter_id != path.target_adapter_id || *id != path.target_id {
                return false;
            }
            referenced[target_index] = true;
        }
        if let Some(desktop_index) = path.desktop_image_index() {
            let Some(ModeRecord {
                adapter_id,
                id,
                kind: ModeRecordKind::DesktopImage(_),
            }) = snapshot.modes.get(desktop_index)
            else {
                return false;
            };
            if *adapter_id != path.target_adapter_id || *id != path.target_id {
                return false;
            }
            referenced[desktop_index] = true;
        }
    }
    referenced.into_iter().all(|value| value)
}

pub fn exact_topology_semantics_equal(
    expected: &WindowsDisplaySnapshot,
    actual: &WindowsDisplaySnapshot,
) -> bool {
    expected.virtual_refresh_rate_aware == actual.virtual_refresh_rate_aware
        && expected.targets == actual.targets
        && expected.paths.len() == actual.paths.len()
        && expected.modes.len() == actual.modes.len()
        && all_modes_referenced(expected)
        && all_modes_referenced(actual)
        && expected
            .paths
            .iter()
            .zip(&actual.paths)
            .all(|(expected_path, actual_path)| {
                path_fields_equal(expected_path, actual_path)
                    && referenced_mode(expected, expected_path.source_mode_index())
                        == referenced_mode(actual, actual_path.source_mode_index())
                    && referenced_mode(expected, expected_path.target_mode_index())
                        == referenced_mode(actual, actual_path.target_mode_index())
                    && referenced_mode(expected, expected_path.desktop_image_index())
                        == referenced_mode(actual, actual_path.desktop_image_index())
            })
}

fn path_fields_equal(expected: &PathRecord, actual: &PathRecord) -> bool {
    expected.source_adapter_id == actual.source_adapter_id
        && expected.source_id == actual.source_id
        && expected.source_status_flags == actual.source_status_flags
        && expected.target_adapter_id == actual.target_adapter_id
        && expected.target_id == actual.target_id
        && expected.output_technology == actual.output_technology
        && expected.rotation == actual.rotation
        && expected.scaling == actual.scaling
        && expected.refresh_rate == actual.refresh_rate
        && expected.scan_line_ordering == actual.scan_line_ordering
        && expected.target_available == actual.target_available
        && expected.target_status_flags == actual.target_status_flags
        && expected.flags == actual.flags
        && expected.clone_group_id() == actual.clone_group_id()
        && expected.source_mode_index().is_some() == actual.source_mode_index().is_some()
        && expected.target_mode_index().is_some() == actual.target_mode_index().is_some()
        && expected.desktop_image_index().is_some() == actual.desktop_image_index().is_some()
}

/// Builds a changed topology while leaving all non-target paths and modes byte-for-byte equal.
pub fn apply_mode_to_target(
    snapshot: &WindowsDisplaySnapshot,
    stable_id: &str,
    source_size: Size,
    selected_output_mode: ModeCandidate,
) -> Result<WindowsDisplaySnapshot, ConversionError> {
    if !source_size.is_valid()
        || !selected_output_mode.size.is_valid()
        || millihertz(selected_output_mode.refresh_rate).is_none()
    {
        return Err(ConversionError::InvalidMode);
    }
    if !mode_identifiers_unique(&snapshot.modes) {
        return Err(ConversionError::InvalidMode);
    }

    let target = snapshot
        .targets
        .iter()
        .find(|target| target.stable_id.eq_ignore_ascii_case(stable_id))
        .ok_or(ConversionError::TargetNotFound)?;
    let path_index = snapshot
        .paths
        .iter()
        .position(|path| path.target_key() == target.key)
        .ok_or(ConversionError::TargetNotFound)?;
    // Windows describes a portrait desktop and the panel's own signal with width and height
    // swapped. Mixing the two would ask for the wrong picture.
    if matches!(snapshot.paths[path_index].rotation, ROTATE_90 | ROTATE_270) {
        return Err(ConversionError::PortraitTarget);
    }
    let source_mode_index = snapshot.paths[path_index]
        .source_mode_index()
        .ok_or(ConversionError::SourceModeNotFound)?;
    let current_source = snapshot
        .modes
        .get(source_mode_index)
        .ok_or(ConversionError::SourceModeNotFound)?;
    let ModeRecordKind::Source(current_source) = &current_source.kind else {
        return Err(ConversionError::SourceModeNotFound);
    };
    let source_size_changed = Size::new(current_source.width, current_source.height) != source_size;
    let selected_path = &snapshot.paths[path_index];
    let source_is_shared = snapshot.paths.iter().enumerate().any(|(index, path)| {
        index != path_index
            && path.source_adapter_id == selected_path.source_adapter_id
            && path.source_id == selected_path.source_id
            && path.source_mode_index() == Some(source_mode_index)
    });
    if source_is_shared && source_size_changed {
        return Err(ConversionError::SharedSourceMode);
    }
    let desktop_mode_index = selected_path.desktop_image_index();
    let desktop_is_shared = desktop_mode_index.is_some_and(|desktop_index| {
        snapshot.paths.iter().enumerate().any(|(index, path)| {
            index != path_index && path.desktop_image_index() == Some(desktop_index)
        })
    });
    if desktop_is_shared && source_size_changed {
        return Err(ConversionError::SharedSourceMode);
    }

    let mut changed = snapshot.clone();
    let source_adapter_id = changed.paths[path_index].source_adapter_id;
    let source_id = changed.paths[path_index].source_id;
    let target_adapter_id = changed.paths[path_index].target_adapter_id;
    let target_id = changed.paths[path_index].target_id;
    let source_mode = changed
        .modes
        .get_mut(source_mode_index)
        .ok_or(ConversionError::SourceModeNotFound)?;

    if source_mode.adapter_id != source_adapter_id || source_mode.id != source_id {
        return Err(ConversionError::SourceModeNotFound);
    }

    let ModeRecordKind::Source(source_mode) = &mut source_mode.kind else {
        return Err(ConversionError::SourceModeNotFound);
    };
    source_mode.width = source_size.width;
    source_mode.height = source_size.height;

    if source_size_changed && let Some(desktop_mode_index) = desktop_mode_index {
        let right = i32::try_from(source_size.width).map_err(|_| ConversionError::InvalidMode)?;
        let bottom = i32::try_from(source_size.height).map_err(|_| ConversionError::InvalidMode)?;
        let desktop_mode = changed
            .modes
            .get_mut(desktop_mode_index)
            .ok_or(ConversionError::InvalidMode)?;
        if desktop_mode.adapter_id != target_adapter_id || desktop_mode.id != target_id {
            return Err(ConversionError::InvalidMode);
        }
        let ModeRecordKind::DesktopImage(desktop_mode) = &mut desktop_mode.kind else {
            return Err(ConversionError::InvalidMode);
        };
        let full_surface = Rect {
            left: 0,
            top: 0,
            right,
            bottom,
        };
        desktop_mode.path_source_size = source_size;
        desktop_mode.desktop_image_region = full_surface;
        desktop_mode.desktop_image_clip = full_surface;
    }

    let target_mode_index = changed.paths[path_index]
        .target_mode_index()
        .or_else(|| {
            changed.modes.iter().position(|mode| {
                mode.adapter_id == target_adapter_id
                    && mode.id == target_id
                    && matches!(mode.kind, ModeRecordKind::Target(_))
            })
        })
        .ok_or(ConversionError::InvalidMode)?;
    let target_mode = changed
        .modes
        .get_mut(target_mode_index)
        .ok_or(ConversionError::InvalidMode)?;
    if target_mode.adapter_id != target_adapter_id || target_mode.id != target_id {
        return Err(ConversionError::InvalidMode);
    }
    let ModeRecordKind::Target(signal) = &mut target_mode.kind else {
        return Err(ConversionError::InvalidMode);
    };
    *signal = signal_for_output(signal, selected_output_mode)?;
    let signal = *signal;

    let path = &mut changed.paths[path_index];
    path.refresh_rate = signal.vertical_sync_frequency;
    path.scan_line_ordering = signal.scan_line_ordering;
    path.set_target_mode_index(target_mode_index)?;

    Ok(changed)
}

/// Describes the wanted output to Windows, which refuses a signal with fields left empty.
///
/// The current signal is kept when it already is the wanted one. Otherwise its blanking is reused:
/// Windows goes by the visible size and the exact refresh rate, and picks the timing itself.
fn signal_for_output(
    current: &TargetMode,
    output: ModeCandidate,
) -> Result<TargetMode, ConversionError> {
    let rate = output.refresh_rate;
    if current.active_size == output.size
        && millihertz(current.vertical_sync_frequency) == millihertz(rate)
    {
        return Ok(*current);
    }

    let total = |total: u32, active: u32, wanted: u32| {
        total
            .checked_sub(active)
            .and_then(|blanking| blanking.checked_add(wanted))
            .ok_or(ConversionError::InvalidMode)
    };
    let total_size = Size::new(
        total(
            current.total_size.width,
            current.active_size.width,
            output.size.width,
        )?,
        total(
            current.total_size.height,
            current.active_size.height,
            output.size.height,
        )?,
    );
    let lines = u64::from(rate.numerator) * u64::from(total_size.height);
    let pixel_rate = lines
        .checked_mul(u64::from(total_size.width))
        .ok_or(ConversionError::InvalidMode)?
        / u64::from(rate.denominator);

    Ok(TargetMode {
        pixel_rate,
        horizontal_sync_frequency: rational_from(lines, u64::from(rate.denominator)),
        vertical_sync_frequency: rate,
        active_size: output.size,
        total_size,
        video_standard: VIDEO_STANDARD_OTHER,
        scan_line_ordering: SCAN_LINE_PROGRESSIVE,
    })
}

/// Fits a fraction into the 32-bit halves Windows uses, giving up precision only when it must.
fn rational_from(mut numerator: u64, mut denominator: u64) -> Rational {
    while numerator > u64::from(u32::MAX) {
        numerator >>= 1;
        denominator >>= 1;
    }
    Rational::new(numerator as u32, denominator.max(1) as u32)
}

fn mode_identifiers_unique(modes: &[ModeRecord]) -> bool {
    modes.iter().enumerate().all(|(index, mode)| {
        modes[index + 1..].iter().all(|other| {
            mode.adapter_id != other.adapter_id
                || mode.id != other.id
                || mode_kind_discriminant(&mode.kind) != mode_kind_discriminant(&other.kind)
        })
    })
}

fn mode_kind_discriminant(kind: &ModeRecordKind) -> u8 {
    match kind {
        ModeRecordKind::Source(_) => 1,
        ModeRecordKind::Target(_) => 2,
        ModeRecordKind::DesktopImage(_) => 3,
    }
}

/// Compares the screens after a switch with what was asked for, and names the first difference
/// that somebody in front of them would see.
///
/// Positions may differ: Windows allows no gaps between monitors, so it moves the others when one
/// becomes smaller. Which monitor is the main one may not. Scaling may differ too, because Windows
/// treats it as a wish that the graphics driver can overrule.
pub fn applied_topology_difference(
    expected: &WindowsDisplaySnapshot,
    actual: &WindowsDisplaySnapshot,
    selected_stable_id: &str,
    selected_output_mode: ModeCandidate,
) -> Option<&'static str> {
    const ACTIVE_MONITORS: &str = "the active monitors";

    if expected.virtual_refresh_rate_aware != actual.virtual_refresh_rate_aware
        || expected.paths.len() != actual.paths.len()
        || expected.modes.len() != actual.modes.len()
        || expected.targets != actual.targets
        || !mode_identifiers_unique(&expected.modes)
        || !mode_identifiers_unique(&actual.modes)
        || !all_modes_referenced(expected)
        || !all_modes_referenced(actual)
    {
        return Some(ACTIVE_MONITORS);
    }
    let Some(selected_target) = expected
        .targets
        .iter()
        .find(|target| target.stable_id.eq_ignore_ascii_case(selected_stable_id))
    else {
        return Some(ACTIVE_MONITORS);
    };

    expected
        .paths
        .iter()
        .zip(&actual.paths)
        .find_map(|(expected_path, actual_path)| {
            if expected_path.target_key() != actual_path.target_key() {
                return Some(ACTIVE_MONITORS);
            }

            let expected_source = referenced_mode(expected, expected_path.source_mode_index());
            let actual_source = referenced_mode(actual, actual_path.source_mode_index());
            if !is_active(expected_path) || !is_active(actual_path) {
                return Some(ACTIVE_MONITORS);
            }

            let selected = expected_path.target_key() == selected_target.key;
            let same_picture = same_mode_ignoring_position(expected_source, actual_source)
                && referenced_mode(expected, expected_path.desktop_image_index())
                    == referenced_mode(actual, actual_path.desktop_image_index());
            let same_output = same_output(
                referenced_mode(expected, expected_path.target_mode_index()),
                referenced_mode(actual, actual_path.target_mode_index()),
                selected.then_some(selected_output_mode),
            );
            let same_rotation = expected_path.rotation == actual_path.rotation;

            if !selected && !(same_picture && same_output && same_rotation) {
                return Some("another monitor");
            }
            if !same_picture {
                return Some("the game resolution");
            }
            if !same_output {
                return Some("the output resolution or refresh rate");
            }
            if !same_rotation {
                return Some("the rotation");
            }

            (is_main_monitor(expected_source) != is_main_monitor(actual_source))
                .then_some("which monitor is the main one")
        })
}

fn same_mode_ignoring_position(expected: Option<&ModeRecord>, actual: Option<&ModeRecord>) -> bool {
    let (Some(expected), Some(actual)) = (expected, actual) else {
        return expected == actual;
    };
    let (ModeRecordKind::Source(expected_mode), ModeRecordKind::Source(actual_mode)) =
        (&expected.kind, &actual.kind)
    else {
        return false;
    };

    expected.adapter_id == actual.adapter_id
        && expected.id == actual.id
        && SourceMode {
            position: actual_mode.position,
            ..*expected_mode
        } == *actual_mode
}

/// Windows places the main monitor at the origin of the desktop.
fn is_main_monitor(source: Option<&ModeRecord>) -> bool {
    matches!(
        source.map(|mode| &mode.kind),
        Some(ModeRecordKind::Source(SourceMode {
            position: Point { x: 0, y: 0 },
            ..
        }))
    )
}

fn is_active(path: &PathRecord) -> bool {
    path.target_available && path.flags & PATH_ACTIVE != 0
}

/// Compares what two signals show, not how their timing is described. `requested` replaces the
/// expected rate where only a rounded one was known.
fn same_output(
    expected: Option<&ModeRecord>,
    actual: Option<&ModeRecord>,
    requested: Option<ModeCandidate>,
) -> bool {
    let (
        Some(ModeRecord {
            kind: ModeRecordKind::Target(expected),
            ..
        }),
        Some(ModeRecord {
            kind: ModeRecordKind::Target(actual),
            ..
        }),
    ) = (expected, actual)
    else {
        return false;
    };
    let wanted = requested.unwrap_or(ModeCandidate {
        size: expected.active_size,
        refresh_rate: expected.vertical_sync_frequency,
        refresh_precision: RefreshPrecision::Exact,
    });

    expected.active_size == wanted.size
        && actual.active_size == wanted.size
        && mode_refresh_matches(wanted, actual.vertical_sync_frequency)
}

/// One line for the log with what every monitor shows, in Windows' own numbers.
pub fn describe_topology(snapshot: &WindowsDisplaySnapshot) -> String {
    let monitors = snapshot.paths.iter().map(|path| {
        let name = snapshot
            .targets
            .iter()
            .find(|target| target.key == path.target_key())
            .map_or("unknown", |target| target.source_device_name.as_str());
        let picture = match referenced_mode(snapshot, path.source_mode_index()) {
            Some(ModeRecord {
                kind: ModeRecordKind::Source(source),
                ..
            }) => format!(
                "{}x{} at {},{}",
                source.width, source.height, source.position.x, source.position.y
            ),
            _ => "no picture".into(),
        };
        let signal = match referenced_mode(snapshot, path.target_mode_index()) {
            Some(ModeRecord {
                kind: ModeRecordKind::Target(signal),
                ..
            }) => format!(
                "{}x{} {}/{} Hz",
                signal.active_size.width,
                signal.active_size.height,
                signal.vertical_sync_frequency.numerator,
                signal.vertical_sync_frequency.denominator
            ),
            _ => "no signal".into(),
        };
        format!(
            "{name} {picture} on {signal} scaling={} rotation={} flags={:#x} status={}/{}",
            path.scaling,
            path.rotation,
            path.flags,
            path.source_status_flags,
            path.target_status_flags
        )
    });
    monitors.collect::<Vec<_>>().join("; ")
}

/// Confirms that applying one target did not semantically alter any other active target.
pub fn unrelated_paths_preserved(
    before: &WindowsDisplaySnapshot,
    after: &WindowsDisplaySnapshot,
    selected_stable_id: &str,
) -> bool {
    let before_unrelated = before
        .targets
        .iter()
        .filter(|target| !target.stable_id.eq_ignore_ascii_case(selected_stable_id))
        .collect::<Vec<_>>();
    let after_unrelated = after
        .targets
        .iter()
        .filter(|target| !target.stable_id.eq_ignore_ascii_case(selected_stable_id))
        .collect::<Vec<_>>();
    if before_unrelated.len() != after_unrelated.len() {
        return false;
    }

    before_unrelated.into_iter().all(|before_target| {
        let Some(after_target) = after.targets.iter().find(|target| {
            target
                .stable_id
                .eq_ignore_ascii_case(&before_target.stable_id)
        }) else {
            return false;
        };
        let Some(before_path) = path_for_target(before, before_target.key) else {
            return false;
        };
        let Some(after_path) = path_for_target(after, after_target.key) else {
            return false;
        };

        path_semantics_equal(before_path, after_path)
            && referenced_mode(before, before_path.source_mode_index())
                == referenced_mode(after, after_path.source_mode_index())
            && referenced_mode(before, before_path.target_mode_index())
                == referenced_mode(after, after_path.target_mode_index())
    })
}

fn path_for_target(snapshot: &WindowsDisplaySnapshot, key: TargetKey) -> Option<&PathRecord> {
    snapshot.paths.iter().find(|path| path.target_key() == key)
}

fn referenced_mode(snapshot: &WindowsDisplaySnapshot, index: Option<usize>) -> Option<&ModeRecord> {
    snapshot.modes.get(index?)
}

fn path_semantics_equal(before: &PathRecord, after: &PathRecord) -> bool {
    const PATH_ACTIVE: u32 = 0x0000_0001;

    before.output_technology == after.output_technology
        && before.rotation == after.rotation
        && before.scaling == after.scaling
        && before.refresh_rate == after.refresh_rate
        && before.scan_line_ordering == after.scan_line_ordering
        && before.target_available == after.target_available
        && before.flags & PATH_ACTIVE == after.flags & PATH_ACTIVE
}

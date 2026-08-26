use serde::{Deserialize, Serialize};
use thiserror::Error;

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
}

impl ModeCandidate {
    pub const fn new(width: u32, height: u32, refresh_rate: Rational) -> Self {
        Self {
            size: Size::new(width, height),
            refresh_rate,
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

    fn source_mode_index(&self) -> Option<usize> {
        self.mode_index(self.source_mode_info)
    }

    fn target_mode_index(&self) -> Option<usize> {
        self.mode_index(self.target_mode_info)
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
    #[error("the selected display mode is invalid")]
    InvalidMode,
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
    modes.iter().copied().find(|mode| {
        mode.size == requested_size
            && millihertz(mode.refresh_rate) == Some(requested_refresh_millihertz)
    })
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
    let selected_path = &snapshot.paths[path_index];
    let source_is_shared = snapshot.paths.iter().enumerate().any(|(index, path)| {
        index != path_index
            && path.source_adapter_id == selected_path.source_adapter_id
            && path.source_id == selected_path.source_id
            && path.source_mode_index() == Some(source_mode_index)
    });
    if source_is_shared && Size::new(current_source.width, current_source.height) != source_size {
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

    let target_mode_index = changed.modes.len();
    changed.modes.push(ModeRecord {
        adapter_id: target_adapter_id,
        id: target_id,
        kind: ModeRecordKind::Target(TargetMode {
            pixel_rate: 0,
            horizontal_sync_frequency: Rational::new(0, 0),
            vertical_sync_frequency: selected_output_mode.refresh_rate,
            active_size: selected_output_mode.size,
            total_size: Size::new(0, 0),
            video_standard: 0,
            scan_line_ordering: 0,
        }),
    });

    let path = &mut changed.paths[path_index];
    path.refresh_rate = selected_output_mode.refresh_rate;
    path.scan_line_ordering = 0;
    path.set_target_mode_index(target_mode_index)?;

    Ok(changed)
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

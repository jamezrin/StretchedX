//! KScreen IDs are local to a query. Only physical identities and exact modes go on disk.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::unavailable;
use crate::{
    domain::{Display, DisplayMode, GameProfile, Resolution},
    error::AppError,
};

#[derive(Deserialize)]
struct Report {
    outputs: Vec<Output>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Output {
    name: String,
    connected: bool,
    enabled: bool,
    priority: u32,
    scale: f64,
    rotation: u32,
    pos: Position,
    clones: Vec<u32>,
    replication_source: u32,
    current_mode_id: String,
    preferred_modes: Vec<String>,
    modes: Vec<Mode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mode {
    id: String,
    size: Resolution,
    refresh_rate: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
struct Position {
    x: i32,
    y: i32,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub(super) struct Monitor {
    port: String,
    position: Position,
    rotation: u32,
    scale: f64,
    priority: u32,
    mode: Option<DisplayMode>,
}

pub type Layout = BTreeMap<String, Monitor>;

pub struct Desktop {
    pub layout: Layout,
    pub displays: Vec<Display>,
    modes: BTreeMap<String, BTreeMap<String, DisplayMode>>,
}

// kscreen-doctor --json gives a connector name but no EDID. Require a single matching
// DRM port, a checksummed EDID with a serial and a unique fingerprint across the layout.
fn identity(root: &Path, port: &str) -> Option<String> {
    if !port.contains('-') || !port.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return None;
    }
    let mut paths = fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            name.to_str()
                .and_then(|s| s.strip_prefix("card"))
                .and_then(|s| s.split_once('-'))
                .is_some_and(|(card, connector)| card.parse::<u32>().is_ok() && connector == port)
        });
    let path = paths.next()?.path();
    if paths.next().is_some() {
        return None;
    }
    let data = fs::read(path.join("edid")).ok()?;
    if data.len() < 128
        || data[..8] != [0, 255, 255, 255, 255, 255, 255, 0]
        || data.len() != 128 * (1 + usize::from(data[126]))
        || data
            .as_chunks::<128>()
            .0
            .iter()
            .any(|block| block.iter().copied().fold(0u8, u8::wrapping_add) != 0)
    {
        return None;
    }
    let serial = &data[12..16];
    let text_serial = data[54..126].as_chunks::<18>().0.iter().any(|d| {
        d[..5] == [0, 0, 0, 255, 0]
            && d[5..]
                .iter()
                .any(|b| b.is_ascii_alphanumeric() && *b != b'0')
    });
    if !text_serial && (serial == [0; 4] || serial == [255; 4]) {
        return None;
    }
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    Some(format!(
        "plasma-{}",
        URL_SAFE_NO_PAD.encode(Sha256::digest(data))
    ))
}

impl Desktop {
    pub fn read(bytes: &[u8], root: &Path) -> Result<Self, AppError> {
        let report: Report = serde_json::from_slice(bytes).map_err(|_| unavailable())?;
        let mut layout = Layout::new();
        let mut displays = Vec::new();
        let mut modes = BTreeMap::new();
        let mut priorities = BTreeSet::new();
        let mut ports = BTreeSet::new();
        for output in report.outputs {
            if !output.connected {
                if output.enabled {
                    return Err(unavailable());
                }
                continue;
            }
            let id = identity(root, &output.name).ok_or_else(unavailable)?;
            if layout.contains_key(&id)
                || !ports.insert(output.name.clone())
                || !output.clones.is_empty()
                || output.replication_source != 0
            {
                return Err(unavailable());
            }
            let mut monitor = Monitor {
                port: output.name.clone(),
                position: output.pos,
                rotation: output.rotation,
                scale: output.scale,
                priority: output.priority,
                mode: None,
            };
            if output.enabled {
                if !priorities.insert(output.priority) {
                    return Err(unavailable());
                }
                let mut listed = BTreeMap::new();
                let mut ambiguous = Vec::new();
                for mode in output.modes {
                    let rate = (mode.refresh_rate * 1000.).round();
                    if !mode.size.is_valid()
                        || !(1.0..=1_000_000.0).contains(&rate)
                        || mode.id.is_empty()
                        || !mode.id.bytes().all(|b| b.is_ascii_digit())
                    {
                        return Err(unavailable());
                    }
                    let value = DisplayMode::new(mode.size, rate as u32)?;
                    if listed.values().any(|other| *other == value) {
                        ambiguous.push(value);
                    }
                    if listed.insert(mode.id, value).is_some() {
                        return Err(unavailable());
                    }
                }
                let current_mode = *listed
                    .get(&output.current_mode_id)
                    .ok_or_else(unavailable)?;
                monitor.mode = Some(current_mode);
                // KScreen can report the same size and rate for different timings.
                // Keep the observed mode for comparison, never select an ambiguous ID.
                listed.retain(|_, mode| !ambiguous.contains(mode));
                let available_modes = listed.values().copied().collect();
                let preferred = output
                    .preferred_modes
                    .iter()
                    .find_map(|key| listed.get(key));
                displays.push(Display {
                    id: id.clone(),
                    name: output.name,
                    native_resolution: Resolution::native_from(
                        preferred.map(|m| m.resolution),
                        current_mode.resolution,
                    ),
                    current_mode,
                    available_modes,
                    primary: false,
                    position: Some((monitor.position.x, monitor.position.y)),
                    scaling_driver: None,
                    scaling_on: false,
                    vibrance_driver: None,
                    size_driver: None,
                    hdr: None,
                    vrr: None,
                });
                modes.insert(id.clone(), listed);
            }
            layout.insert(id, monitor);
        }
        if priorities.is_empty() {
            return Err(unavailable());
        }
        // KWin may start at zero or leave gaps. KScreen renumbers on apply.
        for monitor in layout.values_mut() {
            monitor.priority = if monitor.mode.is_some() {
                1 + priorities.range(..monitor.priority).count() as u32
            } else {
                0
            };
        }
        for display in &mut displays {
            display.primary = layout[&display.id].priority == 1;
        }
        validate(&layout)?;
        displays.sort_by_key(|d| !d.primary);
        Ok(Self {
            layout,
            displays,
            modes,
        })
    }

    pub fn plan(&self, profile: &GameProfile) -> Result<Layout, AppError> {
        let mut layout = self.layout.clone();
        let id = &profile.target_display_id;
        let settings = &profile.display_settings;
        let monitor = layout
            .get_mut(id)
            .filter(|m| m.mode.is_some())
            .ok_or_else(|| {
                AppError::validation("display_target_not_found", "Choose a connected monitor.")
            })?;
        if !self.modes[id]
            .values()
            .any(|mode| Some(*mode) == monitor.mode)
        {
            return Err(AppError::validation(
                "ambiguous_mode",
                "The current mode is ambiguous.",
            ));
        }
        let rate = settings.refresh_rate_millihertz;
        let wanted = rate.unwrap_or(monitor.mode.unwrap().refresh_rate_millihertz);
        let mode = self.modes[id]
            .values()
            .filter(|m| {
                m.resolution == settings.game_resolution
                    && rate.is_none_or(|r| r == m.refresh_rate_millihertz)
            })
            .min_by_key(|m| m.refresh_rate_millihertz.abs_diff(wanted))
            .ok_or_else(|| {
                AppError::validation(
                    "unsupported_display_mode",
                    "Choose a listed size and refresh rate.",
                )
            })?;
        monitor.mode = Some(*mode);
        validate(&layout).map_err(|_| {
            AppError::validation(
                "monitor_overlap",
                "The requested mode overlaps another output.",
            )
        })?;
        Ok(layout)
    }

    /// Even after confirmation, only undo modes the game changed. A player may
    /// have fixed a neighbour or moved the screens in the meantime.
    pub fn restoration<'a>(
        &self,
        original: &Layout,
        layers: impl Iterator<Item = &'a Layout>,
    ) -> Result<Layout, AppError> {
        if self.layout.len() != original.len() {
            return Err(unavailable());
        }
        let mut target = self.layout.clone();
        // The union of changes matters even when the top game uses the desktop mode.
        for layer in layers {
            if layer.len() != original.len() {
                return Err(unavailable());
            }
            for (id, monitor) in &mut target {
                let before = original.get(id).ok_or_else(unavailable)?;
                let game = layer.get(id).ok_or_else(unavailable)?;
                let mut check = before.clone();
                check.mode = game.mode;
                if monitor.port != before.port
                    || &check != game
                    || game.mode.is_some() != before.mode.is_some()
                {
                    return Err(unavailable());
                }
                if before.mode != game.mode {
                    monitor.mode = before.mode;
                }
            }
        }
        Ok(target)
    }

    /// The tool only gets mode changes. Reject any plan that would require other writes.
    pub fn arguments(&self, target: &Layout) -> Result<Vec<String>, AppError> {
        validate(target)?;
        if self.layout.len() != target.len() {
            return Err(unavailable());
        }
        let mut args = Vec::new();
        for (id, now) in &self.layout {
            let goal = target.get(id).ok_or_else(unavailable)?;
            let mut same = now.clone();
            same.mode = goal.mode;
            if &same != goal || now.mode.is_some() != goal.mode.is_some() {
                return Err(unavailable());
            }
            if let Some(mode) = goal.mode
                && now.mode != goal.mode
            {
                let (key, _) = self.modes[id]
                    .iter()
                    .find(|(_, value)| **value == mode)
                    .ok_or_else(unavailable)?;
                args.push(format!("output.{}.mode.{key}", now.port));
            }
        }
        Ok(args)
    }
}

/// A larger mode may overlap another output. Never move a neighbour to make it fit.
fn validate(layout: &Layout) -> Result<(), AppError> {
    let mut rectangles = Vec::new();
    for monitor in layout.values() {
        let Some(mode) = monitor.mode else { continue };
        if !(0.25..=8.).contains(&monitor.scale) || !matches!(monitor.rotation, 1 | 2 | 4 | 8) {
            return Err(unavailable());
        }
        let (mut width, mut height) = (mode.resolution.width, mode.resolution.height);
        if matches!(monitor.rotation, 2 | 8) {
            std::mem::swap(&mut width, &mut height);
        }
        let (x, y) = (f64::from(monitor.position.x), f64::from(monitor.position.y));
        let right = x + (f64::from(width) / monitor.scale).round();
        let bottom = y + (f64::from(height) / monitor.scale).round();
        if rectangles
            .iter()
            .any(|&(a, b, c, d)| x < c && y < d && right > a && bottom > b)
        {
            return Err(unavailable());
        }
        rectangles.push((x, y, right, bottom));
    }
    Ok(())
}

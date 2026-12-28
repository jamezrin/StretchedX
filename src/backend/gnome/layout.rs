//! How GNOME arranges its monitors, and what that becomes for a game. Nothing here changes a screen.

use serde::{Deserialize, Serialize};

use crate::{
    domain::{Display, DisplayMode, DisplaySettings, Resolution, Vrr},
    error::AppError,
};

/// GNOME's number for positions that count scaled pixels. Otherwise they count the monitor's own.
const LOGICAL: u32 = 1;
const SAME_SCALE: f64 = 0.001;

/// The names GNOME tells monitors apart by.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorId {
    pub connector: String,
    pub vendor: String,
    pub product: String,
    pub serial: String,
}

impl MonitorId {
    /// Whether this is the same monitor, perhaps on another connector. Two of a kind without serial
    /// numbers look the same too.
    fn looks_like(&self, other: &Self) -> bool {
        (&self.vendor, &self.product, &self.serial)
            == (&other.vendor, &other.product, &other.serial)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeId {
    /// What GNOME calls it, such as `2560x1440@239.970`.
    pub id: String,
    pub resolution: Resolution,
    pub refresh_rate_millihertz: u32,
    /// Whether the refresh rate follows the picture.
    pub variable: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    pub id: ModeId,
    pub scales: Vec<f64>,
    pub preferred: bool,
    pub interlaced: bool,
}

/// What GNOME sets back to its standard unless it is told again with every change.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Picture {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underscanning: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_mode: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgb_range: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub id: MonitorId,
    pub name: String,
    pub modes: Vec<Mode>,
}

/// A monitor that is on, and how.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Output {
    pub monitor: MonitorId,
    pub mode: ModeId,
    pub picture: Picture,
}

/// A part of the desktop. More than one monitor shows it when they are mirrored.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    pub transform: u32,
    pub primary: bool,
    pub outputs: Vec<Output>,
}

/// Everything that a change of the monitors decides, and so everything that has to be saved.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub mode: u32,
    pub areas: Vec<Area>,
    /// Connected, but not part of the desktop.
    pub off: Vec<MonitorId>,
    /// Lent to another program, such as a headset.
    pub for_lease: Vec<MonitorId>,
}

/// GNOME's monitors at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Desktop {
    /// GNOME refuses a change that was planned for another moment than now.
    pub serial: u32,
    pub monitors: Vec<Monitor>,
    pub layout: Layout,
    pub can_set_layout_mode: bool,
    pub one_scale_for_all: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

impl Place {
    fn overlaps(self, other: Self) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }

    /// Whether they share a part of an edge. A corner is not enough for GNOME.
    fn touches(self, other: Self) -> bool {
        let beside = self.right == other.left || other.right == self.left;
        let above = self.bottom == other.top || other.bottom == self.top;
        beside && self.top < other.bottom && other.top < self.bottom
            || above && self.left < other.right && other.left < self.right
    }
}

impl Area {
    fn size(&self, layout_mode: u32) -> (i32, i32) {
        let Some(output) = self.outputs.first() else {
            return (0, 0);
        };
        let Resolution { width, height } = output.mode.resolution;
        let turned = self.transform % 2 == 1;
        let (width, height) = if turned {
            (height, width)
        } else {
            (width, height)
        };
        let scaled = |pixels: u32| {
            if layout_mode == LOGICAL {
                (f64::from(pixels) / self.scale).round() as i32
            } else {
                pixels as i32
            }
        };
        (scaled(width), scaled(height))
    }

    fn place(&self, layout_mode: u32) -> Place {
        let (width, height) = self.size(layout_mode);
        let (left, top) = (i64::from(self.x), i64::from(self.y));
        Place {
            left,
            top,
            right: left + i64::from(width),
            bottom: top + i64::from(height),
        }
    }

    fn same_as(&self, other: &Self) -> bool {
        (self.x, self.y, self.transform, self.primary)
            == (other.x, other.y, other.transform, other.primary)
            && (self.scale - other.scale).abs() < SAME_SCALE
            && self.outputs.len() == other.outputs.len()
            && self
                .outputs
                .iter()
                .all(|output| other.outputs.contains(output))
    }
}

impl Layout {
    /// Whether both look the same, in whatever order they were listed.
    pub fn same_as(&self, other: &Self) -> bool {
        self.mode == other.mode
            && self.areas.len() == other.areas.len()
            && self
                .areas
                .iter()
                .all(|area| other.areas.iter().any(|same| area.same_as(same)))
    }

    /// Only mode identifiers and the variable flag may differ. Never forgive a
    /// changed size, rate, scale, monitor, picture or arrangement.
    pub(super) fn same_except_vrr(&self, other: &Self) -> bool {
        let mut normalized = self.clone();
        for output in normalized
            .areas
            .iter_mut()
            .flat_map(|area| &mut area.outputs)
        {
            if let Some(actual) = other
                .areas
                .iter()
                .flat_map(|area| &area.outputs)
                .find(|o| o.monitor == output.monitor)
                && actual.mode.variable != output.mode.variable
            {
                output.mode.variable = actual.mode.variable;
                output.mode.id.clone_from(&actual.mode.id);
            }
        }
        normalized.same_as(other)
    }

    /// Whether GNOME takes monitors in these places: from the corner, all in touch, none on top of
    /// another.
    fn holds_together(&self) -> bool {
        let places: Vec<Place> = self
            .areas
            .iter()
            .map(|area| area.place(self.mode))
            .collect();
        let from_the_corner = places.iter().map(|place| place.left).min() == Some(0)
            && places.iter().map(|place| place.top).min() == Some(0);
        let apart = places.iter().enumerate().all(|(index, place)| {
            places[index + 1..]
                .iter()
                .all(|other| !place.overlaps(*other))
        });
        let mut reached = vec![0];
        let mut next = 0;
        while let Some(&from) = reached.get(next) {
            for to in 0..places.len() {
                if !reached.contains(&to) && places[from].touches(places[to]) {
                    reached.push(to);
                }
            }
            next += 1;
        }
        from_the_corner && apart && reached.len() == places.len()
    }

    /// Turns every other monitor off.
    fn only(mut self, chosen: usize) -> Self {
        let mut area = self.areas.swap_remove(chosen);
        (area.x, area.y, area.primary) = (0, 0, true);
        let others = std::mem::replace(&mut self.areas, vec![area]);
        let others = others.into_iter().flat_map(|area| area.outputs);
        self.off.extend(others.map(|output| output.monitor));
        self
    }

    /// Closes the gap that a monitor leaves whose size changed.
    fn rearranged(mut self, changed: usize, before: Place) -> Self {
        let now = self.areas[changed].place(self.mode);
        for index in (0..self.areas.len()).filter(|index| *index != changed) {
            let place = self.areas[index].place(self.mode);
            if place.left >= before.right {
                self.areas[index].x += (now.right - before.right) as i32;
            }
            if place.top >= before.bottom {
                self.areas[index].y += (now.bottom - before.bottom) as i32;
            }
        }
        if self.holds_together() {
            return self;
        }
        // Not every arrangement survives that. A row always does, and it only lasts for the game.
        let mut order: Vec<usize> = (0..self.areas.len()).collect();
        order.sort_by_key(|index| (self.areas[*index].x, self.areas[*index].y));
        let mut left = 0;
        for index in order {
            let (width, _) = self.areas[index].size(self.mode);
            (self.areas[index].x, self.areas[index].y) = (left, 0);
            left += width;
        }
        self
    }
}

impl Desktop {
    /// How a profile names a monitor. It stays the same on another connector, except for two of a
    /// kind that nothing else tells apart.
    fn display_id(&self, id: &MonitorId) -> String {
        let twins = self
            .monitors
            .iter()
            .filter(|monitor| monitor.id.looks_like(id))
            .count();
        let name = format!("{}|{}|{}", id.vendor, id.product, id.serial);
        if twins > 1 {
            format!("{name}|{}", id.connector)
        } else {
            name
        }
    }

    fn monitor(&self, id: &MonitorId) -> Option<&Monitor> {
        self.monitors.iter().find(|monitor| monitor.id == *id)
    }

    /// The monitors that are on.
    pub fn displays(&self) -> Result<Vec<Display>, AppError> {
        let mut displays = Vec::new();
        for area in &self.layout.areas {
            for output in &area.outputs {
                let Some(monitor) = self.monitor(&output.monitor) else {
                    continue;
                };
                let mut modes: Vec<DisplayMode> = usable(monitor).map(shown_mode).collect();
                let current_mode =
                    DisplayMode::new(output.mode.resolution, output.mode.refresh_rate_millihertz)?;
                modes.push(current_mode);
                modes.sort_by_key(|mode| {
                    let size = mode.resolution;
                    (size.width, size.height, mode.refresh_rate_millihertz)
                });
                modes.dedup();
                let preferred = monitor.modes.iter().find(|mode| mode.preferred);
                displays.push(Display {
                    id: self.display_id(&monitor.id),
                    name: monitor.name.clone(),
                    native_resolution: Resolution::native_from(
                        preferred.map(|mode| mode.id.resolution),
                        current_mode.resolution,
                    ),
                    current_mode,
                    available_modes: modes,
                    primary: area.primary,
                    position: Some((area.x, area.y)),
                    scaling_driver: None,
                    scaling_on: false,
                    vibrance_driver: None,
                    size_driver: None,
                    hdr: None,
                    vrr: if area.outputs.len() == 1 && usable(monitor).any(|m| m.id.variable) {
                        let variants = |variable| {
                            usable(monitor)
                                .filter(|m| m.id.variable == variable)
                                .map(shown_mode)
                                .collect()
                        };
                        Some(Vrr::Modes {
                            enabled: output.mode.variable,
                            fixed: variants(false),
                            variable: variants(true),
                        })
                    } else {
                        None
                    },
                });
            }
        }
        Ok(displays)
    }

    /// The desktop with one monitor at a game's size. No rate means one near the present one.
    pub fn switched(
        &self,
        display_id: &str,
        settings: &DisplaySettings,
    ) -> Result<(Layout, bool), AppError> {
        let (size, rate) = (settings.game_resolution, settings.refresh_rate_millihertz);
        let mut layout = self.layout.clone();
        let index = layout
            .areas
            .iter()
            .position(|area| {
                let mut outputs = area.outputs.iter();
                outputs.any(|output| self.display_id(&output.monitor) == display_id)
            })
            .ok_or_else(|| {
                AppError::validation(
                    "display_target_not_found",
                    "The game's monitor is not part of the desktop.",
                )
            })?;
        let before = layout.areas[index].place(layout.mode);
        let area = &mut layout.areas[index];
        let [output] = &mut area.outputs[..] else {
            return Err(AppError::unsupported(
                "mirrored_monitor",
                "Stretched X cannot switch a monitor that is mirrored. Turn off mirroring, or choose another monitor.",
            ));
        };
        let mode = self
            .monitor(&output.monitor)
            .and_then(|monitor| mode_for(monitor, &output.mode, size, rate, settings.vrr))
            .ok_or_else(|| {
                AppError::validation(
                    "unsupported_display_mode",
                    format!(
                        "The monitor has no mode of {}x{} at {rate:?} millihertz.",
                        size.width, size.height
                    ),
                )
            })?;
        output.mode = mode.id.clone();
        let mismatch = settings
            .vrr
            .is_some_and(|wanted| wanted != output.mode.variable);

        if !self.one_scale_for_all {
            // A scaled desktop hands the game fewer pixels than it asked for.
            let wanted = if settings.keep_desktop_scale {
                area.scale
            } else {
                1.
            };
            area.scale = nearest_scale(&mode.scales, wanted);
        } else if !mode
            .scales
            .iter()
            .any(|scale| same_scale(*scale, area.scale))
        {
            for area in &mut layout.areas {
                area.scale = 1.;
            }
        }
        if settings.turn_off_other_monitors {
            return Ok((layout.only(index), mismatch));
        }
        Ok((layout.rearranged(index, before), mismatch))
    }

    /// If Mutter rejects a variant, try the same layout with the current
    /// refresh policy. Only substitute usable modes at exactly the planned rate.
    pub(super) fn retaining_policy(&self, mut layout: Layout) -> Layout {
        for area in &mut layout.areas {
            for output in &mut area.outputs {
                let Some(current) = self
                    .layout
                    .areas
                    .iter()
                    .flat_map(|area| &area.outputs)
                    .find(|o| o.monitor == output.monitor)
                else {
                    continue;
                };
                if current.mode.variable != output.mode.variable
                    && let Some(monitor) = self.monitor(&output.monitor)
                    && let Some(mode) = usable(monitor).find(|m| {
                        m.id.variable == current.mode.variable
                            && m.id.resolution == output.mode.resolution
                            && m.id.refresh_rate_millihertz == output.mode.refresh_rate_millihertz
                            && m.scales.iter().any(|scale| same_scale(*scale, area.scale))
                    })
                {
                    output.mode = mode.id.clone();
                }
            }
        }
        layout
    }

    /// A saved layout for the monitors as they are plugged in now, or why it does not fit them.
    pub fn refitted(&self, saved: &Layout) -> Result<(Layout, bool), String> {
        let outputs = saved.areas.iter().flat_map(|area| &area.outputs);
        let known: Vec<&MonitorId> = outputs
            .map(|output| &output.monitor)
            .chain(&saved.off)
            .chain(&saved.for_lease)
            .collect();
        if known.len() != self.monitors.len() {
            return Err(format!(
                "{} monitors were connected, and now there are {}",
                known.len(),
                self.monitors.len()
            ));
        }
        let now = |id: &MonitorId| -> Result<&Monitor, String> {
            if let Some(monitor) = self.monitor(id) {
                return Ok(monitor);
            }
            let twins = known.iter().filter(|known| known.looks_like(id)).count();
            let mut alike = self
                .monitors
                .iter()
                .filter(|monitor| monitor.id.looks_like(id));
            match (alike.next(), alike.next(), twins) {
                (Some(monitor), None, 1) => Ok(monitor),
                _ => Err("another monitor is connected".into()),
            }
        };

        let mut layout = saved.clone();
        let mut mismatch = false;
        for area in &mut layout.areas {
            let area_scale = area.scale;
            for output in &mut area.outputs {
                let monitor = now(&output.monitor)?;
                let saved = &output.mode;
                let same = |mode: &&Mode| {
                    mode.id.resolution == saved.resolution
                        && mode.id.refresh_rate_millihertz == saved.refresh_rate_millihertz
                };
                let mut modes = monitor.modes.iter();
                let mode = modes
                    .find(|mode| mode.id == *saved)
                    .or_else(|| {
                        monitor
                            .modes
                            .iter()
                            .filter(same)
                            .find(|m| m.id.variable == saved.variable)
                    })
                    .or_else(|| {
                        usable(monitor)
                            .filter(same)
                            .find(|m| m.scales.iter().any(|scale| same_scale(*scale, area_scale)))
                    })
                    .ok_or("a monitor no longer has the mode it was in")?;
                mismatch |= mode.id.variable != saved.variable;
                output.mode = mode.id.clone();
                output.monitor = monitor.id.clone();
            }
        }
        for id in layout.off.iter_mut().chain(&mut layout.for_lease) {
            *id = now(id)?.id.clone();
        }
        Ok((layout, mismatch))
    }
}

fn usable(monitor: &Monitor) -> impl Iterator<Item = &Mode> {
    monitor
        .modes
        .iter()
        .filter(|mode| !mode.interlaced && mode.id.refresh_rate_millihertz > 0)
}

fn shown_mode(mode: &Mode) -> DisplayMode {
    DisplayMode {
        resolution: mode.id.resolution,
        refresh_rate_millihertz: mode.id.refresh_rate_millihertz,
    }
}

/// The mode for a game. A variable refresh rate stays on, or off, where there is a choice.
fn mode_for<'a>(
    monitor: &'a Monitor,
    now: &ModeId,
    size: Resolution,
    rate: Option<u32>,
    requested: Option<bool>,
) -> Option<&'a Mode> {
    let wanted = rate.unwrap_or(now.refresh_rate_millihertz);
    let choose = |variant: Option<bool>| {
        usable(monitor)
            .filter(|mode| variant.is_none_or(|v| v == mode.id.variable))
            .filter(|mode| mode.id.resolution == size)
            .filter(|mode| rate.is_none_or(|rate| mode.id.refresh_rate_millihertz == rate))
            .min_by_key(|mode| {
                (
                    mode.id.refresh_rate_millihertz.abs_diff(wanted),
                    mode.id.variable != now.variable,
                )
            })
    };
    choose(requested).or_else(|| choose(None))
}

fn same_scale(left: f64, right: f64) -> bool {
    (left - right).abs() < SAME_SCALE
}

/// GNOME takes only the scales that it lists for a size, and 100 % is always among them.
fn nearest_scale(scales: &[f64], wanted: f64) -> f64 {
    let nearest = scales
        .iter()
        .copied()
        .min_by(|left, right| (left - wanted).abs().total_cmp(&(right - wanted).abs()));
    nearest.unwrap_or(1.)
}

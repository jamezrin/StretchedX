//! Read-only monitor detection for Linux.
//!
//! The kernel's mode-setting interface answers the same way under X11 and every Wayland
//! compositor. It is only used to offer sensible choices; nothing here changes a display.

use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io,
    os::fd::{AsFd, BorrowedFd},
    path::Path,
};

use drm::control::{self, Device as ControlDevice, ModeFlags, ModeTypeFlags, connector::State};

use crate::domain::{Display, DisplayMode, Resolution};

struct Card(File);

impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl drm::Device for Card {}
impl ControlDevice for Card {}

/// Lists connected monitors, best gaming candidate first. Empty when the kernel cannot be asked,
/// for example over SSH, where the user has no access to the graphics device.
pub fn connected_displays() -> Vec<Display> {
    let mut connectors = Vec::new();
    for (card_name, path) in graphics_cards() {
        match read_connectors(&card_name, &path) {
            Ok(found) => connectors.extend(found),
            Err(error) => {
                tracing::debug!(card = card_name, %error, "could not read monitors");
            }
        }
    }
    displays_from(connectors)
}

fn graphics_cards() -> Vec<(String, std::path::PathBuf)> {
    let mut cards = fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            name.starts_with("card").then(|| (name, entry.path()))
        })
        .collect::<Vec<_>>();
    cards.sort();
    cards
}

fn read_connectors(card_name: &str, path: &Path) -> io::Result<Vec<Connector>> {
    let card = Card(OpenOptions::new().read(true).write(true).open(path)?);
    // Kernel card numbers can change across boots. Prefer the device's bus address.
    let device = fs::canonicalize(format!("/sys/class/drm/{card_name}/device")).ok();
    let identity = device
        .as_deref()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .unwrap_or(card_name);
    let mut connectors = Vec::new();
    for handle in card.resource_handles()?.connectors() {
        // The cached state is enough. A forced probe can stall or blank a monitor.
        let info = card.get_connector(*handle, false)?;
        let name = format!("{}-{}", info.interface().as_str(), info.interface_id());
        if info.state() != State::Connected {
            // An empty port still matters when another card has a port of the same name.
            connectors.push(Connector {
                card: identity.into(),
                name,
                ..Default::default()
            });
            continue;
        }
        let current = info
            .current_encoder()
            .and_then(|encoder| card.get_encoder(encoder).ok()?.crtc())
            .and_then(|crtc| card.get_crtc(crtc).ok()?.mode());
        connectors.push(Connector {
            card: identity.into(),
            edid: fs::read(format!("/sys/class/drm/{card_name}-{name}/edid")).unwrap_or_default(),
            name,
            current: current.and_then(display_mode),
            preferred: info
                .modes()
                .iter()
                .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
                .copied()
                .and_then(display_mode),
            modes: info
                .modes()
                .iter()
                .filter(|mode| !mode.flags().contains(ModeFlags::INTERLACE))
                .copied()
                .filter_map(display_mode)
                .collect(),
        });
    }
    Ok(connectors)
}

/// Uses the kernel's whole-hertz rate, because Gamescope's `-r` option takes a whole number.
fn display_mode(mode: control::Mode) -> Option<DisplayMode> {
    let (width, height) = mode.size();
    let resolution = Resolution::new(width.into(), height.into()).ok()?;
    DisplayMode::new(resolution, mode.vrefresh() * 1_000).ok()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Connector {
    card: String,
    name: String,
    edid: Vec<u8>,
    current: Option<DisplayMode>,
    preferred: Option<DisplayMode>,
    modes: Vec<DisplayMode>,
}

fn displays_from(mut connectors: Vec<Connector>) -> Vec<Display> {
    let mut ports = BTreeMap::new();
    for connector in &connectors {
        *ports.entry(connector.name.clone()).or_insert(0) += 1;
    }
    if connectors
        .iter()
        .any(|connector| connector.current.is_some())
    {
        connectors.retain(|connector| connector.current.is_some());
    }
    let mut displays = connectors
        .into_iter()
        .filter_map(|mut connector| {
            let current_mode = connector
                .current
                .or(connector.preferred)
                .or_else(|| connector.modes.first().copied())?;
            connector.modes.push(current_mode);
            connector.modes.sort_by_key(mode_order);
            connector.modes.dedup();
            Some(Display {
                name: monitor_name(&connector.edid).unwrap_or_else(|| connector.name.clone()),
                id: if ports[&connector.name] > 1 {
                    format!("{}:{}", connector.card, connector.name)
                } else {
                    connector.name
                },
                native_resolution: Resolution::native_from(
                    connector.preferred.map(|mode| mode.resolution),
                    current_mode.resolution,
                ),
                current_mode,
                available_modes: connector.modes,
                primary: false,
                position: None,
                scaling_driver: None,
                scaling_on: false,
                vibrance_driver: None,
                size_driver: None,
                hdr: None,
                vrr: None,
            })
        })
        .collect::<Vec<_>>();
    displays.sort_by_key(|display| {
        let mode = display.current_mode;
        std::cmp::Reverse((
            mode.refresh_rate_millihertz,
            mode.resolution.width * mode.resolution.height,
        ))
    });
    displays
}

fn mode_order(mode: &DisplayMode) -> (u32, u32, u32) {
    (
        mode.resolution.width,
        mode.resolution.height,
        mode.refresh_rate_millihertz,
    )
}

/// Reads the monitor name descriptor from the first EDID block.
fn monitor_name(edid: &[u8]) -> Option<String> {
    const NAME_DESCRIPTOR: [u8; 4] = [0, 0, 0, 0xfc];

    let (descriptors, _) = edid.get(54..126)?.as_chunks::<18>();
    let text = descriptors
        .iter()
        .find(|descriptor| descriptor.starts_with(&NAME_DESCRIPTOR))
        .map(|descriptor| &descriptor[5..])?;
    let text = text.split(|byte| *byte == b'\n').next()?;
    let name = String::from_utf8_lossy(text).trim().to_owned();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::{Connector, displays_from};
    use crate::domain::{DisplayMode, Resolution};

    fn mode(width: u32, height: u32, hertz: u32) -> DisplayMode {
        DisplayMode::new(Resolution::new(width, height).unwrap(), hertz * 1_000).unwrap()
    }

    fn edid_named(name: &str) -> Vec<u8> {
        let mut edid = vec![0; 128];
        let descriptor = &mut edid[90..108];
        descriptor[3] = 0xfc;
        descriptor[5..].fill(b' ');
        descriptor[5..5 + name.len()].copy_from_slice(name.as_bytes());
        descriptor[5 + name.len()] = b'\n';
        edid
    }

    fn connector(name: &str, current: Option<DisplayMode>, modes: &[DisplayMode]) -> Connector {
        Connector {
            card: "card0".into(),
            name: name.into(),
            edid: Vec::new(),
            current,
            preferred: modes.first().copied(),
            modes: modes.to_vec(),
        }
    }

    #[test]
    fn a_monitor_reports_its_name_current_mode_and_choices() {
        let mut monitor = connector(
            "DP-1",
            Some(mode(2560, 1440, 240)),
            &[
                mode(2560, 1440, 60),
                mode(2560, 1440, 240),
                mode(2560, 1440, 240),
            ],
        );
        monitor.edid = edid_named("LG ULTRA");

        let displays = displays_from(vec![monitor]);

        assert_eq!(displays[0].id, "DP-1");
        assert_eq!(displays[0].name, "LG ULTRA");
        assert_eq!(displays[0].current_mode, mode(2560, 1440, 240));
        assert_eq!(
            displays[0].available_modes,
            [mode(2560, 1440, 60), mode(2560, 1440, 240)]
        );
    }

    #[test]
    fn a_monitor_without_a_readable_name_uses_its_connector() {
        let modes = [mode(1920, 1080, 60)];

        let displays = displays_from(vec![connector("HDMI-A-1", Some(modes[0]), &modes)]);

        assert_eq!(displays[0].name, "HDMI-A-1");
    }

    #[test]
    fn the_fastest_monitor_comes_first() {
        let office = [mode(3840, 2160, 60)];
        let gaming = [mode(2560, 1440, 240)];

        let displays = displays_from(vec![
            connector("HDMI-A-1", Some(office[0]), &office),
            connector("DP-1", Some(gaming[0]), &gaming),
        ]);

        assert_eq!(displays[0].id, "DP-1");
    }

    #[test]
    fn a_monitor_that_is_switched_off_is_left_out_when_another_is_in_use() {
        let lid = [mode(2880, 1800, 120)];
        let external = [mode(1920, 1080, 60)];

        let displays = displays_from(vec![
            connector("eDP-1", None, &lid),
            connector("DP-1", Some(external[0]), &external),
        ]);

        assert_eq!(displays.len(), 1);
        assert_eq!(displays[0].id, "DP-1");
    }

    #[test]
    fn the_preferred_mode_stands_in_when_no_current_mode_is_reported() {
        let modes = [mode(2560, 1440, 144), mode(1920, 1080, 60)];

        let displays = displays_from(vec![connector("DP-1", None, &modes)]);

        assert_eq!(displays[0].current_mode, modes[0]);
    }

    #[test]
    fn a_desktop_below_native_still_reports_the_native_resolution() {
        let native = mode(2560, 1440, 144);
        let current = mode(1920, 1080, 144);

        let displays = displays_from(vec![connector("DP-1", Some(current), &[native, current])]);

        assert_eq!(displays[0].native_resolution, native.resolution);
        assert_eq!(displays[0].current_mode, current);
    }

    #[test]
    fn a_preferred_mode_below_the_current_one_is_not_native() {
        let preferred = mode(1920, 1080, 60);
        let current = mode(3840, 2160, 60);

        let displays = displays_from(vec![connector(
            "HDMI-A-1",
            Some(current),
            &[preferred, current],
        )]);

        assert_eq!(displays[0].native_resolution, current.resolution);
    }

    #[test]
    fn matching_ports_on_two_cards_stay_distinct_when_one_is_unplugged() {
        let current = mode(1920, 1080, 60);
        let first = connector("DP-1", Some(current), &[current]);
        let mut second = first.clone();
        second.card = "card1".into();
        let both = displays_from(vec![first.clone(), second.clone()]);
        assert_ne!(both[0].id, both[1].id);
        second.current = None;
        second.modes.clear();
        let one = displays_from(vec![first, second]);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].id, both[0].id);
    }

    #[test]
    fn a_connector_without_modes_is_ignored() {
        assert!(displays_from(vec![connector("DP-1", None, &[])]).is_empty());
    }
}

//! GNOME's display settings on the session bus.

use std::{collections::HashMap, time::Duration};

use async_trait::async_trait;
use zbus::{
    Connection, connection, proxy,
    zvariant::{OwnedValue, Value},
};

use super::{
    DisplayConfig,
    layout::{Area, Desktop, Layout, Mode, ModeId, Monitor, MonitorId, Output, Picture},
};
use crate::{domain::Resolution, error::AppError};

/// Changing a mode can take a monitor seconds. A GNOME that hangs must not hold the app forever.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// Until someone changes the monitors again or signs out. The lasting kind asks for confirmation
/// and is written down.
const TEMPORARY: u32 = 1;
const LOGICAL_LAYOUT: u32 = 1;

type Properties = HashMap<String, OwnedValue>;
type SentProperties<'a> = HashMap<&'a str, Value<'a>>;
type IdFields = (String, String, String, String);
type ModeFields = (String, i32, i32, f64, f64, Vec<f64>, Properties);
type MonitorFields = (IdFields, Vec<ModeFields>, Properties);
type AreaFields = (i32, i32, f64, u32, bool, Vec<IdFields>, Properties);
type State = (u32, Vec<MonitorFields>, Vec<AreaFields>, Properties);
type SentOutput<'a> = (&'a str, &'a str, SentProperties<'a>);
type SentArea<'a> = (i32, i32, f64, u32, bool, Vec<SentOutput<'a>>);

#[proxy(
    interface = "org.gnome.Mutter.DisplayConfig",
    default_service = "org.gnome.Mutter.DisplayConfig",
    default_path = "/org/gnome/Mutter/DisplayConfig",
    gen_blocking = false
)]
trait MutterDisplayConfig {
    fn get_current_state(&self) -> zbus::Result<State>;

    fn apply_monitors_config(
        &self,
        serial: u32,
        method: u32,
        logical_monitors: &[SentArea<'_>],
        properties: SentProperties<'_>,
    ) -> zbus::Result<()>;

    /// Whether whoever set up this computer lets programs change the monitors.
    #[zbus(property(emits_changed_signal = "false"))]
    fn apply_monitors_config_allowed(&self) -> zbus::Result<bool>;
}

/// Connects anew for every request, so that nothing stays open while no game starts or ends.
pub struct SessionBus;

impl SessionBus {
    /// Whether this is a GNOME session where the monitors can be changed.
    pub async fn is_there() -> bool {
        let asked = async {
            let connection = connect().await?;
            let gnome = MutterDisplayConfigProxy::new(&connection).await?;
            gnome.get_current_state().await?;
            // GNOME before 43 does not have the question, and allows it.
            Ok::<_, zbus::Error>(gnome.apply_monitors_config_allowed().await.unwrap_or(true))
        };
        asked.await.unwrap_or_else(|error| {
            tracing::debug!(%error, "GNOME's display settings are not there");
            false
        })
    }
}

async fn connect() -> zbus::Result<Connection> {
    connection::Builder::session()?
        .method_timeout(ANSWER_WITHIN)
        .build()
        .await
}

#[async_trait]
impl DisplayConfig for SessionBus {
    async fn desktop(&self) -> Result<Desktop, AppError> {
        let connection = connect().await.map_err(failed)?;
        let gnome = MutterDisplayConfigProxy::new(&connection)
            .await
            .map_err(failed)?;
        desktop(gnome.get_current_state().await.map_err(failed)?)
    }

    async fn apply(&self, planned_for: &Desktop, layout: &Layout) -> Result<(), AppError> {
        let areas: Vec<SentArea> = layout.areas.iter().map(sent_area).collect();
        let mut properties = SentProperties::new();
        if planned_for.can_set_layout_mode {
            properties.insert("layout-mode", layout.mode.into());
        }
        if !layout.for_lease.is_empty() {
            let lent: Vec<_> = layout
                .for_lease
                .iter()
                .map(|id| (&*id.connector, &*id.vendor, &*id.product, &*id.serial))
                .collect();
            properties.insert("monitors-for-lease", lent.into());
        }
        let connection = connect().await.map_err(failed)?;
        let gnome = MutterDisplayConfigProxy::new(&connection)
            .await
            .map_err(failed)?;
        gnome
            .apply_monitors_config(planned_for.serial, TEMPORARY, &areas, properties)
            .await
            .map_err(failed)
    }
}

fn sent_area(area: &Area) -> SentArea<'_> {
    let outputs = area.outputs.iter().map(|output| {
        let Picture {
            underscanning,
            color_mode,
            rgb_range,
        } = output.picture;
        let properties = [
            underscanning.map(|on| ("underscanning", on.into())),
            color_mode.map(|mode| ("color-mode", mode.into())),
            rgb_range.map(|range| ("rgb-range", range.into())),
        ];
        (
            &*output.monitor.connector,
            &*output.mode.id,
            properties.into_iter().flatten().collect(),
        )
    });
    (
        area.x,
        area.y,
        area.scale,
        area.transform,
        area.primary,
        outputs.collect(),
    )
}

fn failed(error: zbus::Error) -> AppError {
    AppError::backend(
        "gnome_display_config_failed",
        format!("GNOME's display settings did not answer as expected: {error}"),
        None,
    )
}

fn flag(properties: &Properties, name: &str) -> Option<bool> {
    properties.get(name)?.downcast_ref().ok()
}

fn number(properties: &Properties, name: &str) -> Option<u32> {
    properties.get(name)?.downcast_ref().ok()
}

fn text<'a>(properties: &'a Properties, name: &str) -> Option<&'a str> {
    properties.get(name)?.downcast_ref().ok()
}

fn monitor_id((connector, vendor, product, serial): IdFields) -> MonitorId {
    MonitorId {
        connector,
        vendor,
        product,
        serial,
    }
}

fn desktop((serial, monitors, areas, properties): State) -> Result<Desktop, AppError> {
    let mut known = Vec::new();
    let mut on: Vec<Output> = Vec::new();
    let mut off = Vec::new();
    let mut for_lease = Vec::new();
    for (id, modes, properties) in monitors {
        let id = monitor_id(id);
        let mut current = None;
        let mut offered = Vec::new();
        for (name, width, height, rate, _, scales, properties) in modes {
            let size = u32::try_from(width).ok().zip(u32::try_from(height).ok());
            let Some(resolution) =
                size.and_then(|(width, height)| Resolution::new(width, height).ok())
            else {
                continue;
            };
            let mode = Mode {
                id: ModeId {
                    id: name,
                    resolution,
                    refresh_rate_millihertz: (rate * 1000.).round() as u32,
                    variable: text(&properties, "refresh-rate-mode") == Some("variable"),
                },
                scales,
                preferred: flag(&properties, "is-preferred") == Some(true),
                interlaced: flag(&properties, "is-interlaced") == Some(true),
            };
            if flag(&properties, "is-current") == Some(true) {
                current = Some(mode.id.clone());
            }
            offered.push(mode);
        }
        let in_use = areas.iter().any(|area| {
            area.5
                .iter()
                .any(|(connector, ..)| *connector == id.connector)
        });
        match current.filter(|_| in_use) {
            Some(mode) => on.push(Output {
                monitor: id.clone(),
                mode,
                picture: Picture {
                    underscanning: flag(&properties, "is-underscanning"),
                    color_mode: number(&properties, "color-mode"),
                    rgb_range: number(&properties, "rgb-range"),
                },
            }),
            None if flag(&properties, "is-for-lease") == Some(true) => for_lease.push(id.clone()),
            None => off.push(id.clone()),
        }
        known.push(Monitor {
            name: text(&properties, "display-name")
                .unwrap_or(&id.connector)
                .to_owned(),
            id,
            modes: offered,
        });
    }

    let areas = areas
        .into_iter()
        .map(|(x, y, scale, transform, primary, monitors, _)| {
            let outputs: Option<Vec<Output>> = monitors
                .into_iter()
                .map(|id| {
                    let id = monitor_id(id);
                    on.iter().find(|output| output.monitor == id).cloned()
                })
                .collect();
            let outputs = outputs.ok_or_else(|| {
                AppError::backend(
                    "gnome_display_config_unclear",
                    "GNOME shows a part of the desktop on a monitor without a mode.",
                    None,
                )
            })?;
            Ok(Area {
                x,
                y,
                scale,
                transform,
                primary,
                outputs,
            })
        })
        .collect::<Result<_, AppError>>()?;

    Ok(Desktop {
        serial,
        monitors: known,
        layout: Layout {
            mode: number(&properties, "layout-mode").unwrap_or(LOGICAL_LAYOUT),
            areas,
            off,
            for_lease,
        },
        can_set_layout_mode: flag(&properties, "supports-changing-layout-mode") == Some(true),
        one_scale_for_all: flag(&properties, "global-scale-required") == Some(true),
    })
}

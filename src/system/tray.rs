//! The icon next to the clock, which is all there is while the window is closed.

use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

use crate::{error::AppError, settings::PauseChoice, words::pause_label_for};

const NAME: &str = "Stretched X";
const SHOW: &str = "show";
const RESTORE: &str = "restore";
const PAUSES: [(&str, Option<PauseChoice>); 4] = [
    ("pause-quarter", Some(PauseChoice::QuarterHour)),
    ("pause-hour", Some(PauseChoice::Hour)),
    ("pause-indefinite", Some(PauseChoice::Indefinite)),
    ("resume", None),
];
const QUIT: &str = "quit";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Restore,
    Pause(Option<PauseChoice>),
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    status: MenuItem,
    restore: MenuItem,
    pauses: [MenuItem; 4],
}

impl Tray {
    /// Must be called on the thread that handles window messages.
    pub fn new(on_action: impl Fn(TrayAction) + Send + Sync + 'static) -> Result<Self, AppError> {
        Self::build(on_action).map_err(|error| {
            AppError::backend(
                "tray_failed",
                format!("Could not add the icon next to the clock: {error}"),
                None,
            )
        })
    }

    fn build(
        on_action: impl Fn(TrayAction) + Send + Sync + 'static,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let status = MenuItem::new(NAME, false, None);
        let restore = MenuItem::with_id(RESTORE, "Restore desktop", false, None);
        let pauses =
            PAUSES.map(|(id, choice)| MenuItem::with_id(id, pause_label_for(choice), false, None));
        let menu = Menu::with_items(&[
            &status,
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(SHOW, "Open Stretched X", true, None),
            &restore,
            &PredefinedMenuItem::separator(),
            &pauses[0],
            &pauses[1],
            &pauses[2],
            &pauses[3],
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(QUIT, "Quit", true, None),
        ])?;

        let on_action = std::sync::Arc::new(on_action);
        let on_click = std::sync::Arc::clone(&on_action);
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                on_click(TrayAction::Show);
            }
        }));
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(
            move |event: MenuEvent| match event.id().as_ref() {
                SHOW => on_action(TrayAction::Show),
                RESTORE => on_action(TrayAction::Restore),
                QUIT => on_action(TrayAction::Quit),
                id => {
                    if let Some((_, choice)) = PAUSES.iter().find(|(key, _)| *key == id) {
                        on_action(TrayAction::Pause(*choice));
                    }
                }
            },
        )));

        let picture = Icon::from_rgba(include_bytes!("../../assets/icon32.rgba").to_vec(), 32, 32)?;
        let icon = TrayIconBuilder::new()
            .with_icon(picture)
            .with_tooltip(NAME)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        Ok(Self {
            icon,
            status,
            restore,
            pauses,
        })
    }

    pub fn update(&self, status: &str, can_restore: bool, paused: bool) {
        self.status.set_text(status);
        self.restore.set_enabled(can_restore);
        for (item, (_, choice)) in self.pauses.iter().zip(PAUSES) {
            item.set_enabled(choice.is_none() == paused);
        }
        if let Err(error) = self.icon.set_tooltip(Some(format!("{NAME}\n{status}"))) {
            tracing::warn!(%error, "could not update the tray icon");
        }
    }
}

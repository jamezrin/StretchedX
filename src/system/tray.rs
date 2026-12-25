//! The icon next to the clock, which is all there is while the window is closed.

use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

use crate::error::AppError;

const NAME: &str = "Stretched X";
const SHOW: &str = "show";
const RESTORE: &str = "restore";
const QUIT: &str = "quit";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Restore,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    status: MenuItem,
    restore: MenuItem,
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
        let menu = Menu::with_items(&[
            &status,
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(SHOW, "Open Stretched X", true, None),
            &restore,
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
                _ => {}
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
        })
    }

    pub fn update(&self, status: &str, can_restore: bool) {
        self.status.set_text(status);
        self.restore.set_enabled(can_restore);
        if let Err(error) = self.icon.set_tooltip(Some(format!("{NAME}\n{status}"))) {
            tracing::warn!(%error, "could not update the tray icon");
        }
    }
}

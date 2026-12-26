//! The icon next to the clock, which is all there is while the window is closed.

use std::cell::RefCell;

use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
};

use uuid::Uuid;

use crate::{error::AppError, settings::PauseChoice, system::TrayGame, words::pause_label_for};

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Restore,
    Pause(Option<PauseChoice>),
    Preset(Uuid, String),
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    menu: Menu,
    presets: RefCell<Option<Submenu>>,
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
                    } else if let Some(action) = preset_action(id) {
                        on_action(action);
                    }
                }
            },
        )));

        let picture = Icon::from_rgba(include_bytes!("../../assets/icon32.rgba").to_vec(), 32, 32)?;
        let icon = TrayIconBuilder::new()
            .with_icon(picture)
            .with_tooltip(NAME)
            .with_menu(Box::new(menu.clone()))
            .with_menu_on_left_click(false)
            .build()?;
        Ok(Self {
            icon,
            menu,
            presets: RefCell::default(),
            status,
            restore,
            pauses,
        })
    }

    pub fn update_presets(&self, games: &[TrayGame]) {
        if let Err(error) = self.replace_presets(games) {
            tracing::warn!(%error, "could not update the tray presets");
        }
    }

    fn replace_presets(&self, games: &[TrayGame]) -> tray_icon::menu::Result<()> {
        let mut current = self.presets.borrow_mut();
        if let Some(previous) = current.as_ref() {
            self.menu.remove(previous)?;
            *current = None;
        }
        if games.is_empty() {
            return Ok(());
        }
        let presets = Submenu::new("Presets", true);
        for game in games {
            let choices = Submenu::new(menu_text(&game.name), !game.locked);
            choices.append(&CheckMenuItem::new(
                menu_text(&game.active),
                false,
                true,
                None,
            ))?;
            for name in &game.others {
                // A delayed click must still identify the same game and preset after a reorder.
                choices.append(&MenuItem::with_id(
                    format!("preset:{}:{name}", game.id),
                    menu_text(name),
                    !game.locked,
                    None,
                ))?;
            }
            presets.append(&choices)?;
        }
        // Immediately below Restore desktop.
        self.menu.insert(&presets, 4)?;
        *current = Some(presets);
        Ok(())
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

// Windows treats ampersands as mnemonics and tabs as the start of a shortcut label.
fn menu_text(name: &str) -> String {
    name.replace(char::is_control, " ").replace('&', "&&")
}

fn preset_action(id: &str) -> Option<TrayAction> {
    let (game, name) = id.strip_prefix("preset:")?.split_once(':')?;
    Some(TrayAction::Preset(game.parse().ok()?, name.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_formatting_does_not_change_which_preset_is_selected() {
        let game = Uuid::nil();
        let name = "Aim & shoot: 4:3\tCtrl+Q";
        assert_eq!(menu_text(name), "Aim && shoot: 4:3 Ctrl+Q");
        assert_eq!(
            preset_action(&format!("preset:{game}:{name}")),
            Some(TrayAction::Preset(game, name.into()))
        );
        assert_eq!(preset_action("preset:missing:Default"), None);
    }
}

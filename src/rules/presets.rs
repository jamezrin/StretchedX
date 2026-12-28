use std::mem;

use crate::{
    domain::{DisplayPreset, GameProfile, profile::validate_preset_names},
    error::AppError,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresetChange {
    Create(String),
    Rename(String),
    Select(String),
    Remove,
}

/// Only the monitor and display choices belong to a preset. The game and its automation stay put.
pub fn change(game: &mut GameProfile, change: PresetChange) -> Result<(), AppError> {
    match change {
        PresetChange::Create(name) => {
            let name = name.trim();
            validate_preset_names(
                [name, &game.preset_name]
                    .into_iter()
                    .chain(game.presets.iter().map(|p| p.name.as_str())),
            )?;
            game.presets.push(DisplayPreset {
                id: game.preset_id.replace(uuid::Uuid::new_v4()),
                name: mem::replace(&mut game.preset_name, name.to_owned()),
                target_display_id: game.target_display_id.clone(),
                display_settings: game.display_settings.clone(),
            });
        }
        PresetChange::Rename(name) => {
            let name = name.trim();
            validate_preset_names(
                std::iter::once(name).chain(game.presets.iter().map(|p| p.name.as_str())),
            )?;
            game.preset_name = name.to_owned();
        }
        PresetChange::Select(name) => {
            if game.preset_name == name {
                return Ok(());
            }
            let preset = game
                .presets
                .iter_mut()
                .find(|p| p.name == name)
                .ok_or_else(|| {
                    AppError::validation("preset_not_found", "Choose a preset saved for this game.")
                })?;
            mem::swap(&mut game.preset_id, &mut preset.id);
            mem::swap(&mut game.preset_name, &mut preset.name);
            mem::swap(&mut game.target_display_id, &mut preset.target_display_id);
            mem::swap(&mut game.display_settings, &mut preset.display_settings);
        }
        PresetChange::Remove => {
            if game.presets.is_empty() {
                return Err(AppError::validation(
                    "last_preset",
                    "Keep at least one preset for this game.",
                ));
            }
            let preset = game.presets.remove(0);
            game.preset_id = preset.id;
            game.preset_name = preset.name;
            game.target_display_id = preset.target_display_id;
            game.display_settings = preset.display_settings;
        }
    }
    Ok(())
}

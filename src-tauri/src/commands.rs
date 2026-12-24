use std::path::PathBuf;

use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_opener::OpenerExt;
use uuid::Uuid;

use crate::{
    app::{AppService, AppStatus, FoundGames},
    domain::{Display, DisplaySettings, GameProfile},
    error::AppError,
    programs::Program,
    settings::AppSettings,
};

#[tauri::command]
pub async fn get_status(service: State<'_, AppService>) -> Result<AppStatus, AppError> {
    Ok(service.get_status().await)
}

#[tauri::command]
pub async fn list_profiles(service: State<'_, AppService>) -> Result<Vec<GameProfile>, AppError> {
    service.list_profiles().await
}

#[tauri::command]
pub async fn save_profile(
    service: State<'_, AppService>,
    profile: GameProfile,
) -> Result<(), AppError> {
    service.save_profile(profile).await
}

#[tauri::command]
pub async fn delete_profile(
    service: State<'_, AppService>,
    profile_id: Uuid,
) -> Result<(), AppError> {
    service.delete_profile(profile_id).await
}

#[tauri::command]
pub async fn list_displays(service: State<'_, AppService>) -> Result<Vec<Display>, AppError> {
    service.list_displays().await
}

#[tauri::command]
pub async fn apply_profile(
    service: State<'_, AppService>,
    profile_id: Uuid,
) -> Result<(), AppError> {
    service.apply_profile(profile_id).await
}

#[tauri::command]
pub async fn restore_desktop(service: State<'_, AppService>) -> Result<(), AppError> {
    service.restore_desktop().await
}

#[tauri::command]
pub async fn set_automation_paused(
    service: State<'_, AppService>,
    paused: bool,
) -> Result<(), AppError> {
    service.set_automation_paused(paused).await
}

#[tauri::command]
pub async fn test_profile(
    service: State<'_, AppService>,
    profile_id: Uuid,
) -> Result<(), AppError> {
    service.test_profile(profile_id).await
}

#[tauri::command]
pub async fn keep_test(service: State<'_, AppService>) -> Result<(), AppError> {
    service.keep_test().await
}

#[tauri::command]
pub async fn revert_test(service: State<'_, AppService>) -> Result<(), AppError> {
    service.revert_test().await
}

#[tauri::command]
pub async fn find_games(service: State<'_, AppService>) -> Result<FoundGames, AppError> {
    service.find_games().await
}

/// Lets the user pick a program's file. Returns `None` when they change their mind.
#[tauri::command]
pub async fn choose_program(
    window: WebviewWindow,
    start_folder: Option<PathBuf>,
) -> Result<Option<Program>, AppError> {
    #[cfg(windows)]
    {
        let picked = window
            .hwnd()
            .map(|owner| crate::programs::choose(owner, start_folder))
            .map_err(|error| {
                AppError::backend(
                    "program_picker_failed",
                    format!("Could not open the file picker: {error}"),
                    None,
                )
            })?;
        picked.await
    }
    #[cfg(not(windows))]
    {
        let _ = (window, start_folder);
        Err(AppError::unsupported(
            "unsupported_program_picker",
            "Choosing a program is only available on Windows.",
        ))
    }
}

#[tauri::command]
pub async fn gamescope_launch_options(
    service: State<'_, AppService>,
    settings: DisplaySettings,
) -> Result<String, AppError> {
    service.gamescope_launch_options(&settings).await
}

fn steam_launch_url(app_id: u32) -> Result<String, AppError> {
    if app_id == 0 {
        return Err(AppError::validation(
            "invalid_steam_app_id",
            "A positive numeric Steam app ID is required.",
        ));
    }
    Ok(format!("steam://rungameid/{app_id}"))
}

#[tauri::command]
pub fn launch_steam_game(app: AppHandle, app_id: u32) -> Result<(), AppError> {
    let url = steam_launch_url(app_id)?;
    app.opener().open_url(url, None::<&str>).map_err(|error| {
        AppError::backend(
            "steam_launch_failed",
            format!("Could not open the game in Steam: {error}"),
            None,
        )
    })
}

#[tauri::command]
pub async fn get_settings(service: State<'_, AppService>) -> Result<AppSettings, AppError> {
    Ok(service.get_settings().await)
}

#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    service: State<'_, AppService>,
    settings: AppSettings,
) -> Result<(), AppError> {
    settings.validate()?;
    let previous = service.get_settings().await;
    let requested_start_with_os = settings.start_with_os;
    let autostart_changed = previous.start_with_os != requested_start_with_os;
    if autostart_changed {
        set_autostart(&app, requested_start_with_os)?;
    }
    if let Err(error) = service.save_settings(settings).await {
        if autostart_changed {
            let _ = set_autostart(&app, previous.start_with_os);
        }
        return Err(error);
    }
    Ok(())
}

pub fn set_autostart(app: &AppHandle, enabled: bool) -> Result<(), AppError> {
    let autolaunch = app.autolaunch();
    let result = if enabled {
        autolaunch.enable()
    } else {
        autolaunch.disable()
    };
    result.map_err(|error| {
        AppError::backend(
            "autostart_update_failed",
            format!("Could not update start-with-OS integration: {error}"),
            None,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::steam_launch_url;

    #[test]
    fn steam_launch_url_accepts_only_a_positive_numeric_app_id() {
        assert_eq!(
            steam_launch_url(252_490).unwrap(),
            "steam://rungameid/252490"
        );
        assert_eq!(
            steam_launch_url(0).unwrap_err().code(),
            "invalid_steam_app_id"
        );
    }
}

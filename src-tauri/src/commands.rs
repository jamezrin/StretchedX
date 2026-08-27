use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;
use uuid::Uuid;

use crate::{
    app::{AppService, AppStatus, SteamGamePayload},
    domain::{Display, DisplaySettings, GameProfile},
    error::AppError,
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
pub async fn discover_steam(
    service: State<'_, AppService>,
) -> Result<Vec<SteamGamePayload>, AppError> {
    service.discover_steam().await
}

#[tauri::command]
pub async fn gamescope_launch_options(
    service: State<'_, AppService>,
    settings: DisplaySettings,
) -> Result<String, AppError> {
    service.gamescope_launch_options(&settings).await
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

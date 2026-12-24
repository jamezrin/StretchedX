use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{
    App, AppHandle, Manager,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use crate::app::{AppService, AppStatus};

const SHOW_ID: &str = "show";
const STATUS_ID: &str = "active-status";
const RESTORE_ID: &str = "restore";
const QUIT_ID: &str = "quit";

pub struct TrayMenuState {
    status: MenuItem<tauri::Wry>,
}

#[derive(Default)]
pub struct ExitCoordinator(AtomicBool);

pub fn setup(app: &App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, SHOW_ID, "Show Stretched X", true, None::<&str>)?;
    let status = MenuItem::with_id(app, STATUS_ID, "No active profile", false, None::<&str>)?;
    let restore = MenuItem::with_id(app, RESTORE_ID, "Restore Desktop", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT_ID, "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &status, &restore, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .tooltip("Stretched X")
        .on_menu_event(|app, event| match event.id().as_ref() {
            SHOW_ID => show_window(app),
            RESTORE_ID => restore_desktop(app.clone()),
            QUIT_ID => graceful_quit(app.clone()),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    app.manage(TrayMenuState { status });
    Ok(())
}

pub fn update(app: &AppHandle, status: &AppStatus) {
    let Some(menu) = app.try_state::<TrayMenuState>() else {
        return;
    };
    let active_text = match status.active_profile_ids.len() {
        0 => "No active profile".to_owned(),
        1 => "1 active profile".to_owned(),
        count => format!("{count} active profiles"),
    };
    let _ = menu.status.set_text(active_text);
}

pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn restore_desktop(app: AppHandle) {
    let service = app.state::<AppService>().inner().clone();
    tauri::async_runtime::spawn(async move {
        let _ = service.restore_desktop().await;
    });
}

pub fn graceful_quit(app: AppHandle) {
    let Some(coordinator) = app.try_state::<ExitCoordinator>() else {
        return;
    };
    if coordinator
        .0
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let service = app.state::<AppService>().inner().clone();
    tauri::async_runtime::spawn(async move {
        if service.shutdown().await.is_ok() {
            app.exit(0);
        } else if let Some(coordinator) = app.try_state::<ExitCoordinator>() {
            coordinator.0.store(false, Ordering::Release);
            // Quit was refused because the desktop could not be restored. The window explains it.
            show_window(&app);
        }
    });
}

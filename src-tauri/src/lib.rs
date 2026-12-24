pub mod app;
pub mod automation;
pub mod backend;
pub mod commands;
pub mod domain;
pub mod error;
pub mod integrations;
pub mod notice;
pub mod observability;
pub mod process;
pub mod programs;
pub mod settings;
pub mod storage;
pub mod tray;

use std::sync::Arc;

use app::{AppEvent, AppPaths, AppService, EventSink};
use process::SystemProcessSource;
use tauri::{Emitter, Manager};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_notification::NotificationExt;

/// Passed by the start-with-OS entry so signing in does not open a window.
const MINIMIZED_ARGUMENT: &str = "--minimized";

struct TauriEventSink(tauri::AppHandle);

impl EventSink for TauriEventSink {
    fn emit(&self, event: AppEvent) {
        match &event {
            AppEvent::Automation(payload) => {
                tracing::info!(event = ?payload.event, "automation state changed");
            }
            AppEvent::Critical(error) => {
                tracing::error!(
                    category = ?error.category,
                    code = error.code(),
                    platform_code = error.platform_code,
                    message = %error.message,
                    "critical application error"
                );
            }
            AppEvent::DesktopRecovered => {
                tracing::info!("restored the desktop left by an unclean exit");
            }
            AppEvent::Status(_) | AppEvent::TestCountdown(_) => {}
        }
        notify(&self.0, &event);
        let result = match event {
            AppEvent::Status(payload) => {
                tray::update(&self.0, &payload);
                self.0.emit("app-status", payload)
            }
            AppEvent::Automation(payload) => self.0.emit("automation-event", payload),
            AppEvent::TestCountdown(payload) => self.0.emit("test-countdown", payload),
            AppEvent::Critical(payload) => self.0.emit("critical-error", payload),
            AppEvent::DesktopRecovered => Ok(()),
        };
        if let Err(error) = result {
            tracing::warn!(%error, "could not emit a Tauri event");
        }
    }
}

/// Shows a system notification unless the user is already looking at the window.
fn notify(app: &tauri::AppHandle, event: &AppEvent) {
    if notice::for_event(event, None).is_none() {
        return;
    }
    let is_watching = app
        .get_webview_window("main")
        .is_some_and(|window| window.is_focused().unwrap_or(false));
    if is_watching && *event != AppEvent::DesktopRecovered {
        return;
    }

    let app = app.clone();
    let event = event.clone();
    tauri::async_runtime::spawn(async move {
        let game = match (&event, app.try_state::<AppService>()) {
            (AppEvent::Automation(payload), Some(service)) => {
                let profiles = service.list_profiles().await.unwrap_or_default();
                profiles
                    .into_iter()
                    .find(|profile| Some(profile.id) == payload.profile_id())
                    .map(|profile| profile.game.name)
            }
            _ => None,
        };
        let Some(notice) = notice::for_event(&event, game.as_deref()) else {
            return;
        };
        let shown = app
            .notification()
            .builder()
            .title(notice.title)
            .body(notice.body)
            .show();
        if let Err(error) = shown {
            tracing::warn!(%error, "could not show a notification");
        }
    });
}

pub fn run() {
    let app = tauri::Builder::default()
        // Must stay first: a second launch exits here, before it can touch the display or the
        // recovery journal that the running instance owns.
        .plugin(tauri_plugin_single_instance::init(|app, arguments, _| {
            if !arguments
                .iter()
                .any(|argument| argument == MINIMIZED_ARGUMENT)
            {
                tray::show_window(app);
            }
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![MINIMIZED_ARGUMENT]),
        ))
        .setup(|app| {
            let data_directory = app.path().app_config_dir()?;
            let log_guard = observability::initialize(&data_directory)?;
            tracing::info!(
                app_config_directory = %data_directory.display(),
                "starting Stretched X"
            );
            app.manage(log_guard);
            let service = tauri::async_runtime::block_on(AppService::from_platform(
                AppPaths::in_directory(data_directory),
                Arc::new(TauriEventSink(app.handle().clone())),
            ))?;
            let start_with_os =
                tauri::async_runtime::block_on(service.get_settings()).start_with_os;
            let runs_in_background = service.runs_in_background();
            if start_with_os
                && let Err(error) = commands::set_autostart(app.handle(), runs_in_background)
            {
                tracing::warn!(%error, "could not repair start-with-OS integration");
            }
            app.manage(service.clone());
            app.manage(tray::ExitCoordinator::default());
            if runs_in_background {
                tray::setup(app)?;
            }
            tray::update(
                app.handle(),
                &tauri::async_runtime::block_on(service.get_status()),
            );
            tauri::async_runtime::block_on(service.recover_at_startup());
            tauri::async_runtime::block_on(
                service.start_automation(Arc::new(SystemProcessSource::default())),
            )?;

            if runs_in_background
                && std::env::args().any(|argument| argument == MINIMIZED_ARGUMENT)
                && let Some(window) = app.get_webview_window("main")
            {
                window.hide()?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::list_profiles,
            commands::save_profile,
            commands::delete_profile,
            commands::list_displays,
            commands::apply_profile,
            commands::restore_desktop,
            commands::set_automation_paused,
            commands::test_profile,
            commands::keep_test,
            commands::revert_test,
            commands::find_games,
            commands::choose_program,
            commands::gamescope_launch_options,
            commands::launch_steam_game,
            commands::get_settings,
            commands::save_settings,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let service = window.app_handle().state::<AppService>();
                api.prevent_close();
                if service.close_to_tray() {
                    let _ = window.hide();
                } else {
                    tray::graceful_quit(window.app_handle().clone());
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Stretched X");

    app.run(|app, event| match event {
        tauri::RunEvent::ExitRequested { api, .. } => {
            let service = app.state::<AppService>();
            if !service.shutdown_complete() {
                api.prevent_exit();
                tray::graceful_quit(app.clone());
            }
        }
        tauri::RunEvent::Exit => {
            if let Some(service) = app.try_state::<AppService>() {
                service.note_runtime_exit();
            }
            // Exit is post-decision and cannot be prevented. Weak task ownership and the service
            // Drop fallback cover forced runtime teardown after this point.
        }
        _ => {}
    });
}

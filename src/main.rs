//! What happens before the interface runs, in order.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::{process::ExitCode, sync::Arc, time::Duration};

use futures::channel::mpsc;
use stretchedx_lib::{
    app::{AppPaths, AppService},
    observability,
    process::SystemProcessSource,
    system::{
        autostart::MINIMIZED,
        single_instance::{Claim, claim},
    },
    ui::{
        model::CommandSink,
        windows::{self, Start},
    },
    words::explain,
};

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            say(&format!("Stretched X couldn’t start. {problem}"));
            ExitCode::FAILURE
        }
    }
}

fn start() -> Result<(), String> {
    let folder = AppPaths::standard().map_err(|error| explain(&error))?;
    let minimised = std::env::args().any(|argument| argument == MINIMIZED);
    let token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    // Must stay first: a second copy ends here, before it can touch the display or the recovery
    // file that the running one owns.
    //
    // The setting to start minimised does not count here: starting it by hand again always shows
    // the window of the running copy.
    let claimed = claim(&folder, !minimised, token.as_deref())
        .map_err(|error| format!("It can’t use its folder {}: {error}", folder.display()))?;
    let listener = match claimed {
        Claim::First(listener) => listener,
        Claim::AlreadyRunning => return Ok(()),
    };
    let _log = observability::initialize(&folder).map_err(|error| error.message)?;
    tracing::info!(folder = %folder.display(), version = env!("CARGO_PKG_VERSION"), "starting Stretched X");

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    let (sender, commands) = mpsc::unbounded();
    let service = runtime
        .block_on(AppService::from_platform(
            AppPaths::in_directory(folder),
            Arc::new(CommandSink(sender.clone())),
        ))
        .map_err(|error| explain(&error))?;
    if minimised && runtime.block_on(service.is_not_needed_unseen()) {
        tracing::info!("there is nothing to watch for, so ending again");
        return runtime
            .block_on(service.shutdown())
            .map_err(|error| explain(&error));
    }
    runtime.spawn(watch(service.clone()));

    windows::run(Start {
        minimised: runtime.block_on(service.starts_minimised(minimised)),
        service: service.clone(),
        runtime: runtime.handle().clone(),
        sender,
        commands,
        system: windows::system(),
        listener,
        token,
    });

    // Quitting has done this already, so here it only tells how that went.
    let ended = runtime.block_on(service.shutdown());
    runtime.shutdown_timeout(Duration::from_secs(1));
    ended.map_err(|error| explain(&error))
}

/// Undoes what an unclean exit left behind, then watches for games.
async fn watch(service: AppService) {
    if service.get_settings().await.start_with_os
        && let Err(error) = stretchedx_lib::system::autostart::repair()
    {
        tracing::warn!(message = %error.message, "could not repair starting at sign-in");
    }
    service.recover_at_startup().await;
    let source = Arc::new(SystemProcessSource::default());
    if let Err(error) = service.start_automation(source).await {
        tracing::error!(code = error.code(), message = %error.message, "could not watch for games");
    }
}

#[cfg(windows)]
fn say(problem: &str) {
    use ::windows::{
        Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
        core::{HSTRING, w},
    };
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(problem),
            w!("Stretched X"),
            MB_OK | MB_ICONERROR,
        )
    };
}

#[cfg(not(windows))]
fn say(problem: &str) {
    eprintln!("{problem}");
}

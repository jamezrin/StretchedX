//! What happens before the interface runs, in order.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::{
    path::Path,
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use futures::channel::mpsc;
use stretchedx_lib::{
    app::{AppPaths, AppService},
    observability,
    process::SystemProcessSource,
    system::{
        autostart::MINIMIZED,
        single_instance::{
            Activation, Claim, LaunchPreset, claim, claim_launch, wait_for_ending_copy,
        },
    },
    ui::{
        model::{Command, CommandSink},
        windows::{self, Start},
    },
    update,
    words::explain,
};

fn main() -> ExitCode {
    #[cfg(target_os = "linux")]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("launch")) {
        return stretchedx_lib::launch::wrap(std::env::args_os().skip(2).collect());
    }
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
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let launch = LaunchPreset::parse(&args)?;
    let minimised = args.iter().any(|argument| argument == MINIMIZED);
    let token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    if args.iter().any(|argument| argument == update::UPDATED) {
        wait_for_ending_copy(&folder);
    }
    // Must stay first: a second copy ends here, before it can touch the display or the recovery
    // file that the running one owns.
    //
    // The setting to start minimised does not count here: starting it by hand again always shows
    // the window of the running copy.
    let claimed = if let Some(request) = launch {
        claim_launch(&folder, request).map_err(|error| error.to_string())?
    } else {
        claim(&folder, !minimised, token.as_deref())
            .map_err(|error| format!("It can’t use its folder {}: {error}", folder.display()))?
    };
    let listener = match claimed {
        Claim::First(listener) => listener,
        Claim::AlreadyRunning => return Ok(()),
    };
    let _log = observability::initialize(&folder).map_err(|error| error.message)?;
    tracing::info!(folder = %folder.display(), version = update::running_version(), "starting Stretched X");
    #[cfg(windows)]
    stretchedx_lib::system::installation::announce();
    // Asked now, because Linux has no good answer any more once the file was replaced.
    let program = std::env::current_exe().ok();
    if let Some(program) = &program {
        update::clean_up(program);
        #[cfg(windows)]
        stretchedx_lib::system::installation::refresh_version(program);
    }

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
    // Accept simultaneous starts while recovery runs, with the cold request first.
    if let Some(launch) = launch {
        let _ = sender.unbounded_send(Command::LaunchPreset(launch));
    }
    let starts = sender.clone();
    listener.listen_for_activation(move |activation| {
        let _ = starts.unbounded_send(match activation {
            Activation::Show(token) => Command::Show(token),
            Activation::Launch(launch) => Command::LaunchPreset(launch),
        });
    });
    // Do not dispatch queued shortcuts until startup recovery has finished and the
    // process source is available, even when the first copy started without a shortcut.
    runtime.block_on(watch(service.clone()));

    let start_again = Arc::new(AtomicBool::new(false));
    windows::run(Start {
        minimised: runtime.block_on(service.starts_minimised(minimised)),
        service: service.clone(),
        runtime: runtime.handle().clone(),
        sender,
        commands,
        system: windows::system(),
        token,
        start_again: start_again.clone(),
    });

    // Quitting has done this already, so here it only tells how that went.
    let ended = runtime.block_on(service.shutdown());
    runtime.shutdown_timeout(Duration::from_secs(1));
    // Only now, when the desktop is back and nothing can stop the app from ending any more.
    if let Some(program) = &program {
        update_program(program, start_again.load(Ordering::Relaxed));
    }
    ended.map_err(|error| explain(&error))
}

fn update_program(program: &Path, start_again: bool) {
    match update::finish(program) {
        Ok(true) => tracing::info!("the new version is in place"),
        Ok(false) => {}
        Err(error) => tracing::error!(%error, "could not put the new version in place"),
    }
    // If that failed, this is the old one, which is better than nothing.
    if start_again && let Err(error) = update::start_again(program) {
        tracing::error!(%error, "could not start again");
    }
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

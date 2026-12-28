//! Opening, hiding and quitting, and reaching someone while there is no window.
//!
//! GPUI cannot hide a window, so closing one destroys it and gives back what the graphics need. The
//! [`Model`] and the service behind it go on.

use std::{
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use futures::{
    StreamExt as _,
    channel::mpsc,
    future::{Either, select},
};
use gpui::{
    App, AppContext as _, AsyncApp, Bounds, Entity, GraphicalEnvironment, Pixels, QuitMode, Size,
    Subscription, SystemNotification, Task, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowHandle, WindowOptions, WindowingRequest, px, size,
};

use super::{
    model::{Command, Model, System, Updates},
    shell::{self, Page, Shell},
    text_field::Leave,
    title_bar,
};
use crate::{
    app::{AppEvent, AppService, FoundGames},
    error::AppError,
    notice,
    programs::find_picture,
    system::TrayGame,
    update::Updater,
    words::{restore_action, status_line},
};

const APP_ID: &str = "com.jamezrin.stretchedx";
const NAME: &str = "Stretched X";
/// At sign-in, Windows starts programs before its taskbar is ready for icons.
const TRY_TRAY_AGAIN: Duration = Duration::from_secs(2);
const SIZE: (f32, f32) = (984., 660.);
const SMALLEST: (f32, f32) = (760., 520.);

/// The icon next to the clock.
pub trait StatusIcon {
    fn update(&self, status: &str, can_restore: bool, paused: bool);
    fn update_presets(&self, games: &[TrayGame]);
}

#[cfg(windows)]
impl StatusIcon for crate::system::tray::Tray {
    fn update_presets(&self, games: &[TrayGame]) {
        Self::update_presets(self, games);
    }

    fn update(&self, status: &str, can_restore: bool, paused: bool) {
        Self::update(self, status, can_restore, paused);
    }
}

pub type AddTray = Box<dyn FnMut() -> Result<Box<dyn StatusIcon>, AppError>>;

/// What the program has ready before there is an interface.
pub struct Start {
    pub service: AppService,
    pub runtime: tokio::runtime::Handle,
    pub sender: mpsc::UnboundedSender<Command>,
    pub commands: mpsc::UnboundedReceiver<Command>,
    pub system: System,
    /// Whether to begin without a window.
    pub minimised: bool,
    /// Lets the first window come to the front on Wayland.
    pub token: Option<String>,
    /// Is set when the app ends only to start again.
    pub start_again: Arc<AtomicBool>,
}

/// Runs the interface until someone quits.
pub fn run(start: Start) {
    #[cfg(target_os = "linux")]
    let application = gpui_platform::linux(gpui::WindowingModes::all());
    #[cfg(not(target_os = "linux"))]
    let application = gpui_platform::application();
    application
        .with_quit_mode(QuitMode::Explicit)
        .with_windowing(WindowingRequest::Headless)
        .run(move |cx: &mut App| {
            let Start {
                service,
                runtime,
                sender,
                commands,
                system,
                minimised,
                token,
                start_again,
            } = start;
            let add_tray = service
                .runs_in_background()
                .then(|| system_tray(&sender))
                .flatten();
            if !minimised {
                let _ = sender.unbounded_send(Command::Show(token));
            }
            let model = cx.new(|cx| Model::new(service.clone(), runtime, sender, system, cx));
            let mut windows = Windows::new(model, service, add_tray);
            windows.frees_graphics = true;
            windows.start_again = start_again;
            cx.spawn(async move |cx| windows.run(commands, cx).await)
                .detach();
        });
}

/// What this computer can do for the app.
#[cfg(windows)]
pub fn system() -> System {
    use crate::integrations::{steam::SteamDiscovery, steam_program::find_program};
    use futures::FutureExt as _;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;

    System {
        set_autostart: crate::system::autostart::set,
        create_shortcut: Some(Arc::new(crate::system::desktop::create)),
        has_tray: true,
        register_shortcut: Some(Rc::new(crate::system::shortcut::register)),
        exe_only: true,
        choose_program: Some(Rc::new(|window, steam_app_id| {
            let owner = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
                Ok(RawWindowHandle::Win32(handle)) => HWND(handle.hwnd.get() as *mut _),
                _ => HWND::default(),
            };
            crate::programs::choose(owner, steam_app_id).boxed()
        })),
        find_games: Arc::new(FoundGames::look),
        open_launcher: Arc::new(crate::integrations::launchers::open),
        find_program: Arc::new(|game| find_program(&SteamDiscovery::standard_roots(), game)),
        find_picture: Arc::new(find_picture),
        updates: updates(),
        show_on_discord: Some(crate::integrations::discord::for_this_program()),
    }
}

/// What this computer can do for the app.
#[cfg(not(windows))]
pub fn system() -> System {
    System {
        set_autostart: crate::system::autostart::set,
        create_shortcut: Some(Arc::new(crate::system::desktop::create)),
        has_tray: false,
        exe_only: false,
        find_games: Arc::new(FoundGames::look),
        open_launcher: Arc::new(crate::integrations::launchers::open),
        find_picture: Arc::new(find_picture),
        updates: updates(),
        show_on_discord: Some(crate::integrations::discord::for_this_program()),
        ..System::default()
    }
}

fn updates() -> Option<Updates> {
    let updater = Arc::new(Updater::for_this_program()?);
    let downloader = updater.clone();
    Some(Updates {
        look: Arc::new(move |prereleases| updater.look(prereleases)),
        download: Arc::new(move |release| downloader.download(release)),
    })
}

#[cfg(windows)]
fn system_tray(commands: &mpsc::UnboundedSender<Command>) -> Option<AddTray> {
    use crate::system::tray::{Tray, TrayAction};

    let commands = commands.clone();
    Some(Box::new(move || {
        let commands = commands.clone();
        let tray = Tray::new(move |action| {
            let _ = commands.unbounded_send(match action {
                TrayAction::Show => Command::Show(None),
                TrayAction::Restore => Command::Restore,
                TrayAction::Pause(choice) => Command::Pause(choice),
                TrayAction::Preset(id, name) => Command::Preset(id, name),
                TrayAction::Quit => Command::Quit,
            });
        })?;
        Ok(Box::new(tray))
    }))
}

#[cfg(not(windows))]
fn system_tray(_: &mpsc::UnboundedSender<Command>) -> Option<AddTray> {
    None
}

pub struct Windows {
    model: Entity<Model>,
    service: AppService,
    add_tray: Option<AddTray>,
    /// Keeps what the icon next to the clock says up to date.
    tray: Option<Subscription>,
    window: Option<WindowHandle<Shell>>,
    /// Where the window was and what it showed when it was closed.
    left: Option<(WindowBounds, Page)>,
    /// Tests have no graphics to give back.
    frees_graphics: bool,
    start_again: Arc<AtomicBool>,
}

impl Windows {
    /// `add_tray` is there where the app can go on without its window.
    pub fn new(model: Entity<Model>, service: AppService, add_tray: Option<AddTray>) -> Self {
        Self {
            model,
            service,
            add_tray,
            tray: None,
            window: None,
            left: None,
            frees_graphics: false,
            start_again: Arc::default(),
        }
    }

    /// Does what it is told until someone quits.
    pub async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Command>, cx: &mut AsyncApp) {
        cx.update(|cx| {
            shell::prepare(cx);
            cx.set_app_identity(APP_ID, NAME);
            let model = self.model.clone();
            // GPUI ends the program right after this when Windows shuts down or someone signs out.
            cx.on_app_quit(move |cx| {
                model.update(cx, |model, _| model.end());
                async {}
            })
            .detach();
            let model = self.model.clone();
            cx.on_system_notification_response(move |_, cx| {
                model.read(cx).send(Command::Show(None));
            });
        });
        let mut next_try = self.try_tray(cx);
        loop {
            let command = match &mut next_try {
                Some(wait) => match select(commands.next(), wait).await {
                    Either::Left((command, _)) => command,
                    Either::Right(_) => {
                        next_try = self.try_tray(cx);
                        continue;
                    }
                },
                None => commands.next().await,
            };
            let Some(command) = command else { return };
            if self.obey(command, cx).await {
                cx.update(|cx| cx.quit());
                return;
            }
        }
    }

    /// Adds the icon next to the clock, or returns when to try again.
    fn try_tray(&mut self, cx: &mut AsyncApp) -> Option<Task<()>> {
        let icon: Rc<dyn StatusIcon> = match self.add_tray.as_mut()?() {
            Ok(icon) => icon.into(),
            Err(error) => {
                tracing::warn!(code = error.code(), message = %error.message, "no tray icon yet");
                return Some(cx.background_executor().timer(TRY_TRAY_AGAIN));
            }
        };
        let mut previous = Vec::new();
        let mut say = move |model: &Model| {
            let Some(status) = model.status() else { return };
            let games: Vec<_> = model
                .profiles()
                .iter()
                .filter(|game| !game.presets.is_empty())
                .map(|game| TrayGame {
                    id: game.id,
                    name: game.game.name.clone(),
                    active: game.preset_name.clone(),
                    others: game
                        .presets
                        .iter()
                        .map(|preset| preset.name.clone())
                        .collect(),
                    locked: model.preset_locked(game.id),
                })
                .collect();
            if previous != games {
                icon.update_presets(&games);
                previous = games;
            }
            let line = status_line(status, model.profiles(), model.running());
            let text = line.map_or_else(|| NAME.to_owned(), |line| line.text);
            icon.update(
                &text,
                restore_action(status).is_some(),
                status.user_pause.is_some(),
            );
        };
        cx.update(|cx| {
            say(self.model.read(cx));
            self.tray = Some(cx.observe(&self.model, move |model, cx| say(model.read(cx))));
        });
        None
    }

    /// Returns whether the app has ended.
    async fn obey(&mut self, command: Command, cx: &mut AsyncApp) -> bool {
        match command {
            Command::Event(event) => {
                log(&event);
                cx.update(|cx| {
                    self.notify(&event, cx);
                    self.model.update(cx, |model, cx| model.handle(event, cx));
                });
                false
            }
            Command::LaunchPreset(request) => {
                self.leave_field(cx);
                cx.update(|cx| {
                    self.model
                        .update(cx, |model, cx| model.launch_preset(request, cx))
                });
                false
            }
            Command::Preset(id, name) => {
                cx.update(|cx| {
                    self.model
                        .update(cx, |model, cx| model.choose_from_tray(id, name, cx))
                });
                false
            }
            Command::Pause(choice) => {
                cx.update(|cx| {
                    self.model
                        .update(cx, |model, cx| model.set_pause(choice, cx))
                });
                false
            }
            Command::RestoreShortcut => {
                // A key press must never confirm discarding an unreadable recovery file.
                cx.update(|cx| {
                    self.model.update(cx, |model, cx| {
                        if model.status().and_then(restore_action)
                            == Some(crate::words::RestoreAction::Restore)
                        {
                            model.restore(cx);
                        }
                    })
                });
                false
            }
            Command::Restore => {
                cx.update(|cx| self.model.update(cx, Model::restore));
                false
            }
            Command::Show(token) => self.show_or_quit(token, cx).await,
            Command::CloseWindow if self.stays_when_closed(cx) => {
                if let Err(error) = self.hide(cx).await {
                    tracing::error!(%error, "could not give back what the window needed");
                }
                false
            }
            Command::CloseWindow | Command::Quit | Command::Restart => {
                // A restart that was refused must not come true with a later quit.
                let again = command == Command::Restart;
                self.start_again.store(again, Ordering::Relaxed);
                self.leave_field(cx);
                let ended = cx.update(|cx| self.model.update(cx, Model::quit)).await;
                ended.is_ok() || self.show_or_quit(None, cx).await
            }
        }
    }

    fn stays_when_closed(&self, cx: &mut AsyncApp) -> bool {
        if self.tray.is_some() {
            return self.service.close_to_tray();
        }
        cx.update(|cx| {
            let model = self.model.read(cx);
            model.can_run_unseen() && model.settings().run_unseen
        })
    }

    /// Without a window and without an icon next to the clock there is no way to use the app, so it
    /// ends.
    async fn show_or_quit(&mut self, token: Option<String>, cx: &mut AsyncApp) -> bool {
        let Err(error) = self.show(token, cx).await else {
            return false;
        };
        tracing::error!(%error, "could not open the window");
        if self.tray.is_some() {
            return false;
        }
        eprintln!("Stretched X could not open its window: {error}");
        cx.update(|cx| self.model.update(cx, Model::quit))
            .await
            .is_ok()
    }

    async fn show(&mut self, token: Option<String>, cx: &mut AsyncApp) -> gpui::Result<()> {
        if let Some(window) = self.window {
            let active = window.update(cx, |_, window, _| window.is_window_active())?;
            // Wayland lets only a new window come to the front.
            if active || cfg!(not(target_os = "linux")) {
                return window.update(cx, |_, window, cx| {
                    window.activate_window();
                    cx.activate(true);
                });
            }
            self.hide(cx).await?;
        }
        if self.frees_graphics && cx.update(|cx| cx.graphical_environment()).is_none() {
            let request = WindowingRequest::Windowed(environment(token));
            cx.update(|cx| cx.request_windowing(request)).await?;
        }
        let (bounds, page) = self.left.take().unwrap_or_else(|| {
            let bounds = cx.update(|cx| Bounds::centered(None, with_edges(SIZE), cx));
            (WindowBounds::Windowed(bounds), Page::default())
        });
        let wanted = match bounds {
            WindowBounds::Windowed(bounds) => Some(bounds.size),
            _ => None,
        };
        let options = WindowOptions {
            window_bounds: Some(bounds),
            window_min_size: Some(with_edges(SMALLEST)),
            titlebar: Some(TitlebarOptions {
                title: Some(NAME.into()),
                appears_transparent: true,
                ..TitlebarOptions::default()
            }),
            window_decorations: Some(WindowDecorations::Client),
            window_background: if cfg!(target_os = "linux") {
                WindowBackgroundAppearance::Transparent
            } else {
                WindowBackgroundAppearance::Opaque
            },
            app_id: Some(APP_ID.into()),
            ..WindowOptions::default()
        };
        let model = self.model.clone();
        let window = cx
            .open_window(options, move |window, cx| {
                // Reached by our own button on Windows, by Alt+F4 and by the taskbar.
                let asked = model.clone();
                window.on_window_should_close(cx, move |_, cx| {
                    asked.read(cx).send(Command::CloseWindow);
                    false
                });
                cx.new(|cx| Shell::new(model, page, window, cx))
            })
            .await?;
        self.window = Some(window);
        window.update(cx, |_, window, cx| {
            // GPUI creates the window on a monitor that Windows picks and then moves it. If the
            // two monitors have different scales, Windows changes the size on the way.
            if cfg!(windows)
                && let Some(wanted) = wanted
                && differs(window.viewport_size(), wanted)
            {
                window.resize(wanted);
            }
            cx.activate(true);
            window.activate_window();
        })
    }

    /// What is typed counts once its field is left.
    fn leave_field(&self, cx: &mut AsyncApp) {
        if let Some(window) = self.window {
            let _ = window.update(cx, |_, window, cx| {
                window.dispatch_action(Box::new(Leave), cx);
            });
        }
    }

    async fn hide(&mut self, cx: &mut AsyncApp) -> gpui::Result<()> {
        self.leave_field(cx);
        if let Some(window) = self.window.take() {
            self.left = Some(window.update(cx, |shell, window, _| {
                let left = (window.window_bounds(), shell.page());
                window.remove_window();
                left
            })?);
        }
        if self.frees_graphics && cx.update(|cx| cx.graphical_environment()).is_some() {
            cx.update(|cx| cx.request_windowing(WindowingRequest::Headless))
                .await?;
        }
        Ok(())
    }

    /// Tells what someone should know and cannot see in the window.
    fn notify(&self, event: &AppEvent, cx: &mut App) {
        // Elsewhere nothing happens while nobody is looking, except right after a crash.
        if !self.service.runs_in_background() && *event != AppEvent::DesktopRecovered {
            return;
        }
        let looking = self
            .window
            .is_some_and(|window| window.is_active(cx) == Some(true));
        if looking && *event != AppEvent::DesktopRecovered {
            return;
        }
        let profile_id = match event {
            AppEvent::Automation(event) => event.profile_id(),
            _ => None,
        };
        let profiles = self.model.read(cx).profiles();
        let game = profiles
            .iter()
            .find(|profile| Some(profile.id) == profile_id)
            .map(|profile| profile.game.name.as_str());
        if let Some(notice) = notice::for_event(event, game) {
            cx.show_system_notification(SystemNotification {
                // The same problem again replaces its earlier notification.
                tag: notice.title.clone().into(),
                title: notice.title.into(),
                body: notice.body.into(),
                actions: Vec::new(),
            });
        }
    }
}

/// Whether two sizes differ by more than rounding to whole pixels explains.
fn differs(one: Size<Pixels>, other: Size<Pixels>) -> bool {
    let apart = |one: Pixels, other: Pixels| (one - other).abs() > px(1.);
    apart(one.width, other.width) || apart(one.height, other.height)
}

/// On Linux the window's own shadow is a part of it.
fn with_edges((width, height): (f32, f32)) -> Size<Pixels> {
    let edges = if cfg!(target_os = "linux") {
        title_bar::SHADOW * 2.
    } else {
        px(0.)
    };
    size(px(width) + edges, px(height) + edges)
}

#[cfg(target_os = "linux")]
fn environment(token: Option<String>) -> GraphicalEnvironment {
    let mut environment = GraphicalEnvironment::detect();
    environment.activation_token = token;
    environment
}

#[cfg(not(target_os = "linux"))]
fn environment(_: Option<String>) -> GraphicalEnvironment {
    GraphicalEnvironment::detect()
}

fn log(event: &AppEvent) {
    match event {
        AppEvent::Automation(event) => tracing::info!(?event, "automation state changed"),
        AppEvent::DesktopRecovered => {
            tracing::info!("restored the desktop left by an unclean exit");
        }
        // The model writes down every error it hears of.
        AppEvent::Activity(_)
        | AppEvent::Critical(_)
        | AppEvent::DriverScaling(_)
        | AppEvent::DriverSize(_)
        | AppEvent::Vrr(_)
        | AppEvent::DriverVibrance(_)
        | AppEvent::Status(_)
        | AppEvent::TestCountdown { .. } => {}
    }
}

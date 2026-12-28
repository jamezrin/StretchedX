//! What the window shows and what can be done in it.
//!
//! This outlives the window, which is destroyed whenever it is closed. Edits show at once and are
//! saved in the background. The service has the last word: what it refuses is undone and explained.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    future::Future,
    path::Path,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use futures::{
    FutureExt as _,
    channel::mpsc,
    future::{BoxFuture, Shared, join_all},
};
use gpui::{Context, RenderImage, Task, Window};
use uuid::Uuid;

use crate::{
    app::{AppEvent, AppService, AppStatus, EventSink, FoundGames},
    automation::AutomationEvent,
    domain::{Display, ExecutableMatcher, Game, GameProfile},
    error::{AppError, ErrorCategory},
    integrations::{discord::ShowOnDiscord, steam::SteamGame},
    launch::{self, Request},
    programs::{Picture, Program},
    rules::{
        new_game::{NewGame, can_copy_settings, copy_settings, new_game_profile},
        presets::{self, PresetChange},
    },
    settings::{AppSettings, PauseChoice, RestoreShortcut},
    storage::PictureStore,
    switching::DESKTOP_NOT_BACK,
    system::{desktop::Shortcut, single_instance::LaunchPreset},
    update::{Release, Update},
    words::{Presence, RestoreAction, desktop_not_restored, explain, presence, restore_action},
};

use super::games::decode;

/// Enough for a report, without growing for as long as the computer runs.
const KEPT_PROBLEMS: usize = 20;
/// Windows waits five seconds for a program when someone signs out.
const END_WITHIN: Duration = Duration::from_secs(4);
const LOOK_FOR_UPDATES_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// What has to happen outside the window: in the tray, to the window itself, or on another thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Carries what lets the window come to the front on Wayland.
    Show(Option<String>),
    LaunchPreset(LaunchPreset),
    /// Someone closed the window, which hides it or quits.
    CloseWindow,
    Restore,
    RestoreShortcut,
    Pause(Option<PauseChoice>),
    Preset(Uuid, String),
    Quit,
    /// Quits and starts again, as the new version if there is one.
    Restart,
    Event(AppEvent),
}

pub struct CommandSink(pub mpsc::UnboundedSender<Command>);

impl EventSink for CommandSink {
    fn emit(&self, event: AppEvent) {
        // Nobody listens any more once the app is quitting.
        let _ = self.0.unbounded_send(Command::Event(event));
    }
}

/// Where a problem came from, which decides when it is over.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// Something someone just did. Over when the next thing works.
    Action,
    /// Watching for games. Over when a game is switched for again.
    Watching,
    /// Putting the desktop back. The status says so for as long as it is true.
    Restoring,
    /// Quitting, which needs the desktop back. Over once it is.
    Quitting,
    /// The graphics driver's scaling. It concerns a switch that worked, so it stays until someone
    /// closes it.
    Driver,
}

/// Dropping the returned guard releases the shortcut on the window thread.
pub type RegisterShortcut =
    Rc<dyn Fn(RestoreShortcut, Box<dyn Fn()>) -> Result<Box<dyn std::any::Any>, AppError>>;

pub type ChooseProgram =
    Rc<dyn Fn(&Window, Option<u32>) -> BoxFuture<'static, Result<Option<Program>, AppError>>>;

/// Finds the newest release, if it is newer than this one. Told whether pre-releases count.
pub type LookForRelease = Arc<dyn Fn(bool) -> Result<Option<Release>, AppError> + Send + Sync>;

/// Makes a release ready to take the place of this one when the app ends.
pub type DownloadRelease = Arc<dyn Fn(&Release) -> Result<(), AppError> + Send + Sync>;

/// How to get a new version. Both take a moment.
#[derive(Clone)]
pub struct Updates {
    pub look: LookForRelease,
    pub download: DownloadRelease,
}

pub type OpenLauncher = Arc<
    dyn Fn(&crate::integrations::launchers::Target, &launch::LaunchToken) -> Result<(), AppError>
        + Send
        + Sync,
>;
pub type CreateShortcut = Arc<dyn Fn(&Path, &Shortcut) -> std::io::Result<()> + Send + Sync>;

pub type FindProgram = Arc<dyn Fn(&SteamGame) -> Option<String> + Send + Sync>;

/// Looks for a picture of a game. The processes are its own, if it was just switched for.
pub type FindPicture = Arc<dyn Fn(&Game, &BTreeSet<u32>) -> Option<Picture> + Send + Sync>;

/// What only the system around the app can do. By default it can do nothing.
#[derive(Clone)]
pub struct System {
    pub open_launcher: OpenLauncher,
    /// Starts the app at sign-in, or no longer.
    pub set_autostart: fn(bool) -> Result<(), AppError>,
    /// Whether an icon next to the clock shows that the app is there without its window.
    pub has_tray: bool,
    pub create_shortcut: Option<CreateShortcut>,
    pub register_shortcut: Option<RegisterShortcut>,
    /// Whether every program is an `.exe` file, so that a typed name may leave that out.
    pub exe_only: bool,
    /// Lets someone pick a program's file, starting in the folder of this Steam game. `None` where
    /// the app cannot watch for programs.
    pub choose_program: Option<ChooseProgram>,
    /// Looks for games to add. This takes a moment.
    pub find_games: Arc<dyn Fn() -> FoundGames + Send + Sync>,
    /// Looks for the program an installed Steam game runs as. This takes a moment.
    pub find_program: FindProgram,
    /// Looks for a picture of a game. This takes a moment.
    pub find_picture: FindPicture,
    /// `None` where this program cannot replace itself.
    pub updates: Option<Updates>,
    /// `None` where Discord cannot be told about a game.
    pub show_on_discord: Option<ShowOnDiscord>,
}

impl Default for System {
    fn default() -> Self {
        Self {
            set_autostart: |_| {
                Err(AppError::unsupported(
                    "autostart_unsupported",
                    "Stretched X cannot start by itself here.",
                ))
            },
            has_tray: true,
            register_shortcut: None,
            create_shortcut: None,
            exe_only: true,
            choose_program: None,
            open_launcher: Arc::new(|_, _| Err(crate::integrations::launchers::unavailable())),
            find_games: Arc::new(FoundGames::default),
            find_program: Arc::new(|_| None),
            find_picture: Arc::new(|_, _| None),
            updates: None,
            show_on_discord: None,
        }
    }
}

struct Problem {
    text: String,
    origin: Origin,
}

/// What a game looks like in the list.
struct Look {
    /// What it was looked for with. Other programs can have another icon.
    programs: Vec<ExecutableMatcher>,
    image: Option<Arc<RenderImage>>,
    /// Looking once while the game runs is enough. A program without an icon will not get one.
    seen_running: bool,
}

enum Unsaved {
    Profile(GameProfile),
    Settings(AppSettings),
}

type Saving = Shared<Task<Result<(), AppError>>>;

pub struct HistoryEntry {
    pub time: String,
    pub text: String,
}

pub struct Model {
    history: VecDeque<HistoryEntry>,
    service: AppService,
    runtime: tokio::runtime::Handle,
    commands: mpsc::UnboundedSender<Command>,
    system: System,
    ready: bool,
    /// Whether the first look for monitors is over.
    looked: bool,
    status: Option<AppStatus>,
    profiles: Vec<GameProfile>,
    saved_profiles: Vec<GameProfile>,
    settings: AppSettings,
    saved_settings: AppSettings,
    shortcut: Option<Box<dyn std::any::Any>>,
    saving: Option<Saving>,
    displays: Vec<Display>,
    looking_for_displays: bool,
    look_again: bool,
    looks: BTreeMap<Uuid, Look>,
    /// The icons of programs that someone chose since the app started, by their names in lower case.
    icons: BTreeMap<String, Arc<Vec<u8>>>,
    running: BTreeSet<Uuid>,
    program_path: Option<std::path::PathBuf>,
    pending_launches: Vec<LaunchPreset>,
    received: BTreeMap<Uuid, i64>,
    launching: BTreeSet<Uuid>,
    preparing: BTreeMap<Uuid, crate::launch::LaunchToken>,
    children: BTreeSet<Uuid>,
    /// What Discord was told last.
    presence: Option<Presence>,
    removing: BTreeSet<Uuid>,
    selected: Option<Uuid>,
    problem: Option<Problem>,
    problems: Vec<AppError>,
    busy: bool,
    update: Update,
    /// When someone or the app itself last looked for an update.
    looked_for_update: Option<Instant>,
}

impl Model {
    pub fn new(
        service: AppService,
        runtime: tokio::runtime::Handle,
        commands: mpsc::UnboundedSender<Command>,
        system: System,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut model = Self {
            history: VecDeque::new(),
            service,
            runtime,
            commands,
            system,
            ready: false,
            looked: false,
            status: None,
            profiles: Vec::new(),
            saved_profiles: Vec::new(),
            settings: AppSettings::default(),
            saved_settings: AppSettings::default(),
            shortcut: None,
            saving: None,
            displays: Vec::new(),
            looking_for_displays: false,
            look_again: false,
            looks: BTreeMap::new(),
            icons: BTreeMap::new(),
            running: BTreeSet::new(),
            program_path: std::env::current_exe().ok(),
            pending_launches: Vec::new(),
            received: BTreeMap::new(),
            launching: BTreeSet::new(),
            preparing: BTreeMap::new(),
            children: BTreeSet::new(),
            presence: None,
            removing: BTreeSet::new(),
            selected: None,
            problem: None,
            problems: Vec::new(),
            busy: false,
            update: Update::default(),
            looked_for_update: None,
        };
        model.load(cx);
        model.refresh_displays(cx);
        model
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let service = self.service.clone();
        let work = ask(&self.runtime, async move {
            let status = service.get_status().await;
            let settings = service.get_settings().await;
            Ok((status, settings, service.list_profiles().await))
        });
        self.then(cx, work, |model, loaded, cx| match loaded {
            Ok((status, settings, profiles)) => {
                // An event may have brought a newer one already.
                model.status.get_or_insert(status);
                model.settings = settings.clone();
                model.saved_settings = settings;
                model.restore_registration(cx);
                match profiles {
                    Ok(profiles) => {
                        model.selected = profiles.first().map(|profile| profile.id);
                        model.profiles.clone_from(&profiles);
                        model.saved_profiles = profiles;
                    }
                    Err(error) => model.report(error, Origin::Action, cx),
                }
                model.ready = true;
                model.drain_launches(cx);
                model.tell_discord();
            }
            Err(error) => model.report(error, Origin::Action, cx),
        });
    }

    /// Whether there is something to show: what was saved, and which monitors there are.
    pub fn ready(&self) -> bool {
        self.ready && self.looked
    }

    pub fn status(&self) -> Option<&AppStatus> {
        self.status.as_ref()
    }

    pub fn profiles(&self) -> &[GameProfile] {
        &self.profiles
    }

    pub fn copy_sources(&self) -> impl Iterator<Item = &GameProfile> {
        self.profiles.iter().filter(|profile| {
            self.status
                .as_ref()
                .is_some_and(|status| can_copy_settings(profile, status, &self.displays))
        })
    }

    pub fn displays(&self) -> &[Display] {
        &self.displays
    }

    pub fn looking_for_displays(&self) -> bool {
        self.looking_for_displays
    }

    pub fn settings(&self) -> &AppSettings {
        &self.settings
    }

    /// The games that automation switched for. One that is being tested is not among them.
    pub fn running(&self) -> &BTreeSet<Uuid> {
        &self.running
    }

    pub fn dynamic_options(&self) -> Option<String> {
        crate::launch::steam_options(
            self.program_path.as_deref()?,
            self.selected()?.game.steam_app_id?,
        )
    }

    pub fn launching(&self, id: Uuid) -> bool {
        self.launching.contains(&id)
    }

    pub fn playing(&self, id: Uuid) -> bool {
        self.running.contains(&id)
            || (self.children.contains(&id) && !self.preparing.contains_key(&id))
    }

    pub fn cancelling_available(&self, id: Uuid) -> bool {
        self.preparing.contains_key(&id)
    }

    pub fn cancel_launch(&mut self, id: Uuid) {
        if let Some(token) = self.preparing.get(&id) {
            token.cancel();
        }
    }

    fn drain_launches(&mut self, cx: &mut Context<Self>) {
        if self.ready() {
            for request in std::mem::take(&mut self.pending_launches) {
                self.launch_preset(request, cx);
            }
        }
    }

    fn launch_problem(&mut self, error: AppError, cx: &mut Context<Self>) {
        self.complain(error, cx);
        self.send(Command::Show(None));
    }

    pub fn launch_preset(&mut self, request: LaunchPreset, cx: &mut Context<Self>) {
        if !self.ready() && self.pending_launches.len() < 64 {
            self.pending_launches.push(request);
            return;
        }
        let now = chrono::Utc::now().timestamp_millis();
        self.received.retain(|_, expires| *expires > now);
        if !request.fresh() || !self.ready() || self.received.len() >= 256 {
            self.launch_problem(expired(), cx);
            return;
        }
        if self.received.contains_key(&request.request) {
            return;
        }
        self.received.insert(request.request, request.expires);
        self.launch_game(request.profile, Some(request), cx);
    }

    pub fn launch(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selected {
            self.launch_game(id, None, cx);
        }
    }

    fn select_for_launch(
        &mut self,
        id: Uuid,
        request: LaunchPreset,
        current: &GameProfile,
        cx: &mut Context<Self>,
    ) -> Result<Saving, AppError> {
        if !request.fresh() {
            return Err(expired());
        }
        if self.busy
            || self
                .status()
                .is_some_and(|s| s.active_profile_ids.contains(&id))
            || self.playing(id)
            || self.removing.contains(&id)
            || request.profile != id
        {
            return Err(AppError::validation(
                "profile_in_use",
                "Settings are in use.",
            ));
        }
        if Request::for_game(current, self.status().ok_or_else(launch::unavailable)?).is_none() {
            return Err(AppError::validation("launch_program", "Choose a program."));
        }
        let game = self
            .profiles
            .iter_mut()
            .find(|p| p.id == id && *p == current)
            .ok_or_else(launch::changed)?;
        if game.preset_id != Some(request.preset) {
            let name = game
                .presets
                .iter()
                .find(|p| p.id == Some(request.preset))
                .ok_or_else(launch::unavailable)?
                .name
                .clone();
            presets::change(game, PresetChange::Select(name))?;
        }
        self.select(id, cx);
        Ok(self.save(cx))
    }

    /// The button and shortcuts reserve the game before their first await. Both dispatch
    /// only the exact saved profile checked after the last edit.
    pub fn launch_game(
        &mut self,
        id: Uuid,
        shortcut: Option<LaunchPreset>,
        cx: &mut Context<Self>,
    ) {
        if self.playing(id) || self.launching(id) {
            if shortcut.is_some() {
                self.launch_problem(
                    AppError::validation("launch_running", "Game already starting."),
                    cx,
                );
            }
            return;
        }
        let open = self.system.open_launcher.clone();
        if self.busy || self.removing.contains(&id) || (shortcut.is_some() && self.locked(id)) {
            self.launch_problem(
                AppError::validation("profile_in_use", "Settings are in use."),
                cx,
            );
            return;
        }
        let Some(game) = find(&self.profiles, id) else {
            self.launch_problem(launch::unavailable(), cx);
            return;
        };
        let expected = shortcut.map(|r| r.preset).or(game.preset_id);
        self.launching.insert(id);

        let token = launch::LaunchToken::default();
        if self
            .status()
            .zip(find(&self.profiles, id))
            .is_some_and(|(s, g)| s.switch_before_launching(g))
        {
            self.preparing.insert(id, token.clone());
        }
        let saved = self.save(cx);
        let runtime = self.runtime.clone();
        let service = self.service.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let prepare = async {
                saved.await?;
                let verify = |profile| {
                    let service = service.clone();
                    ask(
                        &runtime,
                        async move { launch::verify(&service, profile).await },
                    )
                };
                if let Some(request) = shortcut {
                    let current = this
                        .read_with(cx, |model, _| {
                            launch::unique(&model.saved_profiles, id).cloned()
                        })
                        .map_err(|_| launch::unavailable())??;
                    verify(current.clone()).await?;
                    let saved = this
                        .update(cx, |model, cx| {
                            model.select_for_launch(id, request, &current, cx)
                        })
                        .map_err(|_| launch::unavailable())??;
                    saved.await?;
                }
                let profile = this
                    .read_with(cx, |model, _| {
                        launch::unique(&model.saved_profiles, id).cloned()
                    })
                    .map_err(|_| launch::unavailable())??;
                if profile.preset_id != expected {
                    return Err(launch::changed());
                }
                verify(profile.clone()).await?;
                this.read_with(cx, |model, _| {
                    if shortcut.is_some_and(|r| !r.fresh()) {
                        return Err(expired());
                    }
                    if model.playing(id)
                        || (shortcut.is_some()
                            && model
                                .status()
                                .is_some_and(|s| s.active_profile_ids.contains(&id)))
                        || model.removing.contains(&id)
                        || model.busy
                        || find(&model.profiles, id) != Some(&profile)
                        || find(&model.saved_profiles, id) != Some(&profile)
                    {
                        return Err(launch::changed());
                    }
                    Ok(())
                })
                .map_err(|_| launch::unavailable())??;
                let attempt = token.clone();
                ask(&runtime, async move {
                    service
                        .prepare_saved_launch(profile, attempt, shortcut)
                        .await
                })
                .await
            };
            match prepare.await {
                Err(error) => {
                    let _ = this.update(cx, |model, cx| model.launch_problem(error, cx));
                }
                Ok(prepared) => {
                    let switched = prepared.switched;
                    if switched {
                        let _ = this.update(cx, |model, cx| {
                            model.preparing.insert(id, token.clone());
                            cx.notify();
                        });
                    }
                    if matches!(prepared.request, Request::Launcher(_)) {
                        let attempt = token.clone();
                        let result = cx
                            .background_executor()
                            .spawn(async move {
                                prepared.dispatch(|request| {
                                    let Request::Launcher(target) = request else {
                                        unreachable!()
                                    };
                                    open(&target, &attempt)
                                })
                            })
                            .await;
                        match result {
                            Err(error) => {
                                let _ =
                                    this.update(cx, |model, cx| model.launch_problem(error, cx));
                            }
                            Ok(Some(())) if !switched => {
                                cx.background_executor().timer(Duration::from_secs(4)).await;
                            }
                            _ => {}
                        }
                    } else if matches!(prepared.request, Request::Steam(_)) {
                        let _ = this.update(cx, |_, cx| {
                            prepared.dispatch(|request| {
                                if let Request::Steam(url) = request {
                                    cx.open_url(&url);
                                }
                                Ok(())
                            })
                        });
                        if !switched {
                            cx.background_executor()
                                .timer(Duration::from_secs(30))
                                .await;
                        }
                    } else {
                        let result = cx
                            .background_executor()
                            .spawn(async move {
                                prepared.dispatch(|request| {
                                    let Request::Standalone { profile, wrapped } = request else {
                                        unreachable!()
                                    };
                                    crate::launch::start(&profile, wrapped)
                                })
                            })
                            .await;
                        match result {
                            Ok(Some(mut child)) => {
                                let (tx, rx) = futures::channel::oneshot::channel();
                                std::thread::spawn(move || {
                                    let _ = child.wait();
                                    let _ = tx.send(());
                                });
                                // The child and the display switch have independent lifetimes.
                                let _ = this.update(cx, |model, cx| {
                                    model.children.insert(id);
                                    cx.notify();
                                    cx.spawn(async move |this, cx| {
                                        let _ = rx.await;
                                        let _ = this.update(cx, |model, cx| {
                                            model.children.remove(&id);
                                            cx.notify();
                                        });
                                    })
                                    .detach();
                                });
                            }
                            Ok(None) => {}
                            Err(error) => {
                                let _ =
                                    this.update(cx, |model, cx| model.launch_problem(error, cx));
                            }
                        }
                    }
                    if switched {
                        token.wait().await;
                    }
                }
            }
            let _ = this.update(cx, |model, cx| {
                model.preparing.remove(&id);
                model.launching.remove(&id);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn selected(&self) -> Option<&GameProfile> {
        self.selected.and_then(|id| find(&self.profiles, id))
    }

    /// Whether a game's settings are in use, so that they cannot change now.
    pub fn locked(&self, id: Uuid) -> bool {
        self.preparing.contains_key(&id)
            || self
                .status
                .as_ref()
                .is_some_and(|status| status.active_profile_ids.contains(&id))
    }

    /// The seconds until a test ends by itself.
    pub fn countdown(&self) -> Option<u8> {
        self.status.as_ref()?.test_seconds_remaining
    }

    /// What went wrong last, in words. A desktop that was not restored is told by the status.
    pub fn problem(&self) -> Option<&str> {
        self.problem
            .as_ref()
            .filter(|problem| {
                problem.origin != Origin::Restoring
                    || !self.status.as_ref().is_some_and(desktop_not_restored)
            })
            .map(|problem| problem.text.as_str())
    }

    /// The last problems as they happened, for a report.
    pub fn problems(&self) -> &[AppError] {
        &self.problems
    }

    pub fn saving(&self) -> bool {
        self.saving.is_some()
    }

    /// Whether the screen is being changed right now.
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Whether the app can go on without its window, with an icon that shows it.
    pub fn can_hide(&self) -> bool {
        self.system.has_tray && self.service.runs_in_background()
    }

    /// Whether the app can go on without its window, but with nothing to show for it.
    pub fn can_run_unseen(&self) -> bool {
        !self.system.has_tray && self.service.runs_in_background()
    }

    pub(super) fn program_case(&self) -> crate::process::ExecutableCaseSensitivity {
        use crate::process::ExecutableCaseSensitivity;
        if self.exe_only() {
            ExecutableCaseSensitivity::Insensitive
        } else {
            ExecutableCaseSensitivity::Sensitive
        }
    }

    pub(super) fn conflict(&self, except: Option<Uuid>, program: &str) -> Option<String> {
        if !self.watches() {
            return None;
        }
        let other = crate::rules::new_game::program_conflict(
            self.profiles(),
            except,
            program,
            self.program_case(),
        )?;
        Some(crate::words::program_conflict(program, &other.game.name))
    }

    pub(super) fn set_launch_program(
        &mut self,
        id: Uuid,
        program: Program,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = program.picked_path else {
            return;
        };
        let Some(profile) = self
            .selected()
            .filter(|p| p.id == id && p.game.steam_app_id.is_none())
        else {
            return;
        };
        let seed = profile.game.executable_matchers.is_empty();
        if seed && let Some(message) = self.conflict(Some(id), &program.executable_name) {
            self.complain(AppError::validation("program_conflict", message), cx);
            return;
        }
        self.edit(
            |profile| {
                let game = &mut profile.game;
                if seed {
                    game.executable_matchers.push(ExecutableMatcher {
                        executable_name: program.executable_name,
                    });
                }
                let arguments = game
                    .launch
                    .take()
                    .map(|target| target.arguments)
                    .unwrap_or_default();
                game.launch = Some(Box::new(crate::domain::profile::LaunchProgram {
                    path,
                    arguments,
                }));
            },
            cx,
        );
    }

    pub(super) fn set_programs(&mut self, id: Uuid, programs: Vec<String>, cx: &mut Context<Self>) {
        // A file picker can answer after someone chose another game.
        let Some(game) = self.selected().filter(|game| game.id == id) else {
            return;
        };
        // Keep old conflicts editable, especially when removing one of several shared names.
        for program in &programs {
            if !game
                .game
                .executable_matchers
                .iter()
                .any(|known| known.executable_name == *program)
                && let Some(message) = self.conflict(Some(id), program)
            {
                self.complain(AppError::validation("program_conflict", message), cx);
                return;
            }
        }
        self.edit(
            |game| {
                game.game.executable_matchers = programs
                    .into_iter()
                    .map(|executable_name| ExecutableMatcher { executable_name })
                    .collect()
            },
            cx,
        );
    }

    pub fn exe_only(&self) -> bool {
        self.system.exe_only
    }

    /// What to paste into Steam for the chosen game, or why there is nothing to paste. `None` where
    /// the app switches the screen itself.
    pub fn launch_options(&self) -> Option<Result<String, AppError>> {
        self.status.as_ref().filter(|status| status.launch_only())?;
        let settings = &self.selected()?.display_settings;
        Some(self.service.launch_options(settings))
    }

    pub fn logs_path(&self) -> &Path {
        self.service.logs_path()
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.unbounded_send(command);
    }

    pub fn history(&self) -> &VecDeque<HistoryEntry> {
        &self.history
    }

    pub fn clear_history(&mut self, cx: &mut Context<Self>) {
        self.history.clear();
        cx.notify();
    }

    pub fn handle(&mut self, event: AppEvent, cx: &mut Context<Self>) {
        // A pending edit can still lose to a switch that has already started.
        if let Some(text) =
            crate::words::activity(&event, &self.saved_profiles, self.status.as_ref())
        {
            self.history.truncate(49);
            self.history.push_front(HistoryEntry {
                time: chrono::Local::now().format("%H:%M:%S").to_string(),
                text,
            });
        }
        match event {
            AppEvent::Activity(_) => {}
            AppEvent::Status(status) => {
                self.running.clone_from(&status.running_profile_ids);
                let screen_changed = self
                    .status
                    .replace(status)
                    .zip(self.status.as_ref())
                    .is_some_and(|(old, new)| {
                        old.active_profile_ids != new.active_profile_ids
                            // Every way to show games has its own names for the monitors.
                            || old.backend != new.backend
                    });
                if screen_changed {
                    self.refresh_displays(cx);
                }
            }
            AppEvent::Automation(AutomationEvent::Applied {
                profile_id,
                process_ids,
            }) => {
                self.running.insert(profile_id);
                self.over(Origin::Watching);
                self.find_running_picture(profile_id, process_ids, cx);
            }
            AppEvent::Automation(AutomationEvent::Restored { profile_id }) => {
                self.running.remove(&profile_id);
            }
            AppEvent::Automation(AutomationEvent::ApplyFailed { profile_id, error }) => {
                let name = find(&self.profiles, profile_id)
                    .map_or("your game", |profile| &profile.game.name);
                let text = format!(
                    "Stretched X couldn’t switch for {name}. {}",
                    explain(&error)
                );
                self.remember(error);
                self.problem = Some(Problem {
                    text,
                    origin: Origin::Watching,
                });
            }
            // The same failure also arrives as a critical event.
            AppEvent::Automation(AutomationEvent::Critical { .. }) => {}
            AppEvent::TestCountdown {
                seconds_remaining, ..
            } => {
                if let Some(status) = &mut self.status
                    && status.test_seconds_remaining.is_some()
                {
                    status.test_seconds_remaining = Some(seconds_remaining);
                }
            }
            AppEvent::Critical(error) => {
                let about_the_screen = !(error.category == ErrorCategory::Storage
                    || error.code().starts_with("process_"));
                let origin = if about_the_screen {
                    Origin::Restoring
                } else {
                    Origin::Watching
                };
                self.report(error, origin, cx);
            }
            AppEvent::DriverScaling(error)
            | AppEvent::DriverSize(error)
            | AppEvent::Vrr(error)
            | AppEvent::DriverVibrance(error) => {
                self.report(error, Origin::Driver, cx);
            }
            AppEvent::DesktopRecovered => self.refresh_displays(cx),
        }
        self.tell_discord();
        cx.notify();
    }

    pub fn select(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.selected = Some(id);
        cx.notify();
    }

    /// Changes the selected game. This shows at once and is saved in the background.
    pub fn edit(&mut self, change: impl FnOnce(&mut GameProfile), cx: &mut Context<Self>) {
        if let Some(id) = self.selected {
            self.edit_game(id, change, cx);
        }
    }

    pub(super) fn can_create_shortcut(&self) -> bool {
        self.system.create_shortcut.is_some()
    }

    pub(super) fn create_shortcut(&mut self, cx: &mut Context<Self>) -> Task<Result<(), AppError>> {
        let (Some(create), Some(id)) = (self.system.create_shortcut.clone(), self.selected) else {
            return Task::ready(Err(launch::unavailable()));
        };
        if self.preset_locked(id) {
            return Task::ready(Err(AppError::validation(
                "profile_in_use",
                "Settings are in use.",
            )));
        }
        let game = match launch::unique(&self.profiles, id) {
            Ok(game) => game,
            Err(error) => return Task::ready(Err(error)),
        };
        if self
            .status()
            .and_then(|status| Request::for_game(game, status))
            .is_none()
        {
            return Task::ready(Err(AppError::validation(
                "launch_program",
                "Choose a program.",
            )));
        }
        let Some(program) = self.program_path.clone() else {
            return Task::ready(Err(AppError::storage(
                "desktop_shortcut_failed",
                crate::words::DESKTOP_FAILED,
            )));
        };
        let game = self.profiles.iter_mut().find(|p| p.id == id).unwrap();
        game.ensure_preset_ids();
        let shortcut = Shortcut {
            profile: id,
            preset: game.preset_id.unwrap(),
            name: format!("{} – {}", game.game.name, game.preset_name),
        };
        let saved = self.save(cx);
        let service = self.service.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |_, _| {
            saved.await?;
            let profiles = ask(&runtime, async move { service.list_profiles().await }).await?;
            if launch::unique(&profiles, id)?.preset_id != Some(shortcut.preset) {
                return Err(launch::unavailable());
            }
            runtime
                .spawn_blocking(move || create(&program, &shortcut))
                .await
                .map_err(|e| stopped(&e))?
                .map_err(|_| {
                    AppError::storage("desktop_shortcut_failed", crate::words::DESKTOP_FAILED)
                })
        })
    }

    pub fn change_preset(
        &mut self,
        change: PresetChange,
        cx: &mut Context<Self>,
    ) -> Result<(), AppError> {
        let id = self.selected.ok_or_else(|| {
            AppError::validation("preset_not_found", "That preset is no longer available.")
        })?;
        self.change_game_preset(id, change, cx)
    }

    pub(super) fn preset_locked(&self, id: Uuid) -> bool {
        self.busy || self.locked(id) || self.launching(id) || self.removing.contains(&id)
    }

    pub(super) fn choose_from_tray(&mut self, id: Uuid, name: String, cx: &mut Context<Self>) {
        // A click can arrive after the game started or the menu was replaced.
        if self.preset_locked(id)
            || !find(&self.profiles, id)
                .is_some_and(|game| game.presets.iter().any(|preset| preset.name == name))
        {
            return;
        }
        if let Err(error) = self.change_game_preset(id, PresetChange::Select(name), cx) {
            self.complain(error, cx);
        }
    }

    fn change_game_preset(
        &mut self,
        id: Uuid,
        change: PresetChange,
        cx: &mut Context<Self>,
    ) -> Result<(), AppError> {
        if self.preset_locked(id) {
            return Err(AppError::validation(
                "profile_in_use",
                "The game’s settings are in use.",
            ));
        }
        let game = self
            .profiles
            .iter_mut()
            .find(|game| game.id == id)
            .ok_or_else(|| {
                AppError::validation("preset_not_found", "That preset is no longer available.")
            })?;
        presets::change(game, change)?;
        self.over(Origin::Action);
        drop(self.save(cx));
        cx.notify();
        Ok(())
    }

    /// Whether games are watched here, so that one can be paused.
    pub fn watches(&self) -> bool {
        self.status
            .as_ref()
            .is_some_and(|status| status.capabilities.physical_switching)
    }

    /// Leaves a game alone when it starts, or stops doing so.
    pub fn set_paused(&mut self, id: Uuid, paused: bool, cx: &mut Context<Self>) {
        let change = |game: &mut GameProfile| {
            game.automation_rules.apply_on_process_start = !paused;
        };
        self.edit_game(id, change, cx);
    }

    pub(super) fn edit_game(
        &mut self,
        id: Uuid,
        change: impl FnOnce(&mut GameProfile),
        cx: &mut Context<Self>,
    ) {
        if self.locked(id) {
            return;
        }
        if let Some(profile) = self.profiles.iter_mut().find(|profile| profile.id == id) {
            change(profile);
            // Without a program there is nothing to watch for.
            profile.enabled = !profile.game.executable_matchers.is_empty();
        }
        drop(self.save(cx));
        cx.notify();
    }

    /// Whether Discord can show which game is played. Without watching for games nobody knows that.
    pub fn can_show_on_discord(&self) -> bool {
        self.system.show_on_discord.is_some() && self.watches()
    }

    /// Tells Discord which game's settings are on, if that changed. A test is not a game.
    fn tell_discord(&mut self) {
        let Some(show) = &self.system.show_on_discord else {
            return;
        };
        let wanted = self.settings.show_on_discord;
        let mut playing = self.running.iter().filter(|_| wanted);
        let playing = playing.find_map(|id| find(&self.saved_profiles, *id).map(presence));
        if playing != self.presence {
            self.presence.clone_from(&playing);
            show(playing);
        }
    }

    pub fn supports_restore_shortcut(&self) -> bool {
        self.system.register_shortcut.is_some()
    }

    pub fn shortcut_unavailable(&self) -> bool {
        self.settings.restore_shortcut.is_some()
            && self.shortcut.is_none()
            && self.supports_restore_shortcut()
    }

    fn register(
        &self,
        choice: Option<RestoreShortcut>,
    ) -> Result<Option<Box<dyn std::any::Any>>, AppError> {
        let (Some(key), Some(register)) = (choice, &self.system.register_shortcut) else {
            return Ok(None);
        };
        let commands = self.commands.clone();
        register(
            key,
            Box::new(move || {
                let _ = commands.unbounded_send(Command::RestoreShortcut);
            }),
        )
        .map(Some)
    }

    fn restore_registration(&mut self, cx: &mut Context<Self>) {
        self.shortcut = None;
        match self.register(self.settings.restore_shortcut) {
            Ok(guard) => self.shortcut = guard,
            Err(error) => self.report(error, Origin::Action, cx),
        }
    }

    pub fn set_restore_shortcut(
        &mut self,
        choice: Option<RestoreShortcut>,
        cx: &mut Context<Self>,
    ) {
        if !self.supports_restore_shortcut()
            || (choice == self.settings.restore_shortcut && !self.shortcut_unavailable())
        {
            return;
        }
        // Keep the working shortcut until the system accepts its replacement.
        match self.register(choice) {
            Ok(guard) => {
                self.shortcut = guard;
                self.over(Origin::Action);
                self.change_settings(|settings| settings.restore_shortcut = choice, cx);
            }
            Err(error) => self.report(error, Origin::Action, cx),
        }
    }

    pub fn change_settings(
        &mut self,
        change: impl FnOnce(&mut AppSettings),
        cx: &mut Context<Self>,
    ) {
        change(&mut self.settings);
        self.tell_discord();
        drop(self.save(cx));
        cx.notify();
    }

    /// Whether pre-releases are offered too. What was found before is no answer to that any more.
    pub fn set_prereleases(&mut self, wanted: bool, cx: &mut Context<Self>) {
        if matches!(self.update, Update::None | Update::Available(_)) {
            self.update = Update::Unknown;
        }
        self.looked_for_update = None;
        self.change_settings(|settings| settings.prereleases = wanted, cx);
    }

    /// The changes that are not on disk yet.
    fn unsaved(&self) -> impl Iterator<Item = Unsaved> {
        let profiles = self.profiles.iter();
        let profiles = profiles
            .filter(|profile| find(&self.saved_profiles, profile.id) != Some(*profile))
            .cloned()
            .map(Unsaved::Profile);
        let settings = (self.settings != self.saved_settings).then(|| self.settings.clone());
        profiles.chain(settings.map(Unsaved::Settings))
    }

    /// Saves until nothing is left. Changes made meanwhile are included, and only the newest version
    /// of each game is written. Ends with the first problem.
    fn save(&mut self, cx: &mut Context<Self>) -> Saving {
        if let Some(saving) = &self.saving {
            return saving.clone();
        }
        if self.unsaved().next().is_none() {
            return Task::ready(Ok(())).shared();
        }
        let saving = cx
            .spawn(async move |this, cx| {
                let mut outcome = Ok(());
                loop {
                    let next = this.update(cx, |model, cx| {
                        let next = model.unsaved().next();
                        let next = next.map(|next| (model.write(&next), next));
                        if next.is_none() {
                            model.saving = None;
                            cx.notify();
                        }
                        next
                    });
                    let Ok(Some((written, next))) = next else {
                        return outcome;
                    };
                    let written = written.await;
                    outcome = outcome.and(written.clone());
                    let _ = this.update(cx, |model, cx| model.settle(next, written, cx));
                }
            })
            .shared();
        self.saving = Some(saving.clone());
        saving
    }

    fn write(&self, change: &Unsaved) -> impl Future<Output = Result<(), AppError>> + use<> {
        let service = self.service.clone();
        match change {
            Unsaved::Profile(profile) => {
                let profile = profile.clone();
                ask(
                    &self.runtime,
                    async move { service.save_profile(profile).await },
                )
                .left_future()
            }
            Unsaved::Settings(settings) => {
                let settings = settings.clone();
                let set_autostart = self.system.set_autostart;
                let before = self.saved_settings.start_with_os;
                ask(&self.runtime, async move {
                    let wanted = settings.start_with_os;
                    if wanted != before {
                        set_autostart(wanted)?;
                    }
                    let saved = service.save_settings(settings).await;
                    if saved.is_err() && wanted != before {
                        set_autostart(before)?;
                    }
                    saved
                })
                .right_future()
            }
        }
    }

    /// Notes what is on disk now. A refused change is undone, unless it was changed again since.
    fn settle(&mut self, change: Unsaved, written: Result<(), AppError>, cx: &mut Context<Self>) {
        match (&written, change) {
            (Ok(()), Unsaved::Profile(profile)) => {
                match self.saved_profiles.iter_mut().find(|p| p.id == profile.id) {
                    Some(saved) => *saved = profile,
                    None => self.saved_profiles.push(profile),
                }
            }
            (Ok(()), Unsaved::Settings(settings)) => self.saved_settings = settings,
            (Err(_), Unsaved::Profile(refused)) => {
                let saved = find(&self.saved_profiles, refused.id).cloned();
                if let Some(shown) = self.profiles.iter_mut().find(|p| **p == refused)
                    && let Some(saved) = saved
                {
                    *shown = saved;
                }
            }
            (Err(_), Unsaved::Settings(refused)) => {
                if self.settings == refused {
                    let changed =
                        self.settings.restore_shortcut != self.saved_settings.restore_shortcut;
                    self.settings = self.saved_settings.clone();
                    if changed {
                        self.restore_registration(cx);
                    }
                    self.tell_discord();
                }
            }
        }
        self.settled(written, Origin::Action, cx);
    }

    pub fn add(&mut self, game: NewGame, cx: &mut Context<Self>) -> Task<Result<(), AppError>> {
        self.add_with_settings(game, None, cx)
    }

    pub fn add_with_settings(
        &mut self,
        game: NewGame,
        copy_from: Option<Uuid>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), AppError>> {
        self.add_program(game, copy_from, None, None, cx)
    }
    pub(super) fn add_program(
        &mut self,
        game: NewGame,
        copy_from: Option<Uuid>,
        path: Option<std::path::PathBuf>,
        launcher: Option<crate::integrations::launchers::Target>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), AppError>> {
        let Some(status) = &self.status else {
            return Task::ready(Ok(()));
        };
        if let Some(message) = game
            .programs
            .iter()
            .find_map(|name| self.conflict(None, name))
        {
            return Task::ready(Err(AppError::validation("program_conflict", message)));
        }
        let mut profile = match new_game_profile(&game, status, &self.displays) {
            Ok(profile) => profile,
            Err(error) => return Task::ready(Err(error)),
        };
        if profile.game.steam_app_id.is_none() {
            profile.game.launcher = launcher.map(Box::new);
            profile.game.launch = path.map(|path| {
                Box::new(crate::domain::profile::LaunchProgram {
                    path,
                    arguments: Vec::new(),
                })
            });
        }
        if let Some(id) = copy_from {
            // The monitor may have changed since the dialog offered this game.
            let Some(source) = self.copy_sources().find(|source| source.id == id) else {
                return Task::ready(Err(AppError::validation(
                    "copy_source_unavailable",
                    "These settings are no longer available. Choose another game or a shape.",
                )));
            };
            copy_settings(&mut profile, source);
        }
        let service = self.service.clone();
        let added = profile.clone();
        let work = ask(
            &self.runtime,
            async move { service.save_profile(added).await },
        );
        cx.spawn(async move |this, cx| {
            work.await?;
            this.update(cx, |model, cx| {
                model.selected = Some(profile.id);
                model.saved_profiles.push(profile.clone());
                model.profiles.push(profile);
                model.settled(Ok(()), Origin::Action, cx);
            })
            .ok();
            Ok(())
        })
    }

    pub fn remove(&mut self, id: Uuid, cx: &mut Context<Self>) -> Task<Result<(), AppError>> {
        self.removing.insert(id);
        cx.notify();
        let saves = self.save(cx);
        let service = self.service.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            // An edit that was refused does not matter for a game that goes.
            let _ = saves.await;
            let removed = ask(&runtime, async move { service.delete_profile(id).await }).await;
            this.update(cx, |model, cx| {
                model.removing.remove(&id);
                if removed.is_ok() {
                    model.forget(id, cx);
                }
                model.settled(removed.clone(), Origin::Action, cx);
            })
            .ok();
            removed
        })
    }

    fn forget(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if let Some(image) = self.looks.remove(&id).and_then(|look| look.image) {
            cx.drop_image(image, None);
        }
        let position = self.profiles.iter().position(|profile| profile.id == id);
        self.profiles.retain(|profile| profile.id != id);
        self.saved_profiles.retain(|profile| profile.id != id);
        if self.selected == Some(id) {
            self.selected = position
                .and_then(|position| self.profiles.get(position))
                .or(self.profiles.first())
                .map(|profile| profile.id);
        }
    }

    pub fn set_pause(&mut self, choice: Option<PauseChoice>, cx: &mut Context<Self>) {
        self.change_screen(cx, move |service| async move {
            service
                .set_pause(choice.map(PauseChoice::starting_now))
                .await
        });
    }

    pub fn can_test(&self) -> bool {
        let (Some(game), Some(status)) = (self.selected(), self.status()) else {
            return false;
        };
        !self.busy()
            && status.capabilities.physical_switching
            && restore_action(status).is_none()
            && crate::rules::choices::target_display(game, self.displays(), false).is_some()
    }

    pub fn test(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selected {
            self.change_screen(
                cx,
                move |service| async move { service.test_profile(id).await },
            );
        }
    }

    /// Leaves the screen of a test that could not be undone for later.
    pub fn keep_test(&mut self, cx: &mut Context<Self>) {
        self.change_screen(cx, |service| async move { service.keep_test().await });
    }

    pub fn end_test(&mut self, cx: &mut Context<Self>) {
        self.change_screen(cx, |service| async move { service.revert_test().await });
    }

    /// Runs one change of the screen at a time, after the edits made before it were saved. A second
    /// click while one runs does nothing.
    fn change_screen<Work>(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce(AppService) -> Work + 'static,
    ) where
        Work: Future<Output = Result<(), AppError>> + Send + 'static,
    {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let saves = self.save(cx);
        let service = self.service.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let changed = if saves.await.is_ok() {
                Some(ask(&runtime, work(service)).await)
            } else {
                None
            };
            this.update(cx, |model, cx| {
                model.busy = false;
                match changed {
                    Some(Err(error)) if error.code() == DESKTOP_NOT_BACK => {
                        model.report(error, Origin::Restoring, cx);
                    }
                    Some(changed) => model.settled(changed, Origin::Action, cx),
                    None => cx.notify(),
                }
            })
        })
        .detach();
    }

    /// Puts the desktop back, or gives up on a saved one that cannot be read.
    pub fn restore(&mut self, cx: &mut Context<Self>) {
        let action = self.status.as_ref().and_then(restore_action);
        let service = self.service.clone();
        let work = ask(&self.runtime, async move {
            if action == Some(RestoreAction::StartWatchingAgain) {
                service.forget_saved_desktop().await
            } else {
                service.restore_desktop().await
            }
        });
        self.then(cx, work, Self::restored);
    }

    pub fn replace_repaired_desktop(&mut self, cx: &mut Context<Self>) {
        let service = self.service.clone();
        let work = ask(&self.runtime, async move {
            service.replace_repaired_desktop().await
        });
        self.then(cx, work, Self::restored);
    }

    /// Leaves the screen as it is, because the saved desktop does not fit it any more.
    pub fn keep_desktop(&mut self, cx: &mut Context<Self>) {
        let service = self.service.clone();
        let work = ask(&self.runtime, async move {
            service.forget_saved_desktop().await
        });
        self.then(cx, work, Self::restored);
    }

    fn restored(&mut self, restored: Result<(), AppError>, cx: &mut Context<Self>) {
        self.settled(restored, Origin::Restoring, cx);
    }

    /// Saves what is left, puts the desktop back, and ends the service. When that fails the app
    /// stays open, because closing it would leave a changed screen behind.
    pub fn quit(&mut self, cx: &mut Context<Self>) -> Task<Result<(), AppError>> {
        let saves = self.save(cx);
        let service = self.service.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            saves.await?;
            let ended = ask(&runtime, async move { service.shutdown().await }).await;
            if let Err(error) = &ended {
                this.update(cx, |model, cx| {
                    model.remember(error.clone());
                    model.problem = Some(Problem {
                        text: "Stretched X couldn’t put your desktop back, so it’s still open. Restore your desktop, then quit again.".into(),
                        origin: Origin::Quitting,
                    });
                    cx.notify();
                })
                .ok();
            }
            ended
        })
    }

    /// Does what [`quit`](Self::quit) does while the system ends the app, which leaves no time for
    /// anything else. What does not succeed is up to the next start.
    pub fn end(&self) {
        if self.service.shutdown_complete() {
            return;
        }
        let saves: Vec<_> = self.unsaved().map(|change| self.write(&change)).collect();
        let service = self.service.clone();
        let (done, ended) = std::sync::mpsc::channel();
        self.runtime.spawn(async move {
            for error in join_all(saves).await.into_iter().filter_map(Result::err) {
                tracing::error!(code = error.code(), message = %error.message, "could not save");
            }
            let _ = done.send(service.shutdown().await);
        });
        match ended.recv_timeout(END_WITHIN) {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::error!(code = error.code(), message = %error.message, "could not end well");
            }
            Err(_) => tracing::error!("there was no time to end well"),
        }
    }

    pub fn find_games(&self) -> impl Future<Output = FoundGames> + use<> {
        let find = self.system.find_games.clone();
        let looking = self.runtime.spawn_blocking(move || find());
        looking.map(|found| {
            found.unwrap_or_else(|error| FoundGames {
                errors: vec![stopped(&error)],
                ..FoundGames::default()
            })
        })
    }

    pub fn find_program(&self, game: SteamGame) -> impl Future<Output = Option<String>> + use<> {
        let find = self.system.find_program.clone();
        let looking = self.runtime.spawn_blocking(move || find(&game));
        looking.map(|found| {
            found.unwrap_or_else(|error| {
                tracing::error!(%error, "could not look for a game's program");
                None
            })
        })
    }

    /// What the game looks like, if there is a picture of it.
    pub fn picture(&self, id: Uuid) -> Option<&Arc<RenderImage>> {
        self.looks.get(&id)?.image.as_ref()
    }

    /// Remembers the icon of a program that someone chose, for the game that it becomes a part of.
    /// Later nobody knows any more where the program is.
    pub fn remember_icon(&mut self, program: &Program) {
        if let Some(icon) = &program.icon {
            let name = program.executable_name.to_lowercase();
            self.icons.insert(name, icon.clone());
        }
    }

    /// Looks for pictures of the games that are new or have other programs now. The window asks for
    /// this, so nothing is looked for while nobody can see it.
    pub fn find_pictures(&mut self, cx: &mut Context<Self>) {
        let new = self.profiles.iter().filter(|profile| {
            let look = self.looks.get(&profile.id);
            look.is_none_or(|look| look.programs != profile.game.executable_matchers)
        });
        let new: Vec<_> = new.cloned().collect();
        for game in &new {
            self.begin_look(game, false);
        }
        if new.is_empty() {
            return;
        }
        // One after another, because this can go through whole folders of games.
        cx.spawn(async move |this, cx| {
            for game in new {
                let look = this.update(cx, |model, cx| model.look(game, BTreeSet::new(), cx));
                let Ok(look) = look else { return };
                look.await;
            }
        })
        .detach();
    }

    /// Looks again for a game that has no picture yet, because its program is easy to find now.
    fn find_running_picture(
        &mut self,
        id: Uuid,
        process_ids: BTreeSet<u32>,
        cx: &mut Context<Self>,
    ) {
        let look = self.looks.get(&id);
        if look.is_some_and(|look| look.image.is_some() || look.seen_running) {
            return;
        }
        if let Some(game) = find(&self.profiles, id).cloned() {
            self.begin_look(&game, true);
            self.look(game, process_ids, cx).detach();
        }
    }

    /// The old picture stays until there is an answer, so that nothing flickers.
    fn begin_look(&mut self, game: &GameProfile, seen_running: bool) {
        let look = Look {
            programs: game.game.executable_matchers.clone(),
            image: self.looks.remove(&game.id).and_then(|look| look.image),
            seen_running,
        };
        self.looks.insert(game.id, look);
    }

    fn look(
        &self,
        GameProfile { id, game, .. }: GameProfile,
        process_ids: BTreeSet<u32>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let programs = game.executable_matchers.clone();
        let (icons, store) = (self.icons.clone(), self.service.pictures());
        let find = self.system.find_picture.clone();
        let looking = self.runtime.spawn_blocking(move || {
            known_picture(&game, &icons, &store).or_else(|| {
                let found = find(&game, &process_ids)?;
                if let Some(program) = &found.program {
                    store.save(program, &found.file);
                }
                Some(found.file)
            })
        });
        cx.spawn(async move |this, cx| {
            let found = looking.await.unwrap_or_else(|error| {
                tracing::error!(%error, "could not look for a game's picture");
                None
            });
            let _ = this.update(cx, |model, cx| {
                // Meanwhile the game may have other programs, or be gone.
                let look = model.looks.get_mut(&id);
                let Some(look) = look.filter(|look| look.programs == programs) else {
                    return;
                };
                let image = found.and_then(|file| decode(&file, cx));
                // There were two looks then. They can end in any order, and one may have found it.
                if image.is_none() && look.seen_running {
                    return;
                }
                if let Some(old) = std::mem::replace(&mut look.image, image) {
                    cx.drop_image(old, None);
                }
                cx.notify();
            });
        })
    }

    /// Looks which monitors there are, one look at a time, so that an old answer cannot replace a
    /// new one.
    pub fn refresh_displays(&mut self, cx: &mut Context<Self>) {
        if self.looking_for_displays {
            self.look_again = true;
            return;
        }
        self.looking_for_displays = true;
        let service = self.service.clone();
        let work = ask(&self.runtime, async move { service.list_displays().await });
        self.then(cx, work, |model, displays, cx| {
            model.looking_for_displays = false;
            model.looked = true;
            model.drain_launches(cx);
            match displays {
                Ok(displays) => model.displays = displays,
                // Some Linux desktops do not say which monitors there are.
                Err(error) if error.code() == "unsupported_display_enumeration" => {
                    model.displays.clear();
                }
                // The page itself says so, in words.
                Err(error) if error.code() == "gamescope_unavailable" => model.remember(error),
                Err(error) => model.report(error, Origin::Action, cx),
            }
            if std::mem::take(&mut model.look_again) {
                model.refresh_displays(cx);
            }
        });
    }

    /// Whether this program can get a new version by itself.
    pub fn can_update(&self) -> bool {
        self.system.updates.is_some()
    }

    pub fn update_state(&self) -> &Update {
        &self.update
    }

    /// Whether starting again would change the screen under a running game.
    pub fn can_restart(&self) -> bool {
        !self.busy && self.status.as_ref().and_then(restore_action).is_none()
    }

    /// Looks for a new version because someone asked.
    pub fn look_for_update(&mut self, cx: &mut Context<Self>) {
        self.look_for_release(true, cx);
    }

    /// Looks for a new version once a day, for someone who wants that. There is no timer: this is
    /// asked while the window is in use.
    pub fn look_for_update_if_due(&mut self, cx: &mut Context<Self>) {
        let due = self
            .looked_for_update
            .is_none_or(|looked| looked.elapsed() >= LOOK_FOR_UPDATES_EVERY);
        if self.ready && self.settings.look_for_updates && due {
            self.look_for_release(false, cx);
        }
    }

    fn look_for_release(&mut self, asked: bool, cx: &mut Context<Self>) {
        let Some(updates) = &self.system.updates else {
            return;
        };
        // What is being downloaded or is ready stays what it is.
        if matches!(
            self.update,
            Update::Looking | Update::Downloading(_) | Update::Ready(_)
        ) {
            return;
        }
        let look = updates.look.clone();
        let prereleases = self.settings.prereleases;
        let before = std::mem::replace(&mut self.update, Update::Looking);
        self.looked_for_update = Some(Instant::now());
        cx.notify();
        let work = self.runtime.spawn_blocking(move || look(prereleases));
        self.then(cx, work, move |model, found, cx| {
            if model.settings.prereleases != prereleases {
                model.update = Update::Unknown;
                model.look_for_release(asked, cx);
                return;
            }
            match found.unwrap_or_else(|error| Err(stopped(&error))) {
                Ok(release) => {
                    model.update = release.map_or(Update::None, Update::Available);
                    if asked {
                        model.over(Origin::Action);
                    }
                }
                Err(error) => {
                    model.update = before;
                    // Without a connection there is nothing to say to someone who did not ask.
                    if asked {
                        model.report(error, Origin::Action, cx);
                    } else {
                        model.remember(error);
                    }
                }
            }
        });
    }

    pub fn download_update(&mut self, cx: &mut Context<Self>) {
        let (Some(updates), Update::Available(release)) = (&self.system.updates, &self.update)
        else {
            return;
        };
        let (download, release) = (updates.download.clone(), release.clone());
        self.update = Update::Downloading(release.clone());
        cx.notify();
        let wanted = release.clone();
        let work = self.runtime.spawn_blocking(move || download(&wanted));
        self.then(cx, work, move |model, done, cx| {
            let done = done.unwrap_or_else(|error| Err(stopped(&error)));
            model.update = match &done {
                Ok(()) => Update::Ready(release),
                // Trying the same one again would never work.
                Err(error) if error.code() == "update_replaced" => Update::Unknown,
                Err(_) => Update::Available(release),
            };
            model.settled(done, Origin::Action, cx);
        });
    }

    /// Lets someone pick a program's file, where that is possible.
    pub fn choose_program(&self) -> Option<ChooseProgram> {
        self.system.choose_program.clone()
    }

    /// Tells about something that went wrong elsewhere.
    pub fn complain(&mut self, error: AppError, cx: &mut Context<Self>) {
        self.report(error, Origin::Action, cx);
    }

    pub fn dismiss_problem(&mut self, cx: &mut Context<Self>) {
        self.problem = None;
        cx.notify();
    }

    fn then<T: 'static>(
        &self,
        cx: &mut Context<Self>,
        work: impl Future<Output = T> + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |model, cx| {
                done(model, result, cx);
                cx.notify();
            })
        })
        .detach();
    }

    fn settled(&mut self, result: Result<(), AppError>, origin: Origin, cx: &mut Context<Self>) {
        match result {
            Ok(()) => {
                self.over(Origin::Action);
                self.over(origin);
                cx.notify();
            }
            Err(error) => self.report(error, origin, cx),
        }
    }

    fn over(&mut self, origin: Origin) {
        self.problem.take_if(|problem| {
            problem.origin == origin
                || (problem.origin == Origin::Quitting && origin == Origin::Restoring)
        });
    }

    fn report(&mut self, error: AppError, origin: Origin, cx: &mut Context<Self>) {
        let cause_of_a_refused_quit = origin == Origin::Restoring
            && self
                .problem
                .as_ref()
                .is_some_and(|problem| problem.origin == Origin::Quitting);
        if !cause_of_a_refused_quit {
            self.problem = Some(Problem {
                text: explain(&error),
                origin,
            });
        }
        self.remember(error);
        cx.notify();
    }

    fn remember(&mut self, error: AppError) {
        // A failed action is reported by the event and by its own result.
        if self.problems.last() == Some(&error) {
            return;
        }
        tracing::warn!(
            category = ?error.category,
            code = error.code(),
            platform_code = error.platform_code,
            message = %error.message,
            "something went wrong"
        );
        if self.problems.len() == KEPT_PROBLEMS {
            self.problems.remove(0);
        }
        self.problems.push(error);
    }
}

/// The icon of the game's first program that someone chose or that was found before.
fn known_picture(
    game: &Game,
    icons: &BTreeMap<String, Arc<Vec<u8>>>,
    store: &PictureStore,
) -> Option<Vec<u8>> {
    game.executable_matchers.iter().find_map(|matcher| {
        let program = &matcher.executable_name;
        let Some(icon) = icons.get(&program.to_lowercase()) else {
            return store.load(program);
        };
        store.save(program, icon);
        Some(icon.to_vec())
    })
}

fn expired() -> AppError {
    AppError::validation("shortcut_expired", "Shortcut expired.")
}

fn find(profiles: &[GameProfile], id: Uuid) -> Option<&GameProfile> {
    profiles.iter().find(|profile| profile.id == id)
}

/// Starts work on the service's own threads. The result is what waits for the interface, not the
/// work.
fn ask<T, Work>(
    runtime: &tokio::runtime::Handle,
    work: Work,
) -> impl Future<Output = Result<T, AppError>> + use<T, Work>
where
    T: Send + 'static,
    Work: Future<Output = Result<T, AppError>> + Send + 'static,
{
    runtime
        .spawn(work)
        .map(|ended| ended.unwrap_or_else(|error| Err(stopped(&error))))
}

fn stopped(error: &tokio::task::JoinError) -> AppError {
    AppError::backend(
        "task_failed",
        format!("Stretched X stopped working on this: {error}"),
        None,
    )
}

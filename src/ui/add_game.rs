//! Adding a game: choosing it from what was found, then checking it.

use std::{collections::BTreeMap, sync::Arc};

use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable as _, Render,
    RenderImage, Role, ScrollHandle, SharedString, Subscription, Task, Window, div, point,
    prelude::*, px, rgb, text,
};
use uuid::Uuid;

use super::{
    controls::{
        LIST, NextItem, Press, PreviousItem, move_focus, outlined, primary, row, scroll_area,
        segment, select, strip, switch,
    },
    dialogs::{foot, frame, problem, title},
    games::{decode, picture_of, two_lines},
    model::Model,
    programs::programs_field,
    text_field::{TextField, TextFieldEvent},
    theme::{self, SOFT},
};
use crate::{
    app::{AppStatus, FoundGames},
    integrations::steam::SteamGame,
    programs::Program,
    rules::{
        choices::default_display,
        new_game::{
            NewGame, added_profile, added_profile_with_case, new_game_problem, new_game_shapes,
        },
        shapes::{AspectShape, Shape},
    },
    words::{Tone, copied_setup, explain},
};

/// Always the same, so that nothing moves from one step to the next, or while someone searches. Only
/// a small window makes it less, and then the part between the title and the buttons scrolls.
const HEIGHT: gpui::Pixels = px(500.);

pub enum AddGameEvent {
    Closed,
    /// The game is there already.
    Chosen(Uuid),
    Added,
}

pub struct AddGame {
    model: Entity<Model>,
    focus: FocusHandle,
    search: Entity<TextField>,
    list: ScrollHandle,
    form: ScrollHandle,
    found: Option<FoundGames>,
    /// The pictures of the running programs, in the same order.
    icons: Vec<Option<Arc<RenderImage>>>,
    /// The pictures that Steam has of its games, by their numbers.
    steam_icons: BTreeMap<u32, Arc<RenderImage>>,
    /// A new look takes the place of an unfinished one, whose answer then no longer counts.
    looking: Task<()>,
    draft: Option<Draft>,
    _events: Subscription,
}

/// The game as it would be added.
struct Draft {
    launcher: Option<crate::integrations::launchers::Target>,
    path: Option<std::path::PathBuf>,
    name: Entity<TextField>,
    steam_app_id: Option<u32>,
    programs: Vec<String>,
    shape: Shape,
    copy_from: Option<Uuid>,
    switch_on_start: bool,
    restore_on_exit: bool,
    adding: bool,
    /// Looking for the program of a Steam game that is not running.
    finding: Task<()>,
    _events: Subscription,
}

impl EventEmitter<AddGameEvent> for AddGame {}

impl AddGame {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&model, |_, _, cx| cx.notify()).detach();
        // Coming back from a game, or from starting one, is when the list is most likely out of
        // date.
        cx.observe_window_activation(window, |add, window, cx| {
            if window.is_window_active() {
                add.look(window, cx);
            }
        })
        .detach();
        cx.on_release(|add, cx| {
            for icon in add.take_icons() {
                cx.drop_image(icon, None);
            }
        })
        .detach();
        let label = if watches(&model, cx) {
            "Search running programs and installed games"
        } else {
            "Search installed games"
        };
        let search = cx.new(|cx| TextField::new(label, label, cx));
        let events = cx.subscribe(&search, |add, _, event, cx| {
            if *event == TextFieldEvent::Changed {
                add.list.set_offset(point(px(0.), px(0.)));
                cx.notify();
            }
        });
        window.focus(&search.focus_handle(cx), cx);
        let mut add = Self {
            model,
            focus: cx.focus_handle(),
            search,
            list: ScrollHandle::new(),
            form: ScrollHandle::new(),
            found: None,
            icons: Vec::new(),
            steam_icons: BTreeMap::new(),
            looking: Task::ready(()),
            draft: None,
            _events: events,
        };
        add.look(window, cx);
        add
    }

    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// Looks for games. What was found before stays until there is an answer.
    fn look(&mut self, window: &Window, cx: &mut Context<Self>) {
        let looking = self.model.read(cx).find_games();
        self.looking = cx.spawn_in(window, async move |this, cx| {
            let found = looking.await;
            // Nobody waits for the answer once the dialog is closed.
            let _ = this.update_in(cx, |add, window, cx| add.show(found, window, cx));
        });
    }

    fn show(&mut self, found: FoundGames, window: &mut Window, cx: &mut Context<Self>) {
        for icon in self.take_icons() {
            cx.drop_image(icon, Some(window));
        }
        let icons = found.running.iter().map(|program| program.icon.as_ref());
        self.icons = icons.map(|icon| decode(icon?, cx)).collect();
        let icons = found.steam_icons.iter();
        self.steam_icons = icons
            .filter_map(|(app_id, icon)| Some((*app_id, decode(icon, cx)?)))
            .collect();
        if let Some(draft) = &mut self.draft
            && draft.steam_app_id.is_some()
            && draft.programs.is_empty()
        {
            let running = found.running.iter();
            let running = running.filter(|program| program.steam_app_id == draft.steam_app_id);
            for program in running {
                draft.programs.push(program.executable_name.clone());
                self.model
                    .update(cx, |model, _| model.remember_icon(program));
            }
        }
        self.found = Some(found);
        cx.notify();
    }

    fn take_icons(&mut self) -> Vec<Arc<RenderImage>> {
        let steam_icons = std::mem::take(&mut self.steam_icons).into_values();
        self.icons.drain(..).flatten().chain(steam_icons).collect()
    }

    fn choose_program(&mut self, program: Program, window: &mut Window, cx: &mut Context<Self>) {
        self.model
            .update(cx, |model, _| model.remember_icon(&program));
        let Program {
            name,
            executable_name,
            steam_app_id,
            ..
        } = program;
        let games = self.model.read(cx).profiles();
        match added_profile_with_case(
            games,
            steam_app_id,
            Some(&executable_name),
            self.model.read(cx).program_case(),
        ) {
            Some(id) => cx.emit(AddGameEvent::Chosen(id)),
            None => {
                self.check(name, steam_app_id, vec![executable_name], window, cx);
                self.edit(cx, |draft| draft.path = program.picked_path);
            }
        }
    }

    fn choose_steam_game(&mut self, game: SteamGame, window: &mut Window, cx: &mut Context<Self>) {
        let games = self.model.read(cx).profiles();
        match added_profile(games, Some(game.app_id), None) {
            Some(id) => cx.emit(AddGameEvent::Chosen(id)),
            None => {
                self.check(game.name.clone(), Some(game.app_id), Vec::new(), window, cx);
                if watches(&self.model, cx) {
                    self.find_program(game, cx);
                }
            }
        }
    }

    /// Fills in the program, unless there is one by the time it is found.
    fn find_program(&mut self, game: SteamGame, cx: &mut Context<Self>) {
        let finding = self.model.read(cx).find_program(game);
        let finding = cx.spawn(async move |this, cx| {
            let Some(program) = finding.await else {
                return;
            };
            // Going back or closing the dialog also ends this task.
            let _ = this.update(cx, |add, cx| {
                add.edit(cx, |draft| {
                    if draft.programs.is_empty() {
                        draft.programs.push(program);
                    }
                });
            });
        });
        self.edit(cx, |draft| draft.finding = finding);
    }

    fn check(
        &mut self,
        name: String,
        steam_app_id: Option<u32>,
        programs: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shapes = self.shapes(cx);
        let usual = Shape::Aspect(AspectShape::R4x3);
        let field = cx.new(|cx| {
            let mut field = TextField::new("Name", "Enter a name for this game", cx);
            field.set_text(name, cx);
            field
        });
        let events = cx.subscribe(&field, |add, _, event, cx| match event {
            TextFieldEvent::Changed => cx.notify(),
            TextFieldEvent::Submitted => add.add(cx),
            TextFieldEvent::Left => {}
        });
        window.focus(&field.focus_handle(cx), cx);
        // Whoever goes on has seen the last problem.
        self.model.update(cx, Model::dismiss_problem);
        self.form.set_offset(point(px(0.), px(0.)));
        self.draft = Some(Draft {
            launcher: None,
            path: None,
            name: field,
            steam_app_id,
            programs,
            copy_from: None,
            shape: if shapes.contains(&usual) {
                usual
            } else {
                Shape::Native
            },
            switch_on_start: true,
            restore_on_exit: true,
            adding: false,
            finding: Task::ready(()),
            _events: events,
        });
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft = None;
        self.model.update(cx, Model::dismiss_problem);
        window.focus(&self.search.focus_handle(cx), cx);
        cx.notify();
    }

    fn browse(&self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = super::programs::pick_launch_program(self.model.read(cx), window, cx);
        let model = self.model.clone();
        cx.spawn_in(window, async move |this, cx| {
            let chosen = chosen.await;
            // The dialog may be closed by now, and then nobody waits for the answer.
            let _ = this.update_in(cx, |add, window, cx| match chosen {
                Ok(Some(mut program)) => {
                    if let (Some(path), Some(found)) = (&program.picked_path, &add.found)
                        && let Some(game) = path.to_str().and_then(|path| {
                            crate::programs::installed_steam_game(path, &found.steam)
                        })
                    {
                        program.steam_app_id = Some(game.app_id);
                        program.name = game.name.clone();
                    }
                    add.choose_program(program, window, cx)
                }
                Ok(None) => {}
                Err(error) => model.update(cx, |model, cx| model.complain(error, cx)),
            });
        })
        .detach();
    }

    fn shapes(&self, cx: &App) -> Vec<Shape> {
        let model = self.model.read(cx);
        let mut shapes = vec![Shape::Native];
        if let Some(status) = model.status() {
            let more = new_game_shapes(status, model.displays());
            shapes.extend(more.into_iter().map(Shape::Aspect));
        }
        shapes
    }

    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Draft)) {
        if let Some(draft) = &mut self.draft {
            change(draft);
            cx.notify();
        }
    }

    fn conflict(&self, draft: &Draft, cx: &App) -> Option<String> {
        draft
            .programs
            .iter()
            .find_map(|name| self.model.read(cx).conflict(None, name))
    }

    /// The game to add, unless something is missing.
    fn complete(&self, draft: &Draft, status: &AppStatus, cx: &App) -> Option<NewGame> {
        let name = draft.name.read(cx).text().trim().to_owned();
        let watches = status.capabilities.physical_switching;
        let missing = name.is_empty()
            || watches && draft.programs.is_empty()
            || self.conflict(draft, cx).is_some()
            || new_game_problem(status, self.model.read(cx).displays()).is_some();
        (!missing).then(|| NewGame {
            name,
            steam_app_id: draft.steam_app_id,
            programs: draft.programs.clone(),
            shape: draft.shape,
            switch_on_start: draft.switch_on_start,
            restore_on_exit: draft.restore_on_exit,
        })
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let (Some(draft), Some(status)) = (&self.draft, self.model.read(cx).status()) else {
            return;
        };
        if draft.adding {
            return;
        }
        let Some(game) = self.complete(draft, status, cx) else {
            return;
        };
        let copy_from = draft.copy_from;
        let launcher = draft.launcher.clone();
        let path = draft.path.clone();
        self.edit(cx, |draft| draft.adding = true);
        let adding = self.model.update(cx, |model, cx| {
            model.add_program(game, copy_from, path, launcher, cx)
        });
        let model = self.model.clone();
        cx.spawn(async move |this, cx| {
            let added = adding.await;
            if let Err(error) = &added {
                model.update(cx, |model, cx| model.complain(error.clone(), cx));
            }
            // Someone may have closed the dialog meanwhile.
            let _ = this.update(cx, |add, cx| {
                add.edit(cx, |draft| draft.adding = false);
                if added.is_ok() {
                    cx.emit(AddGameEvent::Added);
                }
            });
        })
        .detach();
    }

    fn pick(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let watches = watches(&self.model, cx);
        let mut parts: Vec<AnyElement> = Vec::new();
        if let Some(found) = &self.found {
            let errors = found.errors.iter().enumerate();
            parts.extend(errors.map(|(index, error)| {
                note(("not-found", index), Tone::Bad, explain(error)).into_any_element()
            }));
            let [running, steam] = [self.running(found, cx), self.steam(found, cx)];
            let installed = self.installed(found, cx);
            if running.is_empty() && steam.is_empty() && installed.is_empty() {
                let can_browse = self.model.read(cx).choose_program().is_some();
                parts.push(message(match (watches, can_browse) {
                    (true, true) => "Nothing matches. Start the game, or browse for its .exe file.",
                    (true, false) => "Nothing matches. Start the game, then come back here.",
                    (false, _) => "Nothing matches. Check that the game is installed.",
                }));
            }
            for (id, title, games) in [
                ("running-now", "Running now", running),
                ("steam", "Steam", steam),
                ("installed", "Other launchers", installed),
            ] {
                if !games.is_empty() {
                    parts.push(list_title(id, title));
                    parts.extend(games);
                }
            }
        } else {
            parts.push(message("Looking for games…"));
        }
        let games = scroll_area("found", &self.list, parts, window, cx, |list| {
            list.size_full().px(px(8.)).pb(px(8.))
        });
        let [forward, back] = [self.focus.clone(), self.focus.clone()];
        frame("Add game", &self.focus)
            .h(HEIGHT)
            .key_context(LIST)
            .on_action(move |_: &NextItem, window, cx| move_focus(&forward, true, window, cx))
            .on_action(move |_: &PreviousItem, window, cx| move_focus(&back, false, window, cx))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(11.))
                    .px(px(18.))
                    .pt(px(16.))
                    .pb(px(12.))
                    .child(title("Add game"))
                    .child(self.search.clone()),
            )
            .child(games.flex_1())
            .child(
                foot()
                    .child(div().children(watches.then(|| text!("Game not listed?"))))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(outlined("cancel", "Cancel").px(px(13.)).py(px(8.)).press(
                                true,
                                cx.listener(|_, _, _, cx| {
                                    cx.emit(AddGameEvent::Closed);
                                }),
                            ))
                            .child({
                                outlined(
                                    "browse-for-game",
                                    if self.model.read(cx).choose_program().is_some() {
                                        "Browse for its .exe"
                                    } else {
                                        "Choose program"
                                    },
                                )
                                .px(px(13.))
                                .py(px(8.))
                                .press(
                                    true,
                                    cx.listener(|add, _, window, cx| {
                                        add.browse(window, cx);
                                    }),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }

    fn running(&self, found: &FoundGames, cx: &Context<Self>) -> Vec<AnyElement> {
        let search = self.search.read(cx).text();
        let games = self.model.read(cx).profiles();
        let matching = found.running.iter().zip(&self.icons).enumerate();
        let matching = matching.filter(|(_, (program, _))| {
            matches(search, &[&program.name, &program.executable_name])
        });
        matching
            .map(|(index, (program, icon))| {
                let file = &program.executable_name;
                let before = found.running[..index].iter();
                let same = before
                    .filter(|other| other.executable_name == *file)
                    .count();
                let id = match same {
                    0 => format!("found-{file}"),
                    same => format!("found-{file}-{same}"),
                };
                let steam_icon = || self.steam_icons.get(&program.steam_app_id?);
                let icon = icon.as_ref().or_else(steam_icon);
                let picture = picture_of(&program.name, icon);
                let added = added_profile_with_case(
                    games,
                    program.steam_app_id,
                    Some(file),
                    self.model.read(cx).program_case(),
                )
                .is_some();
                let program = program.clone();
                game_row(id, picture, &program.name, file, added)
                    .press(
                        true,
                        cx.listener(move |add, _, window, cx| {
                            add.choose_program(program.clone(), window, cx);
                        }),
                    )
                    .into_any_element()
            })
            .collect()
    }

    fn steam(&self, found: &FoundGames, cx: &Context<Self>) -> Vec<AnyElement> {
        let search = self.search.read(cx).text();
        let games = self.model.read(cx).profiles();
        let runs = |game: &SteamGame| {
            let mut running = found.running.iter();
            running.any(|program| program.steam_app_id == Some(game.app_id))
        };
        let matching = found.steam.iter();
        let matching = matching.filter(|game| matches(search, &[&game.name]) && !runs(game));
        matching
            .map(|game| {
                let added = added_profile(games, Some(game.app_id), None).is_some();
                let picture = picture_of(&game.name, self.steam_icons.get(&game.app_id));
                let id = format!("steam-{}", game.app_id);
                let game = game.clone();
                game_row(id, picture, &game.name, "Installed with Steam", added)
                    .press(
                        true,
                        cx.listener(move |add, _, window, cx| {
                            add.choose_steam_game(game.clone(), window, cx);
                        }),
                    )
                    .into_any_element()
            })
            .collect()
    }

    fn installed(&self, found: &FoundGames, cx: &Context<Self>) -> Vec<AnyElement> {
        let search = self.search.read(cx).text();
        let profiles = self.model.read(cx).profiles();
        found
            .installed
            .iter()
            .enumerate()
            .filter_map(|(index, game)| {
                let label = game.target.provider().label();
                if !matches(
                    search,
                    &[
                        &game.name,
                        label,
                        game.program.as_deref().unwrap_or_default(),
                    ],
                ) {
                    return None;
                }
                let added = profiles
                    .iter()
                    .find(|p| p.game.launcher.as_deref() == Some(&game.target))
                    .map(|p| p.id);
                let game = game.clone();
                Some(
                    game_row(
                        format!("installed-{index}"),
                        picture_of(&game.name, None),
                        &game.name,
                        label,
                        added.is_some(),
                    )
                    .press(
                        true,
                        cx.listener(move |add, _, window, cx| {
                            if let Some(id) = added {
                                cx.emit(AddGameEvent::Chosen(id));
                                return;
                            }
                            add.check(
                                game.name.clone(),
                                None,
                                game.program.clone().into_iter().collect(),
                                window,
                                cx,
                            );
                            add.edit(cx, |draft| draft.launcher = Some(game.target.clone()));
                        }),
                    )
                    .into_any_element(),
                )
            })
            .collect()
    }

    fn check_form(
        &self,
        draft: &Draft,
        status: &AppStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let watches = status.capabilities.physical_switching;
        let usable = !draft.adding;
        let problem = new_game_problem(status, self.model.read(cx).displays());
        let mut parts: Vec<AnyElement> = Vec::new();
        parts
            .extend(problem.map(|problem| {
                note("cannot-add", Tone::Bad, explain(&problem)).into_any_element()
            }));
        parts.push(field("Name", draft.name.clone()).into_any_element());
        if watches || draft.launcher.is_some() {
            parts.push(self.programs(draft, cx).into_any_element());
        }
        let sources: Vec<_> = self.model.read(cx).copy_sources().collect();
        if !sources.is_empty() || draft.copy_from.is_some() {
            let ids: Vec<_> = std::iter::once(None)
                .chain(sources.iter().map(|game| Some(game.id)))
                .collect();
            let names = std::iter::once("Choose a shape".into())
                .chain(sources.iter().map(|game| game.game.name.clone().into()))
                .collect();
            let chosen = ids.iter().position(|id| *id == draft.copy_from);
            let label = "Copy display settings from";
            let picker = select(
                "copy-settings",
                label,
                names,
                chosen,
                px(280.),
                usable,
                cx.listener(move |add, index: &usize, _, cx| {
                    add.edit(cx, |draft| draft.copy_from = ids[*index]);
                }),
            )
            .ask("Choose again");
            let mut choice = field(label, picker);
            if let Some(source) = sources.iter().find(|game| Some(game.id) == draft.copy_from) {
                let detail =
                    copied_setup(source, self.model.read(cx).displays(), status.launch_only());
                choice = choice.child(
                    div()
                        .mt(px(5.))
                        .truncate()
                        .text_color(rgb(SOFT))
                        .child(text!(detail)),
                );
            }
            parts.push(choice.into_any_element());
        }
        if draft.copy_from.is_none() {
            parts.push(self.shape(draft, window, cx).into_any_element());
        }
        if watches {
            parts.push(switches(draft, cx).into_any_element());
        }
        // A running game can change the screen on Enter, even before the form scrolls.
        let warning = if let Some(message) = self.conflict(draft, cx) {
            Some(
                note("program-conflict", Tone::Bad, message)
                    .flex_none()
                    .mx(px(18.))
                    .my(px(6.)),
            )
        } else {
            self.changes_at_once(draft, status, cx).then(|| {
                let name = draft.name.read(cx).text().trim();
                let name = if name.is_empty() || name.chars().count() > 40 {
                    "This game"
                } else {
                    name
                };
                let warning =
                    format!("{name} is running, so your screen changes as soon as you add it.");
                note("changes-now", Tone::Live, warning)
                    .debug_selector(|| "changes-now".into())
                    .flex_none()
                    .mx(px(18.))
                    .my(px(6.))
            })
        };
        let form = scroll_area("form", &self.form, parts, window, cx, |form| {
            form.size_full().gap(px(15.)).px(px(18.)).pb(px(16.))
        });
        let complete = usable && self.complete(draft, status, cx).is_some();
        frame("Check and add", &self.focus)
            .h(HEIGHT)
            .child(
                div()
                    .flex_none()
                    .px(px(18.))
                    .pt(px(16.))
                    .pb(px(12.))
                    .child(title("Check and add")),
            )
            .child(form.flex_1())
            .children(warning)
            .child(
                foot()
                    .child(
                        outlined("back-to-list", "Back")
                            .px(px(13.))
                            .py(px(8.))
                            .press(
                                usable,
                                cx.listener(|add, _, window, cx| add.back(window, cx)),
                            ),
                    )
                    .child(
                        primary("add-checked-game", "Add game")
                            .px(px(14.))
                            .py(px(9.))
                            .press(complete, cx.listener(|add, _, _, cx| add.add(cx))),
                    ),
            )
            .into_any_element()
    }

    fn programs(&self, draft: &Draft, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let watching = watches(&self.model, cx);
        let hint = if !watching {
            "Optional. For Wine, enter the Windows program name with its exact capitalisation."
        } else if self.model.read(cx).choose_program().is_none() {
            "Start the game and come back here, or type the name of its program."
        } else if draft.steam_app_id.is_some() {
            "Choose its .exe, or start the game and come back here."
        } else {
            "Choose the program that starts when you play this game."
        };
        let add = cx.weak_entity();
        // Another game starts afresh, with nothing typed.
        let key = format!("new-programs-{}", draft.name.entity_id());
        let programs = programs_field(
            key,
            self.model.clone(),
            draft.programs.clone(),
            draft.steam_app_id,
            !draft.adding,
            move |programs, _, cx| {
                // The dialog may be closed by now.
                let _ = add.update(cx, |add, cx| {
                    add.edit(cx, |draft| draft.programs = programs);
                });
            },
        );
        let hint_line = div().mt(px(4.)).text_size(px(12.)).text_color(rgb(SOFT));
        field(
            if watching {
                "Switch when this program starts"
            } else {
                "Game program for monitor switching"
            },
            programs,
        )
        .child(if draft.programs.is_empty() {
            hint_line.child(text!(hint))
        } else {
            // It keeps its place, so that nothing below it moves.
            hint_line.invisible().child(hint)
        })
    }

    fn shape(
        &self,
        draft: &Draft,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let displays = self.model.read(cx).displays();
        let display = default_display(displays);
        let name = display.map_or_else(
            || "Shape".into(),
            |display| {
                format!(
                    "Shape on {}",
                    crate::words::monitor_label(display, displays)
                )
            },
        );
        let usable = !draft.adding;
        let shapes = self.shapes(cx).into_iter().map(|shape| {
            let chosen = shape == draft.shape;
            segment("new-shape", shape.label(), chosen, usable, window).press(
                usable,
                cx.listener(move |add, _, _, cx| add.edit(cx, |draft| draft.shape = shape)),
            )
        });
        field(name, div().flex().flex_wrap().gap(px(4.)).children(shapes))
    }

    fn changes_at_once(&self, draft: &Draft, status: &AppStatus, cx: &App) -> bool {
        let running = self.found.iter().flat_map(|found| &found.running);
        let mut running = running.map(|program| program.executable_name.as_str());
        status.capabilities.physical_switching
            && !status.automation_paused
            && status.user_pause.is_none()
            && draft.switch_on_start
            && running.any(|running| {
                let mut programs = draft.programs.iter();
                programs.any(|program| {
                    crate::process::executable_matches(
                        program,
                        running,
                        self.model.read(cx).program_case(),
                    )
                })
            })
    }
}

impl Render for AddGame {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.model.read(cx).status().cloned();
        let dialog = match (&self.draft, status) {
            (Some(draft), Some(status)) => self.check_form(draft, &status, window, cx),
            _ => self.pick(window, cx),
        };
        let problem = problem(&self.model, cx);
        div()
            .relative()
            // A dialog with a height of its own only shrinks inside a column.
            .flex()
            .flex_col()
            .max_w_full()
            .max_h_full()
            .child(dialog)
            .children(problem.map(|problem| problem.left(px(12.)).right(px(12.)).bottom(px(68.))))
    }
}

fn watches(model: &Entity<Model>, cx: &App) -> bool {
    let status = model.read(cx).status();
    status.is_some_and(|status| status.capabilities.physical_switching)
}

fn matches(search: &str, texts: &[&str]) -> bool {
    let search = search.trim().to_lowercase();
    texts.join(" ").to_lowercase().contains(&search)
}

fn switches(draft: &Draft, cx: &mut Context<AddGame>) -> impl IntoElement + use<> {
    let usable = !draft.adding;
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(10.))
        .child(
            switch(
                "new-switch-on-start",
                "Switch when the game starts",
                draft.switch_on_start,
            )
            .press(
                usable,
                cx.listener(|add, _, _, cx| {
                    add.edit(cx, |draft| draft.switch_on_start = !draft.switch_on_start);
                }),
            ),
        )
        .child(
            switch(
                "new-restore-on-close",
                "Put my desktop back when it closes",
                draft.restore_on_exit,
            )
            .press(
                usable,
                cx.listener(|add, _, _, cx| {
                    add.edit(cx, |draft| draft.restore_on_exit = !draft.restore_on_exit);
                }),
            ),
        )
}

/// Something to fill in, with its name above.
fn field(name: impl Into<SharedString>, content: impl IntoElement) -> gpui::Stateful<gpui::Div> {
    let name = name.into();
    div()
        .id(name.clone())
        .role(Role::Group)
        .aria_label(name.clone())
        .flex()
        .flex_col()
        .child(div().mb(px(6.)).text_color(rgb(SOFT)).child(name))
        .child(content)
}

fn note(id: impl Into<gpui::ElementId>, tone: Tone, text: String) -> gpui::Stateful<gpui::Div> {
    strip(id, theme::tone(tone))
        .role(Role::Note)
        .aria_label(text.clone())
        .child(text)
}

fn message(text: &'static str) -> AnyElement {
    div()
        .px(px(10.))
        .py(px(8.))
        .text_color(rgb(SOFT))
        .child(text!(text))
        .into_any_element()
}

fn list_title(id: &'static str, title: &'static str) -> AnyElement {
    div()
        .id(id)
        .role(Role::Heading)
        .aria_label(title)
        .mt(px(8.))
        .mb(px(3.))
        .mx(px(10.))
        .text_size(px(12.))
        .text_color(rgb(SOFT))
        .child(title)
        .into_any_element()
}

fn game_row(
    id: String,
    picture: AnyElement,
    name: &str,
    detail: &str,
    added: bool,
) -> gpui::Stateful<gpui::Div> {
    let about = if added {
        format!("{detail}, added")
    } else {
        detail.to_owned()
    };
    row(SharedString::from(id), name.to_owned())
        .aria_description(about)
        .gap(px(11.))
        .px(px(10.))
        .py(px(7.))
        .hover(|style| style.bg(rgb(theme::RAISE)))
        .child(picture)
        .child(two_lines(name.to_owned(), detail.to_owned(), rgb(SOFT)))
        .children(added.then(|| {
            div()
                .flex_none()
                .text_size(px(12.))
                .text_color(rgb(SOFT))
                .child("Added")
        }))
}

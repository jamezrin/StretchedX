//! The view: the title bar, and which page and which dialog is open below it.

use gpui::{
    AnyElement, App, ClipboardItem, Context, Div, Entity, FocusHandle, KeyBinding, Pixels, Point,
    Render, Role, ScrollHandle, Stateful, Window, actions, anchored, div, point, prelude::*, px,
    relative, rgb,
};
use uuid::Uuid;

use super::{
    add_game::{AddGame, AddGameEvent},
    controls::{
        Dismiss, LIST, NextControl, NextItem, Press, PreviousControl, PreviousItem, backdrop,
        button, menu_list, move_focus,
    },
    dialogs::{About, Proposed, Question, problem, veil},
    model::{Command, Model},
    presets::Presets,
    text_field,
    theme::{self, BAD, FONT, INK, LINE, PANEL, SOFT, TEXT_SIZE},
    title_bar::{self, RAIL_WIDTH, restore_label},
};
use crate::{
    settings::PauseChoice,
    words::{RestoreAction, pause_label, pause_label_for, restore_action},
};

actions!(stretchedx, [Quit, OpenSettings]);

/// What every window needs, once.
pub fn prepare(cx: &mut App) {
    theme::add_fonts(cx);
    text_field::bind_keys(cx);
    cx.bind_keys([
        KeyBinding::new("ctrl-q", Quit, None),
        KeyBinding::new("ctrl-,", OpenSettings, None),
        KeyBinding::new("escape", Dismiss, None),
        KeyBinding::new("tab", NextControl, None),
        KeyBinding::new("shift-tab", PreviousControl, None),
        KeyBinding::new("down", NextItem, Some(LIST)),
        KeyBinding::new("up", PreviousItem, Some(LIST)),
    ]);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Game,
    Settings,
    History,
}

/// A list of things to do that is open above the page.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Menu {
    App,
    /// What can be done with a game in the list, where it was right-clicked.
    Game(Uuid, Point<Pixels>),
}

/// What has to be answered or closed before anything else.
enum Dialog {
    Add(Entity<AddGame>),
    Presets(Entity<Presets>),
    Question(Question),
}

impl Dialog {
    fn focus(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Presets(presets) => presets.read(cx).frame.clone(),
            Self::Add(add) => add.read(cx).focus().clone(),
            Self::Question(question) => question.frame.clone(),
        }
    }

    fn is_test(&self) -> bool {
        self.asks(About::Test)
    }

    fn asks(&self, about: About) -> bool {
        matches!(self, Self::Question(question) if question.about == about)
    }
}

pub struct Shell {
    pub(super) model: Entity<Model>,
    page: Page,
    pub(super) menu: Option<Menu>,
    /// The game's sizes are chosen one by one, although they make up a shape.
    pub(super) custom: bool,
    /// What waits for an answer to [`About::UnlistedSize`].
    pub(super) proposed: Option<Proposed>,
    /// The game's color vibrance is typed by hand, although it may match a preset.
    pub(super) custom_vibrance: bool,
    /// The game that was chosen last time anything changed.
    chosen: Option<(Uuid, String)>,
    pub(super) games_scroll: ScrollHandle,
    pub(super) page_scroll: ScrollHandle,
    pub(super) settings_scroll: ScrollHandle,
    pub(super) history_scroll: ScrollHandle,
    /// What was put on the clipboard since this page opened.
    pub(super) copied: Option<String>,
    focus: FocusHandle,
    /// The open list.
    list: FocusHandle,
    /// What opened the list or the dialog, which gets the focus back.
    opener: Option<FocusHandle>,
    dialog: Option<Dialog>,
    /// Someone was asked what to do about a desktop that does not fit.
    asked: bool,
    /// The title bar is pressed, so the window goes with the pointer.
    pub(super) moving: bool,
}

impl Shell {
    pub fn new(
        model: Entity<Model>,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_in(&model, window, |shell, _, window, cx| {
            shell.follow_choice(cx);
            shell.follow_test(window, cx);
            shell.follow_restore(window, cx);
            shell.model.update(cx, Model::find_pictures);
            shell.model.update(cx, Model::look_for_update_if_due);
            cx.notify();
        })
        .detach();
        // Meanwhile a monitor may have been connected, or animations turned off.
        cx.observe_window_activation(window, |shell, window, cx| {
            if window.is_window_active() {
                #[cfg(windows)]
                cx.set_reduce_motion(crate::system::reduced_motion());
                shell.model.update(cx, Model::refresh_displays);
                shell.model.update(cx, Model::look_for_update_if_due);
            }
        })
        .detach();
        // Without a focus, shortcuts would go nowhere.
        cx.on_focus_lost(window, |shell, window, cx| {
            let dialog = shell.dialog.as_ref().map(|dialog| dialog.focus(cx));
            window.focus(dialog.as_ref().unwrap_or(&shell.focus), cx);
        })
        .detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut shell = Self {
            model,
            page,
            menu: None,
            custom: false,
            proposed: None,
            custom_vibrance: false,
            chosen: None,
            games_scroll: ScrollHandle::new(),
            page_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            history_scroll: ScrollHandle::new(),
            copied: None,
            focus,
            list: cx.focus_handle(),
            opener: None,
            dialog: None,
            asked: false,
            moving: false,
        };
        shell.follow_choice(cx);
        shell.follow_test(window, cx);
        shell.follow_restore(window, cx);
        shell.model.update(cx, Model::find_pictures);
        shell
    }

    /// Shows another game from the top, and its name in the list.
    fn follow_choice(&mut self, cx: &Context<Self>) {
        let model = self.model.read(cx);
        let selected = model.selected();
        let chosen = selected.map(|game| game.id);
        if self.chosen.as_ref().map(|(id, name)| (*id, name.as_str()))
            == selected.map(|game| (game.id, game.preset_name.as_str()))
        {
            return;
        }
        self.chosen = selected.map(|game| (game.id, game.preset_name.clone()));
        self.copied = None;
        self.custom = false;
        self.custom_vibrance = false;
        self.page_scroll.set_offset(point(px(0.), px(0.)));
        let games = model.profiles();
        if let Some(index) = games.iter().position(|game| Some(game.id) == chosen) {
            self.games_scroll.scroll_to_item(index);
        }
    }

    pub fn page(&self) -> Page {
        self.page
    }

    pub(super) fn open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(window, cx);
        if !self.dialog.as_ref().is_some_and(Dialog::is_test) {
            self.close_dialog(window, cx);
        }
        if page == Page::History {
            self.history_scroll.set_offset(point(px(0.), px(0.)));
        }
        self.page = page;
        self.copied = None;
        cx.notify();
    }

    pub(super) fn open_menu(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        self.opener = window.focused(cx);
        self.menu = Some(menu);
        window.focus(&self.list, cx);
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            self.give_focus_back(window, cx);
            cx.notify();
        }
    }

    fn menu(&self, menu: Menu, cx: &mut Context<Self>) -> AnyElement {
        match menu {
            Menu::App => self.app_menu(cx).into_any_element(),
            Menu::Game(id, at) => self.game_menu(id, at, cx).into_any_element(),
        }
    }

    fn game_menu(
        &self,
        id: Uuid,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let mut games = model.profiles().iter();
        let game = games.find(|game| game.id == id);
        let usable = game.is_some() && !model.locked(id);
        let name = game.map_or("Game", |game| &game.game.name).to_owned();
        let paused = game.is_some_and(|game| game.paused());
        let pause = model.watches().then(|| {
            menu_item("menu-pause-game", pause_label(paused)).press(
                usable,
                cx.listener(move |shell, _, window, cx| {
                    shell.close_menu(window, cx);
                    shell
                        .model
                        .update(cx, |model, cx| model.set_paused(id, !paused, cx));
                }),
            )
        });
        let remove = menu_item("menu-remove-game", "Remove game")
            .text_color(rgb(BAD))
            .press(
                usable,
                cx.listener(move |shell, _, window, cx| {
                    shell.close_menu(window, cx);
                    shell.ask(About::Removal(id), window, cx);
                }),
            );
        anchored()
            .position(at)
            .snap_to_window_with_margin(px(8.))
            .child(
                menu_list("game-menu", name, &self.list, px(160.))
                    .children(pause)
                    .child(remove),
            )
    }

    fn app_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let status = model.status();
        let restore = status.and_then(restore_action);
        let can_switch = model.watches();
        let can_pause = !model.busy();
        let pauses: &[(&str, Option<PauseChoice>)] =
            if status.is_some_and(|status| status.user_pause.is_some()) {
                &[("menu-resume", None)]
            } else {
                &[
                    ("menu-pause-quarter", Some(PauseChoice::QuarterHour)),
                    ("menu-pause-hour", Some(PauseChoice::Hour)),
                    ("menu-pause-indefinite", Some(PauseChoice::Indefinite)),
                ]
            };
        let item = |id: &'static str, text: &'static str, keys: &'static str| {
            menu_item(id, text)
                .aria_keyshortcuts(keys)
                .child(div().text_color(rgb(SOFT)).child(keys))
        };
        let rule = || div().h(px(1.)).my(px(5.)).bg(rgb(LINE));
        menu_list("menu", "Stretched X", &self.list, px(232.))
            .absolute()
            .top(px(38.))
            .left(px(8.))
            .when(can_switch, |menu| {
                let text = restore_label(restore.unwrap_or(RestoreAction::Restore));
                menu.child(item("menu-restore", text, "").press(
                    restore.is_some(),
                    cx.listener(|shell, _, window, cx| {
                        shell.close_menu(window, cx);
                        shell.restore(window, cx);
                    }),
                ))
                .child(rule())
                .children(pauses.iter().map(|&(id, choice)| {
                    menu_item(id, pause_label_for(choice)).press(
                        can_pause,
                        cx.listener(move |shell, _, window, cx| {
                            shell.close_menu(window, cx);
                            shell
                                .model
                                .update(cx, |model, cx| model.set_pause(choice, cx));
                        }),
                    )
                }))
                .child(rule())
            })
            .child(item("menu-settings", "Settings", "Ctrl+,").press(
                true,
                cx.listener(|shell, _, window, cx| shell.open(Page::Settings, window, cx)),
            ))
            .child(rule())
            .child(item("menu-quit", "Quit", "Ctrl+Q").press(
                true,
                cx.listener(|shell, _, window, cx| {
                    shell.close_menu(window, cx);
                    shell.model.read(cx).send(Command::Quit);
                }),
            ))
    }

    pub(super) fn open_presets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.model.update(cx, Model::dismiss_problem);
        self.opener = window.focused(cx);
        let model = self.model.clone();
        let presets = cx.new(|cx| Presets::new(model, window, cx));
        cx.subscribe_in(&presets, window, |shell, _, _, window, cx| {
            shell.close_dialog(window, cx)
        })
        .detach();
        self.dialog = Some(Dialog::Presets(presets));
        cx.notify();
    }

    pub(super) fn open_add_game(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Whoever goes on has seen the last problem.
        self.model.update(cx, Model::dismiss_problem);
        self.opener = window.focused(cx);
        let model = self.model.clone();
        let add = cx.new(|cx| AddGame::new(model, window, cx));
        cx.subscribe_in(&add, window, |shell, _, event, window, cx| {
            match event {
                AddGameEvent::Closed => return shell.close_dialog(window, cx),
                AddGameEvent::Chosen(id) => {
                    let id = *id;
                    shell.model.update(cx, |model, cx| model.select(id, cx));
                }
                AddGameEvent::Added => {}
            }
            shell.open(Page::Game, window, cx);
        })
        .detach();
        self.dialog = Some(Dialog::Add(add));
        cx.notify();
    }

    pub(super) fn ask(&mut self, about: About, window: &mut Window, cx: &mut Context<Self>) {
        // One question at a time, and the focus returns to where it was before the first.
        if self.dialog.is_none() {
            self.opener = window.focused(cx);
        }
        if about != About::Test {
            self.model.update(cx, Model::dismiss_problem);
        }
        self.dialog = Some(Dialog::Question(Question::new(about, window, cx)));
        cx.notify();
    }

    /// Asks about a test for as long as there is one, also in a window that was opened meanwhile.
    fn follow_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let testing = self.model.read(cx).countdown().is_some();
        let asking = self.dialog.as_ref().is_some_and(Dialog::is_test);
        if testing && !asking {
            self.ask(About::Test, window, cx);
        } else if asking && !testing {
            self.close_dialog(window, cx);
        }
    }

    /// Asks once by itself what to do about a saved desktop that does not fit, and stops asking when
    /// that is over.
    fn follow_restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let about = About::OtherMonitors;
        if !self.does_not_fit(cx) {
            self.asked = false;
            if self
                .dialog
                .as_ref()
                .is_some_and(|dialog| dialog.asks(about))
            {
                self.close_dialog(window, cx);
            }
        } else if !self.asked && self.dialog.is_none() {
            self.asked = true;
            self.ask(about, window, cx);
        }
    }

    fn does_not_fit(&self, cx: &App) -> bool {
        let status = self.model.read(cx).status();
        status.is_some_and(|status| status.does_not_fit)
    }

    pub(super) fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.read(cx).status().and_then(|s| s.recovery_issue)
            == Some(crate::backend::choice::RecoveryIssue::Repaired)
        {
            self.ask(About::ManualRepair, window, cx);
        } else if self.does_not_fit(cx) {
            self.asked = true;
            self.ask(About::OtherMonitors, window, cx);
        } else {
            self.model.update(cx, Model::restore);
        }
    }

    /// Escape. During a test this is an answer too.
    fn dismiss_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.as_ref().is_some_and(Dialog::is_test) {
            self.model.update(cx, Model::end_test);
        } else {
            self.close_dialog(window, cx);
        }
    }

    pub(super) fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.take().is_some() {
            self.give_focus_back(window, cx);
            cx.notify();
        }
    }

    pub(super) fn remove(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        self.wait_for_answer(true, cx);
        let removing = self.model.update(cx, |model, cx| model.remove(id, cx));
        cx.spawn_in(window, async move |this, cx| {
            let removed = removing.await;
            // The window may be gone by now.
            let _ = this.update_in(cx, |shell, window, cx| match removed {
                Ok(()) => shell.close_dialog(window, cx),
                Err(_) => shell.wait_for_answer(false, cx),
            });
        })
        .detach();
    }

    pub(super) fn copy(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        self.copied = Some(text);
        cx.notify();
    }

    fn wait_for_answer(&mut self, waiting: bool, cx: &mut Context<Self>) {
        if let Some(Dialog::Question(question)) = &mut self.dialog {
            question.waiting = waiting;
            cx.notify();
        }
    }

    fn give_focus_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(opener) = self.opener.take() {
            window.focus(&opener, cx);
        }
    }

    fn move_focus(&self, forward: bool, window: &mut Window, cx: &mut App) {
        match &self.dialog {
            Some(dialog) => move_focus(&dialog.focus(cx), forward, window, cx),
            None if forward => window.focus_next(cx),
            None => window.focus_prev(cx),
        }
    }
}

fn menu_item(id: &'static str, text: &'static str) -> Stateful<Div> {
    button(id, text)
        .role(Role::MenuItem)
        .justify_between()
        .w_full()
        .px(px(9.))
        .py(px(7.))
        .rounded(px(4.))
        .hover(|style| style.bg(rgb(LINE)))
        .child(text)
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.page {
            Page::Game => self.game_page(window, cx),
            Page::Settings => self.settings_page(window, cx),
            Page::History => self.history_page(window, cx),
        };
        let games = self.game_list(window, cx).into_any_element();
        let dialog = self.dialog.as_ref().map(|dialog| match dialog {
            Dialog::Presets(presets) => veil(presets.clone(), window),
            Dialog::Add(add) => veil(add.clone(), window),
            Dialog::Question(question) => veil(self.question(question, cx), window),
        });
        // Where someone adds a game, it is shown among the games.
        let problem = match &self.dialog {
            Some(Dialog::Add(_)) => None,
            _ => problem(&self.model, cx),
        };
        let app = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(PANEL))
            .text_color(rgb(INK))
            .text_size(TEXT_SIZE)
            .line_height(relative(1.4))
            .font_family(FONT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|shell, _: &Quit, _, cx| {
                shell.model.read(cx).send(Command::Quit);
            }))
            .on_action(cx.listener(|shell, _: &OpenSettings, window, cx| {
                shell.open(Page::Settings, window, cx);
            }))
            .on_action(cx.listener(|shell, _: &Dismiss, window, cx| {
                if shell.menu.is_some() {
                    shell.close_menu(window, cx);
                } else if shell.dialog.is_none() && shell.page == Page::History {
                    shell.open(Page::Settings, window, cx);
                } else {
                    shell.dismiss_dialog(window, cx);
                }
            }))
            .on_action(cx.listener(|shell, _: &NextControl, window, cx| {
                shell.move_focus(true, window, cx);
            }))
            .on_action(cx.listener(|shell, _: &PreviousControl, window, cx| {
                shell.move_focus(false, window, cx);
            }))
            .child(self.watch_drag(cx))
            .child(self.title_bar(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(games)
                    .child(div().flex_1().min_w_0().h_full().child(page)),
            )
            .children(dialog)
            .children(problem.map(|problem| {
                problem
                    .left(RAIL_WIDTH + px(20.))
                    .right(px(20.))
                    .bottom(px(72.))
            }))
            .when_some(self.menu, |app, menu| {
                let shell = cx.entity();
                app.child(backdrop(move |window, cx| {
                    shell.update(cx, |shell, cx| shell.close_menu(window, cx));
                }))
                .child(self.menu(menu, cx))
            });
        title_bar::framed(app, window)
    }
}

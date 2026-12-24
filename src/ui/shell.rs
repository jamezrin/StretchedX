//! The view: the title bar, and which page and which dialog is open below it.

use gpui::{
    App, Context, Entity, FocusHandle, KeyBinding, MouseButton, Render, Role, Window, actions, div,
    prelude::*, px, relative, rgb,
};

use super::{
    controls::{Press, button, cross, heading, menu_list, move_focus, strip},
    model::{Command, Model},
    theme::{self, BAD, FONT, INK, LINE, PANEL, RAIL, SOFT},
    title_bar::{self, RAIL_WIDTH, restore_label},
};
use crate::words::{RestoreAction, restore_action};

actions!(
    stretchedx,
    [
        Quit,
        OpenSettings,
        Dismiss,
        NextControl,
        PreviousControl,
        NextItem,
        PreviousItem
    ]
);

/// Where the arrow keys move.
const LIST: &str = "List";

/// What every window needs, once.
pub fn prepare(cx: &mut App) {
    theme::add_fonts(cx);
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
}

pub struct Shell {
    pub(super) model: Entity<Model>,
    page: Page,
    pub(super) menu_open: bool,
    focus: FocusHandle,
    /// The open list.
    list: FocusHandle,
    /// What opened the list, which gets the focus back.
    opener: Option<FocusHandle>,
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
        cx.observe(&model, |_, _, cx| cx.notify()).detach();
        // Without a focus, shortcuts would go nowhere.
        cx.on_focus_lost(window, |shell, window, cx| window.focus(&shell.focus, cx))
            .detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            model,
            page,
            menu_open: false,
            focus,
            list: cx.focus_handle(),
            opener: None,
            moving: false,
        }
    }

    pub fn page(&self) -> Page {
        self.page
    }

    fn open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(window, cx);
        self.page = page;
        cx.notify();
    }

    pub(super) fn open_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.opener = window.focused(cx);
        self.menu_open = true;
        window.focus(&self.list, cx);
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.menu_open) {
            if let Some(opener) = self.opener.take() {
                window.focus(&opener, cx);
            }
            cx.notify();
        }
    }

    fn menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let status = self.model.read(cx).status();
        let restore = status.and_then(restore_action);
        let can_switch = status.is_some_and(|status| status.capabilities.physical_switching);
        let item = |id: &'static str, text: &'static str, keys: &'static str| {
            button(id, text)
                .role(Role::MenuItem)
                .aria_keyshortcuts(keys)
                .justify_between()
                .w_full()
                .px(px(9.))
                .py(px(7.))
                .rounded(px(4.))
                .hover(|style| style.bg(rgb(LINE)))
                .child(text)
                .child(div().text_color(rgb(SOFT)).child(keys))
        };
        let rule = || div().h(px(1.)).my(px(5.)).bg(rgb(LINE));
        menu_list("menu", "Stretched X", &self.list, px(232.))
            .key_context(LIST)
            .absolute()
            .top(px(38.))
            .left(px(8.))
            .when(can_switch, |menu| {
                let text = restore_label(restore.unwrap_or(RestoreAction::Restore));
                menu.child(item("menu-restore", text, "").press(
                    restore.is_some(),
                    cx.listener(|shell, _, window, cx| {
                        shell.close_menu(window, cx);
                        shell.model.update(cx, |model, cx| model.restore(cx));
                    }),
                ))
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

    /// What went wrong last. It lies over the page, so that nothing moves.
    fn problem(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let text = self.model.read(cx).problem()?.to_owned();
        Some(
            strip("problem", rgb(BAD))
                .role(Role::Alert)
                .aria_label(text.clone())
                .occlude()
                .absolute()
                .left(RAIL_WIDTH + px(20.))
                .right(px(20.))
                .bottom(px(72.))
                .flex()
                .items_start()
                .gap(px(10.))
                .shadow_lg()
                .child(div().flex_1().min_w_0().child(text))
                .child(
                    button("dismiss-problem", "Dismiss")
                        .size(px(18.))
                        .flex_none()
                        .justify_center()
                        .rounded(px(3.))
                        .hover(|style| style.bg(rgb(LINE)))
                        .child(cross(SOFT))
                        .press(
                            true,
                            cx.listener(|shell, _, _, cx| {
                                shell
                                    .model
                                    .update(cx, |model, cx| model.dismiss_problem(cx));
                            }),
                        ),
                ),
        )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match self.page {
            Page::Settings => "Settings".to_owned(),
            Page::Game => self
                .model
                .read(cx)
                .selected()
                .map(|profile| profile.game.name.clone())
                .unwrap_or_default(),
        };
        let app = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(PANEL))
            .text_color(rgb(INK))
            .text_size(px(13.))
            .line_height(relative(1.4))
            .font_family(FONT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|shell, _: &Quit, _, cx| {
                shell.model.read(cx).send(Command::Quit);
            }))
            .on_action(cx.listener(|shell, _: &OpenSettings, window, cx| {
                shell.open(Page::Settings, window, cx);
            }))
            .on_action(cx.listener(|shell, _: &Dismiss, window, cx| shell.close_menu(window, cx)))
            .on_action(cx.listener(|shell, _: &NextItem, window, cx| {
                move_focus(&shell.list, true, window, cx);
            }))
            .on_action(cx.listener(|shell, _: &PreviousItem, window, cx| {
                move_focus(&shell.list, false, window, cx);
            }))
            .on_action(|_: &NextControl, window, cx| window.focus_next(cx))
            .on_action(|_: &PreviousControl, window, cx| window.focus_prev(cx))
            .child(self.watch_drag(cx))
            .child(self.title_bar(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(div().w(RAIL_WIDTH).h_full().flex_none().bg(rgb(RAIL)))
                    .child(div().px(px(20.)).py(px(12.)).child(heading(title))),
            )
            .children(self.problem(cx))
            .when(self.menu_open, |app| {
                // Any press beside the menu only closes it.
                app.child(div().absolute().size_full().occlude().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|shell, _, window, cx| {
                        shell.close_menu(window, cx);
                    }),
                ))
                .child(self.menu(cx))
            });
        title_bar::framed(app, window)
    }
}

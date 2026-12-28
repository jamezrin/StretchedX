//! What lies above the page and has to be answered or closed first.

use gpui::{
    AnyElement, App, BoxShadow, Context, Div, Entity, FocusHandle, Role, SharedString, Stateful,
    Window, div, hsla, prelude::*, px, relative, rgb, rgba, text,
};
use uuid::Uuid;

use super::{
    controls::{Press, button, cross, heading, outlined, primary, strip},
    model::Model,
    shell::Shell,
    theme::{BAD, LINE, PANEL, SOFT, STRONG},
    title_bar,
};
use crate::{
    domain::{DisplaySettings, GpuVendor},
    rules::choices::target_display,
    words::{monitor_label, size, test_question, unlisted_size},
};

const VEIL: u32 = 0x1113_13c7;

/// Darkens the page behind a dialog. The title bar stays free, so that the desktop can be restored
/// and the window closed.
pub fn veil(dialog: impl IntoElement, window: &Window) -> Div {
    div()
        .absolute()
        .top(title_bar::HEIGHT)
        .bottom_0()
        .left_0()
        .right_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .p(px(16.))
        .bg(rgba(VEIL))
        .rounded_b(title_bar::corner(window))
        .child(dialog)
}

pub fn frame(name: impl Into<SharedString>, focus: &FocusHandle) -> Stateful<Div> {
    div()
        .debug_selector(|| "dialog".into())
        .id("dialog")
        .role(Role::Dialog)
        .aria_label(name)
        .track_focus(focus)
        .tab_index(0)
        .tab_stop(false)
        .relative()
        .w(px(500.))
        .max_w_full()
        .max_h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(rgb(PANEL))
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(8.))
        .shadow(vec![
            BoxShadow::new(px(0.), px(18.), hsla(0., 0., 0., 0.5)).blur_radius(px(50.)),
        ])
}

/// A question, or something to read, that is open above the page.
pub struct Question {
    pub about: About,
    pub frame: FocusHandle,
    /// The answer that has the focus at first.
    first: FocusHandle,
    /// An answer was given and is being carried out.
    pub waiting: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum About {
    Preview(Uuid),
    /// Whether to use [`Shell::proposed`].
    UnlistedSize,
    Test,
    Removal(Uuid),
    OtherMonitors,
    PersistentSwitch,
    ManualRepair,
    Stretching,
    Licences,
}

/// Settings that someone chose for a game, and still has to agree to.
#[derive(Clone)]
pub struct Proposed {
    pub game: Uuid,
    pub preset: String,
    pub display_id: String,
    pub settings: DisplaySettings,
    /// The sizes are chosen one by one.
    pub custom: bool,
}

impl Question {
    pub fn new(about: About, window: &mut Window, cx: &mut App) -> Self {
        let first = cx.focus_handle();
        window.focus(&first, cx);
        Self {
            about,
            frame: cx.focus_handle(),
            first,
            waiting: false,
        }
    }

    /// The first answer, which has the focus when the question appears.
    fn first(&self, answer: Stateful<Div>, usable: bool) -> Stateful<Div> {
        answer.track_focus(&self.first.clone().tab_stop(usable))
    }
}

impl Shell {
    pub(super) fn question(&self, question: &Question, cx: &Context<Self>) -> AnyElement {
        match question.about {
            About::Preview(id) => preview(question, id, self.model.read(cx), cx).into_any_element(),
            About::UnlistedSize => self.unlisted_size(question, cx).into_any_element(),
            About::Test => self.test_question(question, cx).into_any_element(),
            About::Removal(id) => self.removal(question, id, cx).into_any_element(),
            About::PersistentSwitch | About::ManualRepair => {
                persistent_question(question, cx).into_any_element()
            }
            About::OtherMonitors => other_monitors(question, cx).into_any_element(),
            About::Stretching => stretching(question, self.model.read(cx), cx).into_any_element(),
            About::Licences => licences(question, cx).into_any_element(),
        }
    }

    fn test_question(&self, question: &Question, cx: &Context<Self>) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let usable = !model.busy();
        let mut games = model.profiles().iter();
        let name = games
            .find(|game| model.locked(game.id))
            .map_or("this game", |game| &game.game.name);
        let text = model.status().and_then(test_question).unwrap_or_default();
        let text = div()
            .id("time-left")
            .role(Role::Timer)
            .aria_label(text.clone())
            .child(text);
        let back = primary("end-test", "Go back now").px(px(14.)).py(px(9.));
        let back = question.first(back, usable).press(
            usable,
            cx.listener(|shell, _, _, cx| shell.model.update(cx, Model::end_test)),
        );
        // A test always goes back. When that fails, the question must not cover the page for good.
        let failed = model.status().is_some_and(|status| status.restore_failed);
        let keep = failed.then(|| {
            answer("keep-test", "Keep it").press(
                usable,
                cx.listener(|shell, _, _, cx| shell.model.update(cx, Model::keep_test)),
            )
        });
        let answers = [Some(back), keep].into_iter().flatten();
        ask(
            question,
            format!("Testing {name}’s settings"),
            text,
            answers,
        )
        .role(Role::AlertDialog)
    }

    /// Warns before a game gets a size that may not work.
    fn unlisted_size(&self, question: &Question, cx: &Context<Self>) -> Stateful<Div> {
        let model = self.model.read(cx);
        let proposed = self.proposed.as_ref();
        let display = proposed.and_then(|proposed| {
            let mut displays = model.displays().iter();
            displays.find(|display| display.id == proposed.display_id)
        });
        let (Some(proposed), Some(display)) = (proposed, display) else {
            return ask(
                question,
                "This size can’t be used now",
                text!("The game’s monitor isn’t connected."),
                [close(question, cx)],
            );
        };
        let monitor = monitor_label(display, model.displays());
        let about = unlisted_size(&monitor, display.size_driver).into_iter();
        let about = about.enumerate();
        let about = about.map(|(index, line)| div().child(text!(id = ("unlisted", index), line)));
        let about = div().flex().flex_col().gap(px(8.)).children(about);
        let usable = !model.locked(proposed.game);
        let cancel = question.first(answer("cancel-size", "Cancel"), true).press(
            true,
            cx.listener(|shell, _, window, cx| shell.close_dialog(window, cx)),
        );
        let go_on = answer("use-size", "Continue").press(
            usable,
            cx.listener(|shell, _, window, cx| {
                shell.use_proposed(window, cx);
            }),
        );
        let test = primary("test-size", "Test for 15 seconds")
            .px(px(14.))
            .py(px(8.))
            .press(
                usable && model.can_test(),
                cx.listener(|shell, _, window, cx| {
                    if shell.use_proposed(window, cx) {
                        shell.model.update(cx, Model::test);
                    }
                }),
            );
        let title = format!("Use {}?", size(proposed.settings.game_resolution));
        ask(question, title, about, [cancel, go_on, test]).role(Role::AlertDialog)
    }

    /// Whether it was still for the chosen game, and is used now.
    fn use_proposed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.close_dialog(window, cx);
        let proposed = self.proposed.take();
        proposed.is_some_and(|proposed| self.accept(proposed, cx))
    }

    fn removal(
        &self,
        question: &Question,
        id: Uuid,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        const ABOUT: &str =
            "Stretched X stops switching your screen for it. The game itself stays installed.";
        let mut games = self.model.read(cx).profiles().iter();
        let game = games.find(|game| game.id == id);
        let name = game.map_or("this game", |game| &game.game.name);
        let usable = !question.waiting;
        let keep = question.first(answer("keep-game", "Keep"), usable).press(
            usable,
            cx.listener(|shell, _, window, cx| shell.close_dialog(window, cx)),
        );
        let remove = answer("confirm-removal", "Remove")
            .text_color(rgb(BAD))
            .border_color(rgb(BAD))
            .press(
                usable,
                cx.listener(move |shell, _, window, cx| shell.remove(id, window, cx)),
            );
        ask(
            question,
            format!("Remove {name}?"),
            text!(ABOUT),
            [keep, remove],
        )
        .role(Role::AlertDialog)
    }
}

fn persistent_question(question: &Question, cx: &Context<Shell>) -> Stateful<Div> {
    let repair = question.about == About::ManualRepair;
    let cancel = question
        .first(answer("cancel-switch", "Cancel"), true)
        .press(
            true,
            cx.listener(|shell, _, window, cx| shell.close_dialog(window, cx)),
        );
    let mut answers = vec![cancel];
    if repair {
        answers.push(answer("keep-desktop", "Keep current settings").press(
            true,
            cx.listener(|shell, _, window, cx| {
                shell.close_dialog(window, cx);
                shell.model.update(cx, Model::keep_desktop);
            }),
        ));
    }
    let (title, description, action) = if repair {
        (
            "Replace your current settings?",
            crate::words::MANUAL_REPAIR,
            "Restore saved settings",
        )
    } else {
        (
            "Switch my monitor for games?",
            crate::words::PERSISTENCE_WARNING,
            "Turn on switching",
        )
    };
    answers.push(
        primary("confirm-switch", action)
            .px(px(14.))
            .py(px(9.))
            .press(
                true,
                cx.listener(move |shell, _, window, cx| {
                    shell.close_dialog(window, cx);
                    if repair {
                        shell.model.update(cx, Model::replace_repaired_desktop);
                    } else {
                        shell.model.update(cx, |model, cx| {
                            model.change_settings(
                                |s| crate::settings::Switching::Persistent.set(s, true),
                                cx,
                            )
                        });
                    }
                }),
            ),
    );
    ask(
        question,
        title,
        text!(id = "persistent-warning", description),
        answers,
    )
    .role(Role::AlertDialog)
    .aria_description(description)
}

fn other_monitors(question: &Question, cx: &Context<Shell>) -> impl IntoElement + use<> {
    const ABOUT: &str = "Some saved settings are unavailable. Check that the same monitors are connected and still support those settings, then try again or keep your screen as it is.";
    let again = primary("restore-again", "Try again").px(px(14.)).py(px(9.));
    let again = question.first(again, true).press(
        true,
        cx.listener(|shell, _, _, cx| shell.model.update(cx, Model::restore)),
    );
    let keep = answer("keep-desktop", "Keep my screen as it is").press(
        true,
        cx.listener(|shell, _, _, cx| shell.model.update(cx, Model::keep_desktop)),
    );
    let title = "Stretched X can’t put your desktop back";
    ask(question, title, text!(ABOUT), [again, keep]).role(Role::AlertDialog)
}

/// How to turn on what stretching needs by hand.
fn stretching(question: &Question, model: &Model, cx: &Context<Shell>) -> impl IntoElement + use<> {
    const HELP: [&str; 3] = [
        "NVIDIA: open NVIDIA Control Panel, then “Adjust desktop size and position”. Choose “Full-screen” and perform scaling on the GPU.",
        "AMD: open AMD Software, then Settings and Display. Turn on GPU Scaling and choose “Full panel”.",
        "Other graphics cards have a similar display scaling setting.",
    ];
    let game = model.selected();
    let display = game.and_then(|game| target_display(game, model.displays(), false));
    let driver = display.and_then(|display| display.scaling_driver);
    let help = match driver {
        Some(GpuVendor::Nvidia) => &HELP[..1],
        Some(GpuVendor::Amd) => &HELP[1..2],
        None => &HELP[..],
    };
    let lines = help.iter().enumerate();
    let lines = lines.map(|(index, line)| div().child(text!(id = ("help", index), *line)));
    let lines = div().flex().flex_col().gap(px(8.)).children(lines);
    ask(
        question,
        "Turn on full-screen scaling",
        lines,
        [close(question, cx)],
    )
}

fn preview(question: &Question, id: Uuid, model: &Model, cx: &Context<Shell>) -> Stateful<Div> {
    let title = "What will change?";
    let selected = model.selected().filter(|game| game.id == id);
    let monitor = selected.and_then(|game| target_display(game, model.displays(), false));
    let (Some(game), Some(display), Some(status)) = (selected, monitor, model.status()) else {
        return ask(
            question,
            title,
            text!("This preview is no longer available. Check the game and monitor."),
            [close(question, cx)],
        );
    };
    let heading = format!(
        "{} · {} · {}",
        game.game.name,
        game.preset_name,
        crate::words::monitor_label(display, model.displays())
    );
    let row = |label: &'static str, current: String, requested: String| {
        div()
            .id(label)
            .flex()
            .flex_none()
            .gap(px(8.))
            .py(px(6.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(div().w(px(130.)).child(text!(label)))
            .child(div().flex_1().text_color(rgb(SOFT)).child(text!(current)))
            .child(div().flex_1().font_weight(STRONG).child(text!(requested)))
    };
    let rows = crate::words::preview_rows(game, display, &status.capabilities);
    let body = div()
        .flex()
        .flex_col()
        .flex_none()
        .child(div().mb(px(8.)).child(text!(heading)))
        .child(row("Setting", "Desktop".into(), "Requested".into()))
        .children(
            rows.into_iter()
                .map(|(label, before, after)| row(label, before, after)),
        )
        .child(
            div()
                .mt(px(10.))
                .text_color(rgb(SOFT))
                .child(text!("A dash means there’s no value to compare.")),
        );
    let test = primary("preview-test", "Test for 15 seconds")
        .px(px(14.))
        .py(px(8.))
        .press(
            model.can_test(),
            cx.listener(move |shell, _, window, cx| {
                let model = shell.model.read(cx);
                if model.can_test() && model.selected().is_some_and(|game| game.id == id) {
                    shell.close_dialog(window, cx);
                    shell.model.update(cx, Model::test);
                }
            }),
        );
    ask(question, title, body, [close(question, cx), test])
}

fn licences(question: &Question, cx: &Context<Shell>) -> impl IntoElement + use<> {
    const FILE: &str = include_str!("../../THIRD-PARTY-LICENCES.md");
    let paragraphs = FILE.split("\n\n").filter(|text| !text.trim().is_empty());
    let paragraphs = paragraphs.enumerate().map(|(index, text)| {
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        let text = lines.join(" ");
        let text = text.trim();
        let title = text.strip_prefix("# ");
        div()
            .when(title.is_some(), |part| part.font_weight(STRONG))
            .child(text!(
                id = ("licence", index),
                title.unwrap_or(text).to_owned()
            ))
    });
    // The first title is the dialog's own.
    let paragraphs = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .text_size(px(12.))
        .children(paragraphs.skip(1));
    ask(
        question,
        "Third-party licences",
        paragraphs,
        [close(question, cx)],
    )
}

fn close(question: &Question, cx: &Context<Shell>) -> Stateful<Div> {
    question.first(answer("close", "Close"), true).press(
        true,
        cx.listener(|shell, _, window, cx| shell.close_dialog(window, cx)),
    )
}

fn answer(id: &'static str, label: &'static str) -> Stateful<Div> {
    outlined(id, label).px(px(13.)).py(px(8.))
}

fn ask(
    question: &Question,
    name: impl Into<SharedString>,
    about: impl IntoElement,
    answers: impl IntoIterator<Item = Stateful<Div>>,
) -> Stateful<Div> {
    let name = name.into();
    frame(name.clone(), &question.frame)
        .child(
            div()
                .id("about")
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(11.))
                .px(px(18.))
                .pt(px(16.))
                .pb(px(16.))
                .child(title(name))
                .child(about),
        )
        .child(foot().justify_end().gap(px(8.)).children(answers))
}

pub fn title(text: impl Into<SharedString>) -> Stateful<Div> {
    heading(text).text_size(px(18.)).line_height(relative(1.28))
}

/// The buttons below, in line with each other whatever is above them.
pub fn foot() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .px(px(18.))
        .py(px(12.))
        .border_t_1()
        .border_color(rgb(LINE))
        .text_color(rgb(SOFT))
}

/// What went wrong last, to lie over the bottom of what someone looks at, so that nothing moves.
pub fn problem(model: &Entity<Model>, cx: &App) -> Option<Stateful<Div>> {
    let text = model.read(cx).problem()?.to_owned();
    let model = model.clone();
    let dismiss = button("dismiss-problem", "Dismiss")
        .size(px(18.))
        .flex_none()
        .justify_center()
        .rounded(px(3.))
        .hover(|style| style.bg(rgb(LINE)))
        .child(cross(SOFT))
        .press(true, move |_, _, cx| {
            model.update(cx, |model, cx| model.dismiss_problem(cx));
        });
    Some(
        strip("problem", rgb(BAD))
            .debug_selector(|| "problem".into())
            .role(Role::Alert)
            .aria_label(text.clone())
            .occlude()
            .absolute()
            .flex()
            .items_start()
            .gap(px(10.))
            .shadow_lg()
            .child(div().flex_1().min_w_0().child(text))
            .child(dismiss),
    )
}

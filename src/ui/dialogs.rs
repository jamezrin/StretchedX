//! What lies above the page and has to be answered or closed first.

use gpui::{
    AnyElement, App, BoxShadow, ClickEvent, Context, Div, Entity, FocusHandle, Role, SharedString,
    Stateful, Window, div, hsla, prelude::*, px, relative, rgb, rgba, text,
};
use uuid::Uuid;

use super::{
    controls::{Press, button, cross, heading, link, outlined, primary, strip, switch},
    model::Model,
    shell::Shell,
    theme::{BAD, INK, LINE, PANEL, SOFT, STRONG},
    title_bar,
};
use crate::{
    domain::{Display, GameProfile, GpuVendor},
    rules::choices::target_display,
    words::{test_question, vendor_name},
};

/// Where people with an AMD card say whether scaling works for them.
const AMD_REPORT: &str =
    "https://github.com/jamezrin/StretchedX/issues/new?template=amd-scaling.yml";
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
    Test,
    Removal(Uuid),
    OtherMonitors,
    Stretching,
    Licences,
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
            About::Test => self.test_question(question, cx).into_any_element(),
            About::Removal(id) => self.removal(question, id, cx).into_any_element(),
            About::OtherMonitors => other_monitors(question, cx).into_any_element(),
            About::Stretching => stretching(question, self.model.read(cx), cx).into_any_element(),
            About::Licences => licences(question, cx).into_any_element(),
        }
    }

    fn test_question(&self, question: &Question, cx: &Context<Self>) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let usable = !model.busy();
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
        let keep = answer("keep-test", "Keep it").press(
            usable,
            cx.listener(|shell, _, _, cx| shell.model.update(cx, Model::keep_test)),
        );
        ask(question, "Does this look right?", text, [back, keep]).role(Role::AlertDialog)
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

/// What to do about a saved desktop that belongs to other monitors.
fn other_monitors(question: &Question, cx: &Context<Shell>) -> impl IntoElement + use<> {
    const ABOUT: &str = "The desktop it saved doesn’t fit the monitors that are connected now. Connect the same ones as before and try again, or keep your screen as it is.";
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

/// How to turn on what stretching needs, and a switch where Stretched X can do it.
fn stretching(question: &Question, model: &Model, cx: &Context<Shell>) -> impl IntoElement + use<> {
    const HELP: [&str; 3] = [
        "NVIDIA: open NVIDIA Control Panel, then “Adjust desktop size and position”. Choose “Full-screen” and perform scaling on the GPU.",
        "AMD: open AMD Software, then Settings and Display. Turn on GPU Scaling and choose “Full panel”.",
        "Other graphics cards have a similar display scaling setting.",
    ];
    let game = model.selected();
    let display = game.and_then(|game| target_display(game, model.displays(), false));
    let driver = display.and_then(|display| Some((display, display.scaling_driver?)));
    let help = match driver {
        Some((_, GpuVendor::Nvidia)) => &HELP[..1],
        Some((_, GpuVendor::Amd)) => &HELP[1..2],
        None => &HELP[..],
    };
    let by_itself = game
        .zip(driver)
        .map(|(game, (display, vendor))| driver_switch(game, display, vendor, model, cx));
    let lines = help.iter().enumerate();
    let lines = lines.map(|(index, line)| div().child(text!(id = ("help", index), *line)));
    let lines = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .when_some(by_itself, |lines, by_itself| {
            let or = div().mt(px(6.)).font_weight(STRONG);
            lines
                .child(by_itself)
                .child(or.child(text!("Or turn it on yourself")))
        })
        .children(lines);
    ask(
        question,
        "Turn on full-screen scaling",
        lines,
        [close(question, cx)],
    )
}

/// Lets Stretched X change the driver's setting for a game.
fn driver_switch(
    game: &GameProfile,
    display: &Display,
    vendor: GpuVendor,
    model: &Model,
    cx: &Context<Shell>,
) -> impl IntoElement + use<> {
    const UNTRIED: &str = "This is experimental on AMD: we have no AMD card to try it on. If you have one, please help us and say whether it works.";
    let name = &game.game.name;
    let about = format!(
        "While {name}’s settings are on, Stretched X changes how your {} driver scales {}. It puts that back together with your desktop.",
        vendor_name(vendor),
        display.name
    );
    let on = game.display_settings.use_driver_scaling;
    let turn_on = switch("use-driver-scaling", format!("Turn it on for {name}"), on)
        .aria_description(about.clone())
        .press(
            !model.locked(game.id),
            cx.listener(|shell, _, _, cx| {
                shell.model.update(cx, |model, cx| {
                    model.edit(
                        |game| {
                            let settings = &mut game.display_settings;
                            settings.use_driver_scaling = !settings.use_driver_scaling;
                        },
                        cx,
                    );
                });
            }),
        );
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(8.))
        .child(turn_on)
        .child(div().text_color(rgb(SOFT)).child(text!(about)))
        .when(vendor == GpuVendor::Amd, |part| {
            part.child(div().child(text!(UNTRIED))).child(
                link("report-amd", "Tell us how it went", INK)
                    .press(true, |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        cx.open_url(AMD_REPORT)
                    }),
            )
        })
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

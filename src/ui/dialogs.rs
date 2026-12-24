//! What lies above the page and has to be answered or closed first.

use gpui::{
    App, BoxShadow, Div, Entity, FocusHandle, Role, SharedString, Stateful, Window, div, hsla,
    prelude::*, px, relative, rgb, rgba,
};

use super::{
    controls::{Press, button, cross, heading, strip},
    model::Model,
    theme::{BAD, LINE, PANEL, SOFT},
    title_bar,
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

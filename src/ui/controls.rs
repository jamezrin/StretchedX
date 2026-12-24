//! What the window is made of: buttons, lists and small drawings.
//!
//! Every control has a name and a role for screen readers, can be reached with Tab, and shows when
//! it has the focus.

use gpui::{
    App, BoxShadow, ClickEvent, Div, ElementId, FocusHandle, PathBuilder, Pixels, Role,
    SharedString, Stateful, Window, canvas, div, hsla, point, prelude::*, px, relative, rgb,
};

use super::theme::{INK, LINE, RAISE, SIGNAL, SIGNAL_INK, STRONG};

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let id = id.into();
    div()
        .debug_selector(|| id.to_string())
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex()
        .items_center()
        .occlude()
        .tab_index(0)
        .focus_visible(|style| {
            let ring = BoxShadow::new(px(0.), px(0.), rgb(SIGNAL).into());
            style.shadow(vec![ring.spread_radius(px(2.))])
        })
}

pub trait Press: Sized {
    /// Runs `act` on a click, on Enter and Space, and for screen readers. A control that cannot be
    /// used now is dimmed and passed over by Tab.
    fn press(
        self,
        usable: bool,
        act: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self;
}

impl Press for Stateful<Div> {
    fn press(
        self,
        usable: bool,
        act: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        if usable {
            self.cursor_pointer().on_click(act)
        } else {
            self.opacity(0.5).tab_stop(false)
        }
    }
}

/// The one thing a page wants most.
pub fn primary(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    button(id, label.clone())
        .rounded(px(5.))
        .bg(rgb(SIGNAL))
        .text_color(rgb(SIGNAL_INK))
        .font_weight(STRONG)
        .child(label)
}

pub fn heading(text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    div()
        .id("heading")
        .role(Role::Heading)
        .aria_label(text.clone())
        .text_size(px(24.))
        .line_height(relative(1.1))
        .font_weight(STRONG)
        .child(text)
}

/// A raised list of things to choose from. Arrow keys move in it, and Escape closes it.
pub fn menu_list(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    focus: &FocusHandle,
    width: Pixels,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Menu)
        .aria_label(label)
        .track_focus(focus)
        .tab_index(0)
        .tab_stop(false)
        .occlude()
        .w(width)
        .p(px(5.))
        .bg(rgb(RAISE))
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(7.))
        .shadow(vec![
            BoxShadow::new(px(0.), px(10.), hsla(0., 0., 0., 0.45)).blur_radius(px(28.)),
        ])
}

/// Moves the focus to the next or previous control inside `within`, and round at its ends.
pub fn move_focus(within: &FocusHandle, forward: bool, window: &mut Window, cx: &mut App) {
    let inside = |window: &Window, cx: &App| {
        within.contains_focused(window, cx) && !within.is_focused(window)
    };
    if forward {
        window.focus_next(cx);
    } else {
        window.focus_prev(cx);
    }
    if inside(window, cx) {
        return;
    }
    window.focus(within, cx);
    window.focus_next(cx);
    if forward {
        return;
    }
    let first = window.focused(cx);
    while inside(window, cx) {
        let last = window.focused(cx);
        window.focus_next(cx);
        if !inside(window, cx) || window.focused(cx) == first {
            if let Some(last) = last {
                window.focus(&last, cx);
            }
            return;
        }
    }
}

/// Points to connect, for each line of a drawing.
pub type Lines = &'static [&'static [(f32, f32)]];

/// Lines on a grid of the given size.
pub fn drawing(size: (f32, f32), colour: u32, stroke: f32, lines: Lines) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |area, (), window, _| {
            for line in lines {
                let mut path = PathBuilder::stroke(px(stroke));
                for (index, (x, y)) in line.iter().enumerate() {
                    let to = area.origin + point(px(*x), px(*y));
                    if index == 0 {
                        path.move_to(to);
                    } else {
                        path.line_to(to);
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(colour));
                }
            }
        },
    )
    .w(px(size.0))
    .h(px(size.1))
    .flex_none()
}

pub fn chevron(colour: u32) -> impl IntoElement {
    drawing(
        (9., 6.),
        colour,
        1.4,
        &[&[(0.7, 0.7), (4.5, 4.5), (8.3, 0.7)]],
    )
}

pub fn cross(colour: u32) -> impl IntoElement {
    drawing(
        (8., 8.),
        colour,
        1.2,
        &[&[(0.8, 0.8), (7.2, 7.2)], &[(7.2, 0.8), (0.8, 7.2)]],
    )
}

/// A message with a coloured edge.
pub fn strip(id: impl Into<ElementId>, colour: gpui::Rgba) -> Stateful<Div> {
    div()
        .id(id)
        .border_l(px(3.))
        .border_color(colour)
        .bg(rgb(RAISE))
        .rounded_r(px(5.))
        .px(px(12.))
        .py(px(8.))
        .text_color(rgb(INK))
}

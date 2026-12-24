//! What the window is made of: buttons, lists and small drawings.
//!
//! Every control has a name and a role for screen readers, can be reached with Tab, and shows when
//! it has the focus.

use std::rc::Rc;

use gpui::{
    App, Bounds, BoxShadow, ClickEvent, Context, Div, ElementId, FocusHandle, KeyDownEvent,
    MouseButton, PathBuilder, Pixels, Role, ScrollHandle, SharedString, Stateful, Window, actions,
    anchored, canvas, deferred, div, fill, hsla, point, prelude::*, px, relative, rgb, size,
};

use super::theme::{EDGE, INK, LINE, RAISE, SIGNAL, SIGNAL_INK, STRONG};

actions!(
    controls,
    [
        /// Closes what is open on top.
        Dismiss,
        NextControl,
        PreviousControl,
        NextItem,
        PreviousItem
    ]
);

/// Where the arrow keys move from one control to the next.
pub const LIST: &str = "List";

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

/// A raised list of controls. The arrow keys move in it.
pub fn menu_list(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    focus: &FocusHandle,
    width: Pixels,
) -> Stateful<Div> {
    let [forward, back] = [focus.clone(), focus.clone()];
    raised(width)
        .id(id)
        .role(Role::Menu)
        .aria_label(label)
        .key_context(LIST)
        .track_focus(focus)
        .tab_index(0)
        .tab_stop(false)
        .on_action(move |_: &NextItem, window, cx| move_focus(&forward, true, window, cx))
        .on_action(move |_: &PreviousItem, window, cx| move_focus(&back, false, window, cx))
}

/// Something that lies above the page.
fn raised(width: Pixels) -> Div {
    div()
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

/// Covers the window behind something open, so that a press beside it only closes it.
pub fn backdrop(close: impl Fn(&mut Window, &mut App) + 'static) -> Div {
    div()
        .absolute()
        .size_full()
        .occlude()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| close(window, cx))
}

/// Shows how far something is scrolled. Belongs on top of what scrolls, in the same parent.
pub fn scroll_mark(scroll: &ScrollHandle) -> impl IntoElement + use<> {
    let scroll = scroll.clone();
    canvas(
        |_, _, _| (),
        move |area, (), window, _| {
            let (shown, hidden) = (area.size.height, scroll.max_offset().y);
            if hidden <= px(0.) {
                return;
            }
            let length = (shown * (shown / (shown + hidden))).max(px(24.));
            let top = (shown - length) * (-scroll.offset().y / hidden).clamp(0., 1.);
            let mark = Bounds::new(area.origin + point(px(0.), top), size(px(4.), length));
            window.paint_quad(fill(mark, rgb(EDGE)).corner_radii(px(2.)));
        },
    )
    .absolute()
    .top(px(3.))
    .bottom(px(3.))
    .right(px(3.))
    .w(px(4.))
}

type Choose = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

/// A button that shows what is chosen, and opens a list to choose from.
#[derive(IntoElement)]
pub struct Select {
    id: &'static str,
    label: SharedString,
    options: Vec<SharedString>,
    chosen: usize,
    width: Pixels,
    usable: bool,
    choose: Choose,
}

pub fn select(
    id: &'static str,
    label: impl Into<SharedString>,
    options: Vec<SharedString>,
    chosen: usize,
    width: Pixels,
    usable: bool,
    choose: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> Select {
    Select {
        id,
        label: label.into(),
        options,
        chosen,
        width,
        usable,
        choose: Rc::new(choose),
    }
}

/// What a select remembers from one picture to the next.
struct SelectState {
    open: bool,
    /// The option that Enter would choose.
    at: usize,
    list: FocusHandle,
    button: FocusHandle,
    scroll: ScrollHandle,
}

impl SelectState {
    fn open(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        window.focus(&self.list, cx);
        self.go(at, cx);
    }

    fn go(&mut self, at: usize, cx: &mut Context<Self>) {
        self.at = at;
        self.scroll.scroll_to_item(at);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        window.focus(&self.button, cx);
        cx.notify();
    }
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            label,
            options,
            chosen,
            width,
            usable,
            choose,
        } = self;
        let state = window.use_keyed_state(id, cx, |_, cx| SelectState {
            open: false,
            at: chosen,
            list: cx.focus_handle(),
            button: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        });
        let open = usable && state.read(cx).open;
        let shown = options.get(chosen).cloned().unwrap_or_default();
        let [on_press, on_arrow] = [state.clone(), state.clone()];
        let button = button(id, label.clone())
            .role(Role::ComboBox)
            .aria_value(shown.clone())
            .aria_expanded(open)
            .track_focus(&state.read(cx).button)
            .w(width)
            .justify_between()
            .gap(px(8.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(5.))
            .border_1()
            .border_color(rgb(EDGE))
            .child(div().min_w_0().truncate().child(shown))
            .child(chevron(INK))
            .press(usable, move |_, window, cx| {
                on_press.update(cx, |state, cx| state.open(chosen, window, cx));
            })
            .when(usable, |button| {
                button.on_key_down(move |event, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "down" | "up") {
                        on_arrow.update(cx, |state, cx| state.open(chosen, window, cx));
                        cx.stop_propagation();
                    }
                })
            });
        div()
            .relative()
            .flex_none()
            .child(button)
            .when(open, |select| {
                let close = state.clone();
                let window_size = window.viewport_size();
                select
                    .child(deferred(
                        anchored().position(point(px(0.), px(0.))).child(
                            backdrop(move |window, cx| {
                                close.update(cx, |state, cx| state.close(window, cx));
                            })
                            .relative()
                            .size(window_size.width)
                            .h(window_size.height),
                        ),
                    ))
                    .child(
                        div().absolute().top(px(36.)).left_0().child(
                            deferred(anchored().snap_to_window_with_margin(px(8.)).child(
                                select_list(
                                    id, label, &options, chosen, width, &state, choose, window, cx,
                                ),
                            ))
                            .with_priority(1),
                        ),
                    )
            })
    }
}

#[expect(clippy::too_many_arguments, reason = "only a part of Select")]
fn select_list(
    id: &'static str,
    label: SharedString,
    options: &[SharedString],
    chosen: usize,
    width: Pixels,
    state: &gpui::Entity<SelectState>,
    choose: Choose,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let SelectState {
        at, list, scroll, ..
    } = state.read(cx);
    let (at, last) = (*at, options.len().saturating_sub(1));
    let pick = {
        let state = state.clone();
        Rc::new(move |index: usize, window: &mut Window, cx: &mut App| {
            state.update(cx, |state, cx| state.close(window, cx));
            choose(&index, window, cx);
        })
    };
    let rows = options.iter().enumerate().map(|(index, option)| {
        let (pick, pointed) = (pick.clone(), state.clone());
        div()
            .debug_selector(|| format!("{id}-{index}"))
            .id((id, index))
            .role(Role::ListBoxOption)
            .aria_label(option.clone())
            .aria_selected(index == chosen)
            .flex_none()
            .px(px(9.))
            .py(px(6.))
            .rounded(px(4.))
            .cursor_pointer()
            .when(index == at, |row| {
                row.aria_active_descendant().bg(rgb(LINE))
            })
            .when(index == chosen, |row| row.font_weight(STRONG))
            .child(option.clone())
            .on_mouse_move(move |_, _, cx| {
                pointed.update(cx, |state, cx| {
                    if state.at != index {
                        state.at = index;
                        cx.notify();
                    }
                });
            })
            .on_click(move |_, window, cx| pick(index, window, cx))
    });
    let [on_key, on_escape, on_tab] = [state.clone(), state.clone(), state.clone()];
    let pick_at = pick.clone();
    let height = px(320.).min(window.viewport_size().height - px(56.));
    raised(width.max(px(140.)))
        .debug_selector(|| format!("{id}-list"))
        .relative()
        .child(
            div()
                .id(SharedString::from(format!("{id}-list")))
                .role(Role::ListBox)
                .aria_label(label)
                .track_focus(list)
                .tab_index(0)
                .tab_stop(false)
                .flex()
                .flex_col()
                .max_h(height)
                .overflow_y_scroll()
                .track_scroll(scroll)
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let to = match event.keystroke.key.as_str() {
                        "down" => (at + 1).min(last),
                        "up" => at.saturating_sub(1),
                        "home" => 0,
                        "end" => last,
                        "enter" | "space" => return pick_at(at, window, cx),
                        _ => return,
                    };
                    on_key.update(cx, |state, cx| state.go(to, cx));
                    cx.stop_propagation();
                })
                .on_action(move |_: &Dismiss, window, cx| {
                    on_escape.update(cx, |state, cx| state.close(window, cx));
                })
                .on_action(move |_: &NextControl, window, cx| {
                    on_tab.update(cx, |state, cx| state.close(window, cx));
                    window.focus_next(cx);
                })
                .children(rows),
        )
        .child(scroll_mark(scroll))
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

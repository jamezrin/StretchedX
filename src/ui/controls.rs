//! What the window is made of: buttons, lists and small drawings.
//!
//! Every control has a name and a role for screen readers, can be reached with Tab, and shows when
//! it has the focus.

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, BoxShadow, ClickEvent, Context, DispatchPhase, Div, ElementId,
    FocusHandle, Font, FontWeight, HitboxBehavior, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Role, ScrollHandle, SharedString, Stateful,
    TextRun, Window, actions, anchored, canvas, deferred, div, fill, font, hsla, point, prelude::*,
    px, relative, rgb, size,
};

use unicode_segmentation::UnicodeSegmentation as _;

use super::theme::{
    EDGE, FONT, INK, LINE, ON_INK, PANEL, RAISE, SIGNAL, SIGNAL_INK, SOFT, STRONG, TEXT_SIZE,
};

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
        // The wheel still has to reach the list a control is in.
        .block_mouse_except_scroll()
        .tab_index(0)
        .focus_visible(|style| style.shadow(focus_ring()))
}

/// For a button in the title bar. Windows asks what is under the pointer before it sends a press, and
/// counts everything the wheel can reach. Without this it finds the bar itself and moves the window.
pub fn in_title_bar(button: Stateful<Div>) -> Stateful<Div> {
    button.occlude()
}

fn ring(colour: u32, width: f32) -> BoxShadow {
    BoxShadow::new(px(0.), px(0.), rgb(colour).into()).spread_radius(px(width))
}

/// A shadow is drawn behind the whole control. Many have no surface of their own, so the inside is
/// covered again, or their text would be on the ring's colour.
fn focus_ring() -> Vec<BoxShadow> {
    vec![ring(SIGNAL, 2.), ring(PANEL, 0.)]
}

/// Around something in the ring's own colour, which needs a gap to be seen.
fn wide_focus_ring() -> Vec<BoxShadow> {
    vec![ring(SIGNAL, 4.), ring(PANEL, 2.)]
}

/// A button as wide as the list it is in, which would cut off a ring around it.
pub fn row(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    button(id, label)
        .w_full()
        .rounded(px(5.))
        .focus_visible(|style| {
            let mut ring = ring(SIGNAL, 2.);
            ring.inset = true;
            style.shadow(vec![ring])
        })
}

/// A button that does something less important.
pub fn outlined(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    button(id, label.clone())
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(EDGE))
        .text_color(rgb(INK))
        .hover(|style| style.bg(rgb(RAISE)))
        .child(label)
}

/// A button that looks like a part of the text.
pub fn link(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    colour: u32,
) -> Stateful<Div> {
    let label = label.into();
    button(id, label.clone())
        .flex_none()
        .rounded(px(2.))
        .text_color(rgb(colour))
        .underline()
        .child(label)
}

/// One of a few choices next to each other. It is always as wide as when it is chosen and bold, so
/// that the others stay where they are.
pub fn segment(
    group: &str,
    label: &'static str,
    chosen: bool,
    usable: bool,
    window: &Window,
) -> Stateful<Div> {
    let id = SharedString::from(format!("{group}-{label}"));
    button(id, label)
        .aria_toggled(chosen.into())
        .w(bold_width(label, window) + px(24.))
        .justify_center()
        .py(px(6.))
        .rounded(px(5.))
        .border_1()
        .map(|segment| {
            if chosen {
                segment
                    .bg(rgb(INK))
                    .border_color(rgb(INK))
                    .text_color(rgb(ON_INK))
                    .font_weight(STRONG)
            } else {
                segment
                    .bg(rgb(RAISE))
                    .border_color(rgb(RAISE))
                    .when(usable, |segment| {
                        segment.hover(|style| style.border_color(rgb(EDGE)))
                    })
            }
        })
        .child(label)
}

fn bold_width(text: &'static str, window: &Window) -> Pixels {
    let run = TextRun {
        len: text.len(),
        font: Font {
            weight: STRONG,
            ..font(FONT)
        },
        color: rgb(INK).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text.into(), TEXT_SIZE, &[run], None);
    line.width().ceil()
}

/// Something that is on or off. The text belongs to it.
pub fn switch(id: &'static str, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let label = label.into();
    let (ground, knob, left) = if on {
        (SIGNAL, SIGNAL_INK, px(19.))
    } else {
        (EDGE, 0xffffff, px(3.))
    };
    button(id, label.clone())
        .role(Role::Switch)
        .aria_toggled(on.into())
        .gap(px(10.))
        .rounded(px(11.))
        .child(
            div()
                .relative()
                .flex_none()
                .w(px(38.))
                .h(px(22.))
                .rounded_full()
                .bg(rgb(ground))
                .child(
                    div()
                        .absolute()
                        .top(px(3.))
                        .left(left)
                        .size(px(16.))
                        .rounded_full()
                        .bg(rgb(knob)),
                ),
        )
        .child(div().min_w_0().child(label))
}

/// The picture of a game, or the tile that stands for it.
pub const TILE: Pixels = px(28.);
pub const TILE_CORNER: Pixels = px(4.);

/// The first letter of a name on a tile, which stands for a picture.
pub fn tile(name: &str, colour: gpui::Rgba) -> Div {
    let first = name.trim().graphemes(true).next().unwrap_or("?");
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(TILE)
        .rounded(TILE_CORNER)
        .bg(colour)
        .text_color(rgb(0xffffff))
        .font_weight(FontWeight::BOLD)
        .child(first.to_uppercase())
}

/// Things below each other that scroll when there are too many. It moves to the one that gets the
/// focus from the keyboard. `style` is for what scrolls.
pub fn scroll_area(
    id: &'static str,
    scroll: &ScrollHandle,
    parts: Vec<AnyElement>,
    window: &mut Window,
    cx: &mut App,
    style: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> Div {
    #[derive(Default)]
    struct Seen {
        parts: Vec<FocusHandle>,
        focus: Option<FocusHandle>,
    }
    let seen = window.use_keyed_state(id, cx, |_, _| Seen::default());
    let focused = window.focused(cx);
    let handles = seen.update(cx, |seen, cx| {
        while seen.parts.len() < parts.len() {
            seen.parts.push(cx.focus_handle());
        }
        if seen.focus != focused {
            let part = seen
                .parts
                .iter()
                .position(|part| part.contains_focused(window, cx));
            if let Some(part) = part
                && window.last_input_was_keyboard()
            {
                scroll.scroll_to_item(part);
            }
            seen.focus = focused;
        }
        seen.parts.clone()
    });
    let parts = parts.into_iter().zip(handles);
    let area = div()
        .id(id)
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .children(parts.map(|(part, focus)| {
            div()
                .flex_none()
                .track_focus(&focus.tab_stop(false))
                .child(part)
        }));
    div()
        .relative()
        .min_h_0()
        .flex()
        .flex_col()
        .child(style(area))
        .child(scroll_bar(id, scroll, window, cx))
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
        .focus_visible(|style| style.shadow(wide_focus_ring()))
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
        .on_any_mouse_down(move |_, window, cx| close(window, cx))
}

/// Shows how far something is scrolled, and scrolls it when dragged or pressed. Belongs on top of
/// what scrolls, in the same parent. `id` is that of what scrolls.
fn scroll_bar(
    id: &'static str,
    scroll: &ScrollHandle,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    /// How far below the top of the mark it is held, while it is dragged.
    #[derive(Default)]
    struct Held(Rc<Cell<Option<Pixels>>>);
    let held = window.use_keyed_state(id, cx, |_, _| Held::default());
    let held = held.read(cx).0.clone();
    let [scroll, measured] = [scroll.clone(), scroll.clone()];
    let bar = canvas(
        move |area, window, _| {
            (measured.max_offset().y > px(0.))
                .then(|| window.insert_hitbox(area, HitboxBehavior::BlockMouseExceptScroll))
        },
        move |area, hitbox, window, _| {
            let Some(hitbox) = hitbox else {
                held.set(None);
                return;
            };
            let (shown, hidden) = (area.size.height, scroll.max_offset().y);
            let length = (shown * (shown / (shown + hidden))).max(px(24.)).min(shown);
            let room = shown - length;
            let top = area.top() + room * (-scroll.offset().y / hidden).clamp(0., 1.);
            // The mark is thinner than what can be grabbed.
            let mark = Bounds::new(point(area.right() - px(7.), top), size(px(4.), length));
            window.paint_quad(fill(mark, rgb(EDGE)).corner_radii(px(2.)));

            let view = window.current_view();
            let drag = move |to: Pixels, cx: &mut App| {
                if room > px(0.) {
                    let part = ((to - area.top()) / room).clamp(0., 1.);
                    scroll.set_offset(point(scroll.offset().x, -hidden * part));
                    cx.notify(view);
                }
            };
            window.on_mouse_event({
                let (held, drag) = (held.clone(), drag.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble
                        || event.button != MouseButton::Left
                        || !hitbox.is_hovered(window)
                    {
                        return;
                    }
                    let y = event.position.y;
                    // Beside the mark, its middle comes to the pointer.
                    let on_mark = top <= y && y <= top + length;
                    let hold = if on_mark { y - top } else { length / 2. };
                    held.set(Some(hold));
                    drag(y - hold, cx);
                    // The focus stays where it is.
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });
            window.on_mouse_event({
                let held = held.clone();
                move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let Some(hold) = held.get() else { return };
                    if event.pressed_button == Some(MouseButton::Left) {
                        drag(event.position.y - hold, cx);
                        cx.stop_propagation();
                    } else {
                        // It was let go where the window could not see it.
                        held.set(None);
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, _| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    held.set(None);
                }
            });
        },
    )
    .size_full();
    div()
        .debug_selector(|| format!("{id}-scroll-bar"))
        .absolute()
        .top(px(3.))
        .bottom(px(3.))
        .right_0()
        .w(px(10.))
        .child(bar)
}

type Choose = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

/// A button that shows what is chosen, and opens a list to choose from.
#[derive(IntoElement)]
pub struct Select {
    keys: Vec<String>,
    id: &'static str,
    label: SharedString,
    options: Vec<SharedString>,
    chosen: Option<usize>,
    /// What the button says instead while nothing is chosen.
    ask: &'static str,
    /// What the choice is for, on the button itself.
    prefix: Option<&'static str>,
    width: Pixels,
    usable: bool,
    choose: Choose,
}

pub fn select(
    id: &'static str,
    label: impl Into<SharedString>,
    options: Vec<SharedString>,
    chosen: impl Into<Option<usize>>,
    width: Pixels,
    usable: bool,
    choose: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> Select {
    Select {
        keys: Vec::new(),
        id,
        label: label.into(),
        options,
        chosen: chosen.into(),
        ask: "",
        prefix: None,
        width,
        usable,
        choose: Rc::new(choose),
    }
}

impl Select {
    /// Close an open list when the choices or the preset being edited change.
    pub fn keys(mut self, keys: Vec<String>) -> Self {
        self.keys = keys;
        self
    }

    pub fn ask(mut self, text: &'static str) -> Self {
        self.ask = text;
        self
    }

    pub fn prefix(mut self, text: &'static str) -> Self {
        self.prefix = Some(text);
        self
    }
}

/// What a select remembers from one picture to the next.
struct SelectState {
    keys: Vec<String>,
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
            keys,
            id,
            label,
            options,
            chosen,
            ask,
            prefix,
            width,
            usable,
            choose,
        } = self;
        let first = chosen.unwrap_or(0);
        let state = window.use_keyed_state(id, cx, |_, cx| SelectState {
            keys: Vec::new(),
            open: false,
            at: first,
            list: cx.focus_handle(),
            button: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        });
        if state.read(cx).keys != keys {
            state.update(cx, |state, cx| {
                state.keys = keys;
                if state.open {
                    state.close(window, cx);
                }
            });
        }
        let open = usable && state.read(cx).open;
        let shown = chosen.and_then(|index| options.get(index).cloned());
        let shown = shown.unwrap_or_else(|| ask.into());
        let [on_press, on_arrow] = [state.clone(), state.clone()];
        let button = button(id, label.clone())
            .role(Role::ComboBox)
            .aria_value(shown.clone())
            .aria_expanded(open)
            .track_focus(&state.read(cx).button.clone().tab_stop(usable))
            .w(width)
            .justify_between()
            .gap(px(8.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(5.))
            .border_1()
            .border_color(rgb(EDGE))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .gap(px(5.))
                    .children(prefix.map(|text| div().text_color(rgb(SOFT)).child(text)))
                    .child(div().min_w_0().truncate().child(shown)),
            )
            .child(chevron(INK))
            .press(usable, move |_, window, cx| {
                on_press.update(cx, |state, cx| state.open(first, window, cx));
            })
            .when(usable, |button| {
                button.on_key_down(move |event, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "down" | "up") {
                        on_arrow.update(cx, |state, cx| state.open(first, window, cx));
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
    chosen: Option<usize>,
    width: Pixels,
    state: &gpui::Entity<SelectState>,
    choose: Choose,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let (at, list, scroll) = {
        let state = state.read(cx);
        (state.at, state.list.clone(), state.scroll.clone())
    };
    let bar = scroll_bar(id, &scroll, window, cx);
    let last = options.len().saturating_sub(1);
    // A monitor can go while its list is open.
    let at = at.min(last);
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
            .aria_selected(Some(index) == chosen)
            .flex_none()
            .px(px(9.))
            .py(px(6.))
            .rounded(px(4.))
            .cursor_pointer()
            .when(index == at, |row| {
                row.aria_active_descendant().bg(rgb(LINE))
            })
            .when(Some(index) == chosen, |row| row.font_weight(STRONG))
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
                .track_focus(&list)
                .tab_index(0)
                .tab_stop(false)
                .flex()
                .flex_col()
                .max_h(height)
                .overflow_y_scroll()
                .track_scroll(&scroll)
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
                    cx.propagate();
                })
                .children(rows),
        )
        .child(bar)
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

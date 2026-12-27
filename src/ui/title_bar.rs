//! What the system would draw otherwise: the title bar, the window's buttons and its edges.

use gpui::{
    BoxShadow, Context, CursorStyle, Decorations, DispatchPhase, Div, FontWeight, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ResizeEdge, Role, Window,
    WindowControlArea, canvas, div, hsla, prelude::*, px, rgb,
};

use super::{
    controls::{Lines, Press, button, chevron, drawing, in_title_bar, primary},
    model::Command,
    shell::{Menu, Shell},
    theme::{self, INK, LINE, RAIL, RAISE, SOFT, STRONG},
};
use crate::words::{RestoreAction, Tone, restore_action, status_line};

const LINUX: bool = cfg!(target_os = "linux");
pub const HEIGHT: Pixels = px(40.);
/// Room for the window's shadow and for the edges to resize by, on Linux.
pub const SHADOW: Pixels = px(10.);
/// As wide as the list of games below it.
pub const RAIL_WIDTH: Pixels = px(174.);

/// The pictures on the window's buttons.
const LOWER: Lines = &[&[(0., 5.5), (10., 5.5)]];
const LARGER: Lines = &[&[(0.5, 0.5), (9.5, 0.5), (9.5, 9.5), (0.5, 9.5), (0.5, 0.5)]];
const SMALLER: Lines = &[
    &[(0.5, 2.5), (7.5, 2.5), (7.5, 9.5), (0.5, 9.5), (0.5, 2.5)],
    &[(2.5, 2.5), (2.5, 0.5), (9.5, 0.5), (9.5, 7.5), (7.5, 7.5)],
];
const CROSS: Lines = &[&[(0.5, 0.5), (9.5, 9.5)], &[(9.5, 0.5), (0.5, 9.5)]];

pub fn restore_label(action: RestoreAction) -> &'static str {
    match action {
        RestoreAction::Restore => "Restore desktop",
        RestoreAction::StartWatchingAgain => "Start watching again",
    }
}

impl Shell {
    pub(super) fn title_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let status = model.status();
        let line = status
            .and_then(|status| status_line(status, model.profiles(), model.running()))
            .map(|line| {
                div()
                    .id("status")
                    .debug_selector(|| "status".into())
                    .role(Role::Status)
                    .aria_label(line.text.clone())
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .map(|text| match line.tone {
                        Tone::Quiet => text.text_color(rgb(SOFT)),
                        Tone::Live | Tone::Bad => text.font_weight(STRONG),
                    })
                    .child(
                        div()
                            .size(px(8.))
                            .flex_none()
                            .rounded_full()
                            .bg(theme::tone(line.tone)),
                    )
                    .child(
                        div()
                            .debug_selector(|| "status-text".into())
                            .min_w_0()
                            .truncate()
                            .child(line.text),
                    )
            });
        let restore = status.and_then(restore_action).map(|action| {
            in_title_bar(primary("restore", restore_label(action)))
                .flex_none()
                .h(px(28.))
                .mx(px(8.))
                .px(px(11.))
                .press(
                    true,
                    cx.listener(|shell, _, window, cx| shell.restore(window, cx)),
                )
        });
        let name = in_title_bar(button("app-menu", "Stretched X"))
            .aria_expanded(self.menu == Some(Menu::App))
            .gap(px(7.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(5.))
            .text_size(px(14.))
            .font_weight(FontWeight::BOLD)
            .hover(|style| style.bg(rgb(RAISE)))
            .when(self.menu == Some(Menu::App), |name| name.bg(rgb(RAISE)))
            .child("Stretched X")
            .child(chevron(SOFT))
            .press(
                true,
                cx.listener(|shell, _, window, cx| shell.open_menu(Menu::App, window, cx)),
            );

        div()
            .id("title-bar")
            .flex()
            .flex_none()
            .h(HEIGHT)
            .w_full()
            .window_control_area(WindowControlArea::Drag)
            // Windows moves and zooms the window itself.
            .when(LINUX, |bar| {
                bar.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|shell, press: &MouseDownEvent, window, _| {
                        // A control in the title bar took the press.
                        if window.default_prevented() {
                            return;
                        }
                        shell.moving = press.click_count == 1;
                        if press.click_count == 2 {
                            window.zoom_window();
                        }
                    }),
                )
                .on_mouse_down(MouseButton::Right, |press, window, _| {
                    window.show_window_menu(press.position);
                })
            })
            .child(
                div()
                    .w(RAIL_WIDTH)
                    .h_full()
                    .flex()
                    .flex_none()
                    .items_center()
                    .px(px(8.))
                    .bg(rgb(RAIL))
                    .rounded_tl(corner(window))
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .pl(px(20.))
                            .pr(px(8.))
                            .children(line),
                    )
                    .children(restore)
                    .child(self.window_buttons(window, cx)),
            )
    }

    fn window_buttons(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (size_label, size_lines) = if window.is_maximized() {
            ("Restore size", SMALLER)
        } else {
            ("Maximise", LARGER)
        };
        let buttons = [
            ("minimise", "Minimise", WindowControlArea::Min, LOWER),
            ("maximise", size_label, WindowControlArea::Max, size_lines),
            ("close", "Close", WindowControlArea::Close, CROSS),
        ];
        let buttons = buttons.map(|(id, label, area, lines)| {
            let press = cx.listener(move |shell, (), window: &mut Window, cx| match area {
                WindowControlArea::Min => window.minimize_window(),
                WindowControlArea::Max => window.zoom_window(),
                _ => shell.model.read(cx).send(Command::CloseWindow),
            });
            let one = div()
                .id(id)
                .debug_selector(|| id.into())
                .role(Role::Button)
                .aria_label(label)
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .window_control_area(area)
                .child(drawing((10., 10.), INK, 1., lines));
            finish_window_button(one, area, press)
        });
        div()
            .flex()
            .flex_none()
            .map(|row| {
                if LINUX {
                    row.gap(px(8.)).px(px(10.)).items_center()
                } else {
                    row.h_full()
                }
            })
            .children(buttons)
    }

    /// Starts moving the window once the pointer moves, because a double click must not. The pointer
    /// may be anywhere by then: a quick flick has already left the title bar.
    pub(super) fn watch_drag(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shell = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let pressed = shell.clone();
                window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                    let take =
                        |shell: &mut Self, _: &mut Context<Self>| std::mem::take(&mut shell.moving);
                    if phase == DispatchPhase::Capture && pressed.update(cx, take).unwrap_or(false)
                    {
                        window.start_window_move();
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                    let _ = shell.update(cx, |shell, _| shell.moving = false);
                });
            },
        )
        .absolute()
        .size_0()
    }
}

#[cfg(target_os = "linux")]
fn finish_window_button(
    button: gpui::Stateful<Div>,
    _: WindowControlArea,
    press: impl Fn(&(), &mut Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    button
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .size(px(24.))
        .rounded_full()
        .bg(rgb(RAISE))
        .hover(|style| style.bg(rgb(LINE)))
        .on_click(move |_, window, cx| press(&(), window, cx))
}

/// Windows presses these itself, which is what brings up its layout picker. Screen readers cannot
/// reach that, so they get an action.
#[cfg(not(target_os = "linux"))]
fn finish_window_button(
    button: gpui::Stateful<Div>,
    area: WindowControlArea,
    press: impl Fn(&(), &mut Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    let hover = if area == WindowControlArea::Close {
        theme::CLOSE
    } else {
        RAISE
    };
    button
        .w(px(46.))
        .h_full()
        .hover(move |style| style.bg(rgb(hover)))
        .on_a11y_action(gpui::accesskit::Action::Click, move |_, window, cx| {
            press(&(), window, cx);
        })
}

/// How round the corners are that we draw ourselves. What has a colour and reaches one needs the
/// same, because nothing cuts it off.
pub fn corner(window: &Window) -> Pixels {
    match window.window_decorations() {
        Decorations::Client { tiling } if LINUX && !tiling.is_tiled() && !window.is_maximized() => {
            px(9.)
        }
        _ => px(0.),
    }
}

/// On Linux the edges to resize by, the shadow and the round corners are ours too.
pub fn framed(app: Div, window: &mut Window) -> Div {
    let corner = corner(window);
    let free = corner > px(0.);
    if matches!(window.window_decorations(), Decorations::Client { .. }) && LINUX {
        window.set_client_inset(if free { SHADOW } else { px(0.) });
    }
    if !free {
        return div().size_full().child(app);
    }
    let edges = [
        ("edge-top", ResizeEdge::Top, CursorStyle::ResizeUpDown),
        ("edge-bottom", ResizeEdge::Bottom, CursorStyle::ResizeUpDown),
        ("edge-left", ResizeEdge::Left, CursorStyle::ResizeLeftRight),
        (
            "edge-right",
            ResizeEdge::Right,
            CursorStyle::ResizeLeftRight,
        ),
        (
            "edge-top-left",
            ResizeEdge::TopLeft,
            CursorStyle::ResizeUpLeftDownRight,
        ),
        (
            "edge-bottom-right",
            ResizeEdge::BottomRight,
            CursorStyle::ResizeUpLeftDownRight,
        ),
        (
            "edge-top-right",
            ResizeEdge::TopRight,
            CursorStyle::ResizeUpRightDownLeft,
        ),
        (
            "edge-bottom-left",
            ResizeEdge::BottomLeft,
            CursorStyle::ResizeUpRightDownLeft,
        ),
    ];
    let edges = edges.map(|(id, edge, cursor)| {
        let zone = div()
            .id(id)
            .absolute()
            .occlude()
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, move |_, window, _| {
                window.start_window_resize(edge);
            });
        match edge {
            ResizeEdge::Top => zone.top_0().left(SHADOW).right(SHADOW).h(SHADOW),
            ResizeEdge::Bottom => zone.bottom_0().left(SHADOW).right(SHADOW).h(SHADOW),
            ResizeEdge::Left => zone.left_0().top(SHADOW).bottom(SHADOW).w(SHADOW),
            ResizeEdge::Right => zone.right_0().top(SHADOW).bottom(SHADOW).w(SHADOW),
            ResizeEdge::TopLeft => zone.top_0().left_0().size(SHADOW),
            ResizeEdge::TopRight => zone.top_0().right_0().size(SHADOW),
            ResizeEdge::BottomLeft => zone.bottom_0().left_0().size(SHADOW),
            ResizeEdge::BottomRight => zone.bottom_0().right_0().size(SHADOW),
        }
    });
    div()
        .size_full()
        .relative()
        .p(SHADOW)
        .children(edges)
        .child(
            div()
                .size_full()
                .rounded(corner + px(1.))
                .border_1()
                .border_color(rgb(LINE))
                .shadow(vec![
                    BoxShadow::new(px(0.), px(2.), hsla(0., 0., 0., 0.5)).blur_radius(px(8.)),
                ])
                .child(app.rounded(corner)),
        )
}

//! A field for typing any color vibrance percentage from 0% to 100%.

use std::rc::Rc;

use gpui::{
    App, Context, Entity, Role, SharedString, Subscription, Window, div, prelude::*, px, rgb, text,
};

use super::{
    controls::Dismiss,
    text_field::{TextField, TextFieldEvent},
    theme::{BAD, SOFT},
};
use crate::{
    rules::choices::{VibranceProblem, typed_vibrance},
    words::vibrance_problem,
};

type Change = Rc<dyn Fn(u8, &mut Window, &mut App)>;

/// Room to type a custom vibrance percentage, beside what is set right now.
#[derive(IntoElement)]
pub struct VibranceField {
    key: SharedString,
    label: &'static str,
    current: Option<u8>,
    usable: bool,
    change: Change,
}

pub fn vibrance_field(
    key: impl Into<SharedString>,
    label: &'static str,
    current: Option<u8>,
    usable: bool,
    change: impl Fn(u8, &mut Window, &mut App) + 'static,
) -> VibranceField {
    VibranceField {
        key: key.into(),
        label,
        current,
        usable,
        change: Rc::new(change),
    }
}

struct Typing {
    typed: Entity<TextField>,
    problem: Option<VibranceProblem>,
    change: Change,
    _events: Subscription,
}

impl Typing {
    fn new(
        label: &'static str,
        change: Change,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let typed = cx.new(|cx| TextField::new(label, "0–100%", cx));
        let events = cx.subscribe_in(&typed, window, |typing, _, event, window, cx| match event {
            TextFieldEvent::Submitted | TextFieldEvent::Left => typing.take(window, cx),
            TextFieldEvent::Changed => {
                typing.problem = None;
                cx.notify();
            }
        });
        Self {
            typed,
            problem: None,
            change,
            _events: events,
        }
    }

    fn take(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.typed.read(cx).text().trim().to_owned();
        if text.is_empty() {
            return self.clear(cx);
        }
        match typed_vibrance(&text) {
            Ok(level) => {
                self.clear(cx);
                (self.change)(level, window, cx);
            }
            Err(problem) => {
                self.problem = Some(problem);
                cx.notify();
            }
        }
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.typed.update(cx, |typed, cx| typed.set_text("", cx));
        self.problem = None;
        cx.notify();
    }
}

impl RenderOnce for VibranceField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            key,
            label,
            current,
            usable,
            change,
        } = self;
        let first = change.clone();
        let typing =
            window.use_keyed_state(key, cx, |window, cx| Typing::new(label, first, window, cx));
        typing.update(cx, |typing, _| typing.change = change);
        let (typed, problem) = {
            let typing = typing.read(cx);
            (typing.typed.clone(), typing.problem.filter(|_| usable))
        };
        let shown = match current {
            Some(level) => format!("Now {level}%"),
            None => "Now unchanged".into(),
        };
        let field = usable.then(|| {
            div()
                .w(px(110.))
                .flex_none()
                .on_action(move |_: &Dismiss, _, cx| {
                    if typing.read(cx).typed.read(cx).text().is_empty() {
                        cx.propagate();
                    } else {
                        typing.update(cx, |typing, cx| typing.clear(cx));
                    }
                })
                .child(typed)
        });
        let note = div()
            .id("vibrance-problem")
            .min_h(px(17.))
            .text_size(px(12.))
            .text_color(rgb(BAD));
        let note = match problem.map(vibrance_problem) {
            Some(text) => note.role(Role::Alert).aria_label(text.clone()).child(text),
            None => note,
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.))
                    .min_h(px(34.))
                    .children(field)
                    .child(div().text_color(rgb(SOFT)).child(text!(shown))),
            )
            .child(note)
    }
}

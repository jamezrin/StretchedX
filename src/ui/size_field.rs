//! A list of sizes, and room to type one that is not in it.

use std::rc::Rc;

use gpui::{
    App, Context, Entity, Role, SharedString, Subscription, Window, div, prelude::*, px, rgb,
};

use super::{
    controls::{Dismiss, Select},
    text_field::{TextField, TextFieldEvent},
    theme::BAD,
};
use crate::{domain::Resolution, rules::choices::SizeProblem, words::size_problem};

type Read = Rc<dyn Fn(&str) -> Result<Resolution, SizeProblem>>;
type Change = Rc<dyn Fn(Resolution, &mut Window, &mut App)>;

/// A list with a text field behind it, then other lists.
#[derive(IntoElement)]
pub struct SizeField {
    /// Another key starts afresh, with nothing typed.
    key: SharedString,
    label: &'static str,
    hint: &'static str,
    list: Select,
    others: Option<Select>,
    usable: bool,
    read: Read,
    change: Change,
}

pub fn size_field(
    key: impl Into<SharedString>,
    (label, hint): (&'static str, &'static str),
    list: Select,
    others: Option<Select>,
    usable: bool,
    read: impl Fn(&str) -> Result<Resolution, SizeProblem> + 'static,
    change: impl Fn(Resolution, &mut Window, &mut App) + 'static,
) -> SizeField {
    SizeField {
        key: key.into(),
        label,
        hint,
        list,
        others,
        usable,
        read: Rc::new(read),
        change: Rc::new(change),
    }
}

struct Typing {
    typed: Entity<TextField>,
    problem: Option<SizeProblem>,
    read: Read,
    change: Change,
    _events: Subscription,
}

impl Typing {
    fn new(
        (label, hint): (&'static str, &'static str),
        read: Read,
        change: Change,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let typed = cx.new(|cx| TextField::new(label, hint, cx));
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
            read,
            change,
            _events: events,
        }
    }

    /// Uses what was typed. What cannot be understood stays, so that it can be corrected.
    fn take(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.typed.read(cx).text().trim().to_owned();
        if text.is_empty() {
            return self.clear(cx);
        }
        match (self.read)(&text) {
            Ok(size) => {
                self.clear(cx);
                (self.change)(size, window, cx);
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

impl RenderOnce for SizeField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            key,
            label,
            hint,
            list,
            others,
            usable,
            read,
            change,
        } = self;
        let first = (read.clone(), change.clone());
        let typing = window.use_keyed_state(key, cx, |window, cx| {
            Typing::new((label, hint), first.0, first.1, window, cx)
        });
        typing.update(cx, |typing, _| {
            typing.read = read;
            typing.change = change;
        });
        let (typed, problem) = {
            let typing = typing.read(cx);
            (typing.typed.clone(), typing.problem.filter(|_| usable))
        };
        let field = usable.then(|| {
            div()
                .w(px(164.))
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
        // Keeps its place while there is nothing to say, so that nothing below it moves.
        let note = div()
            .id("size-problem")
            .min_h(px(17.))
            .text_size(px(12.))
            .text_color(rgb(BAD));
        let note = match problem.map(size_problem) {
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
                    .gap(px(8.))
                    .min_h(px(34.))
                    .child(list)
                    .children(field)
                    .children(others),
            )
            .child(note)
    }
}

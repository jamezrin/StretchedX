//! Choosing and naming display settings for a single game.

use gpui::{
    Context, Entity, EventEmitter, FocusHandle, Focusable as _, Render, Role, Window, div,
    prelude::*, px, rgb,
};

use super::{
    controls::{Press, outlined, primary, select},
    dialogs::{foot, frame, title},
    model::Model,
    text_field::{TextField, TextFieldEvent},
    theme::BAD,
};
use crate::rules::presets::PresetChange;

pub(super) struct PresetsClosed;

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Choose,
    Create,
    Rename,
    Remove,
}

pub(super) struct Presets {
    model: Entity<Model>,
    pub frame: FocusHandle,
    first: FocusHandle,
    name: Entity<TextField>,
    step: Step,
    editing: Option<String>,
    warning: Option<String>,
    creating: bool,
    created: bool,
}

impl EventEmitter<PresetsClosed> for Presets {}

impl Presets {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let game_id = model.read(cx).selected().map(|game| game.id);
        cx.observe(&model, move |dialog, model, cx| {
            let selected = model.read(cx).selected();
            // A refused save can put another preset back while a confirmation is open.
            if selected.map(|game| game.id) != game_id
                || dialog
                    .editing
                    .as_ref()
                    .is_some_and(|name| selected.is_none_or(|game| game.preset_name != *name))
            {
                cx.emit(PresetsClosed);
            }
            cx.notify();
        })
        .detach();
        let name = cx.new(|cx| TextField::new("Preset name", "Enter a preset name", cx));
        cx.subscribe_in(&name, window, |dialog, _, event, window, cx| {
            if *event == TextFieldEvent::Submitted {
                dialog.save_name(window, cx);
            } else if *event == TextFieldEvent::Changed && dialog.warning.take().is_some() {
                cx.notify();
            }
        })
        .detach();
        let first = cx.focus_handle();
        window.focus(&first, cx);
        Self {
            model,
            frame: cx.focus_handle(),
            first,
            name,
            step: Step::Choose,
            editing: None,
            warning: None,
            creating: false,
            created: false,
        }
    }

    fn show(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.step = step;
        self.created = false;
        self.warning = None;
        self.editing = self
            .model
            .read(cx)
            .selected()
            .filter(|_| step != Step::Choose)
            .map(|game| game.preset_name.clone());
        if matches!(step, Step::Create | Step::Rename) {
            let name = self
                .model
                .read(cx)
                .selected()
                .filter(|_| step == Step::Rename)
                .map(|game| game.preset_name.clone())
                .unwrap_or_default();
            self.name.update(cx, |field, cx| field.set_text(name, cx));
            window.focus(&self.name.focus_handle(cx), cx);
        } else {
            window.focus(&self.first, cx);
        }
        cx.notify();
    }

    fn shortcut(&mut self, cx: &mut Context<Self>) {
        self.creating = true;
        self.created = false;
        self.warning = None;
        let work = self.model.update(cx, |model, cx| model.create_shortcut(cx));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |dialog, cx| {
                dialog.creating = false;
                dialog.created = result.is_ok();
                dialog.warning = result.err().map(|error| crate::words::explain(&error));
                cx.notify();
            });
        })
        .detach();
    }

    fn save_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().to_owned();
        let change = match self.step {
            Step::Create => PresetChange::Create(name),
            Step::Rename => PresetChange::Rename(name),
            _ => return,
        };
        self.apply(change, window, cx);
    }

    fn apply(&mut self, change: PresetChange, window: &mut Window, cx: &mut Context<Self>) {
        match self
            .model
            .update(cx, |model, cx| model.change_preset(change, cx))
        {
            Ok(()) => {
                self.show(Step::Choose, window, cx);
            }
            Err(error) => {
                self.warning = Some(crate::words::explain(&error));
                cx.notify();
            }
        }
    }
}

impl Render for Presets {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let Some(game) = model.selected() else {
            return div().into_any_element();
        };
        let usable = !model.preset_locked(game.id) && !self.creating;
        let heading = match self.step {
            Step::Choose => "Display presets",
            Step::Create => "New preset",
            Step::Rename => "Rename preset",
            Step::Remove => "Remove preset?",
        };
        let mut body = div()
            .id("preset-form")
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(18.))
            .child(title(heading));
        let mut buttons = foot().justify_end().gap(px(8.));
        if self.step != Step::Choose {
            buttons = buttons.child(
                outlined("preset-cancel", "Cancel")
                    .px(px(13.))
                    .py(px(8.))
                    .track_focus(&self.first.clone().tab_stop(true))
                    .press(
                        true,
                        cx.listener(|dialog, _, window, cx| dialog.show(Step::Choose, window, cx)),
                    ),
            );
        }
        match self.step {
            Step::Choose => {
                let names = std::iter::once(game.preset_name.clone().into())
                    .chain(game.presets.iter().map(|preset| preset.name.clone().into()))
                    .collect();
                let choice = select(
                    "preset-choice",
                    "Active preset",
                    names,
                    0,
                    px(360.),
                    usable && !game.presets.is_empty(),
                    cx.listener(|dialog, index: &usize, window, cx| {
                        let Some(i) = index.checked_sub(1) else {
                            return;
                        };
                        let Some(preset) = dialog
                            .model
                            .read(cx)
                            .selected()
                            .and_then(|game| game.presets.get(i))
                        else {
                            return;
                        };
                        dialog.apply(PresetChange::Select(preset.name.clone()), window, cx);
                    }),
                )
                .keys(vec![game.preset_name.clone()]);
                body = body
                    .child("Active preset")
                    .child(choice)
                    .child("Changes to display settings are saved to the active preset.");
                if model.can_create_shortcut() {
                    let mut row = div().flex().items_center().gap(px(12.)).child(
                        outlined("preset-shortcut", "Create desktop shortcut")
                            .px(px(13.))
                            .py(px(8.))
                            .press(usable, cx.listener(|dialog, _, _, cx| dialog.shortcut(cx))),
                    );
                    if self.created {
                        let message = crate::words::DESKTOP_CREATED;
                        row = row.child(
                            div()
                                .id("shortcut-created")
                                .role(Role::Status)
                                .aria_label(message)
                                .child(message),
                        );
                    }
                    body = body.child(row);
                }
                let action = |id: &'static str, label: &'static str, step| {
                    outlined(id, label).px(px(13.)).py(px(8.)).press(
                        usable,
                        cx.listener(move |dialog, _, window, cx| dialog.show(step, window, cx)),
                    )
                };
                buttons = buttons
                    .child(action("preset-new", "New copy", Step::Create))
                    .child(action("preset-rename", "Rename", Step::Rename))
                    .children(
                        (!game.presets.is_empty())
                            .then(|| action("preset-remove", "Remove", Step::Remove)),
                    )
                    .child(
                        primary("preset-done", "Done")
                            .px(px(13.))
                            .py(px(8.))
                            .track_focus(&self.first.clone().tab_stop(true))
                            .press(true, cx.listener(|_, _, _, cx| cx.emit(PresetsClosed))),
                    );
            }
            Step::Create | Step::Rename => {
                if self.step == Step::Create {
                    body = body.child(div().truncate().child(format!(
                        "Copy settings from “{}” and use the new preset.",
                        game.preset_name
                    )));
                }
                body = body.child("Preset name").child(self.name.clone());
                buttons = buttons.child(
                    primary("preset-apply", "Save")
                        .px(px(13.))
                        .py(px(8.))
                        .press(
                            usable,
                            cx.listener(|dialog, _, window, cx| dialog.save_name(window, cx)),
                        ),
                );
            }
            Step::Remove => {
                if let Some(next) = game.presets.first() {
                    body = body
                        .child(
                            div()
                                .truncate()
                                .child(format!("Remove “{}” from this game?", game.preset_name)),
                        )
                        .child(
                            div()
                                .truncate()
                                .child(format!("“{}” will become active.", next.name)),
                        );
                    buttons = buttons.child(
                        primary("preset-confirm-remove", "Remove")
                            .px(px(13.))
                            .py(px(8.))
                            .press(
                                usable,
                                cx.listener(|dialog, _, window, cx| {
                                    dialog.apply(PresetChange::Remove, window, cx)
                                }),
                            ),
                    );
                }
            }
        }
        if let Some(warning) = &self.warning {
            body = body.child(
                div()
                    .id("preset-warning")
                    .role(Role::Alert)
                    .aria_label(warning.clone())
                    .text_color(rgb(BAD))
                    .child(warning.clone()),
            );
        }
        frame(heading, &self.frame)
            .child(body)
            .child(buttons)
            .into_any_element()
    }
}

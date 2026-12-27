//! The programs whose start and end mean that a game is being played.

use std::rc::Rc;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable as _, SharedString, Subscription, Window, div,
    prelude::*, px, rgb, text,
};

use super::{
    controls::{Dismiss, Press, button, cross, link, outlined},
    model::{ChooseProgram, Model},
    text_field::{TextField, TextFieldEvent},
    theme::{INK, RAIL, RAISE, SOFT},
};
use crate::programs::typed_program_name;

type Change = Rc<dyn Fn(Vec<String>, &mut Window, &mut App)>;

/// Shows the programs and lets someone add and remove them.
#[derive(IntoElement)]
pub struct ProgramsField {
    /// Another key starts afresh, with nothing typed.
    key: SharedString,
    model: Entity<Model>,
    programs: Vec<String>,
    steam_app_id: Option<u32>,
    usable: bool,
    change: Change,
}

pub fn programs_field(
    key: impl Into<SharedString>,
    model: Entity<Model>,
    programs: Vec<String>,
    steam_app_id: Option<u32>,
    usable: bool,
    change: impl Fn(Vec<String>, &mut Window, &mut App) + 'static,
) -> ProgramsField {
    ProgramsField {
        key: key.into(),
        model,
        programs,
        steam_app_id,
        usable,
        change: Rc::new(change),
    }
}

/// What is being added.
struct Adding {
    open: bool,
    typed: Entity<TextField>,
    /// The button that starts adding.
    more: FocusHandle,
    programs: Vec<String>,
    /// Whether every program here is an `.exe` file.
    exe_only: bool,
    change: Change,
    _events: Subscription,
}

impl Adding {
    fn new(exe_only: bool, change: Change, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed = cx.new(|cx| TextField::new("Program name", "or type its name", cx));
        let events = cx.subscribe_in(&typed, window, |adding, _, event, window, cx| match event {
            TextFieldEvent::Submitted => adding.add_typed(window, cx),
            TextFieldEvent::Left => {
                adding.take_typed(window, cx);
            }
            TextFieldEvent::Changed => {}
        });
        Self {
            open: false,
            typed,
            more: cx.focus_handle(),
            programs: Vec::new(),
            exe_only,
            change,
            _events: events,
        }
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        window.focus(&self.typed.focus_handle(cx), cx);
        cx.notify();
    }

    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.typed.update(cx, |typed, cx| typed.set_text("", cx));
        self.open = false;
        window.focus(&self.more, cx);
        cx.notify();
    }

    fn add_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.take_typed(window, cx) {
            window.focus(&self.more, cx);
        }
    }

    /// Returns whether there was a name. Leaves the focus alone.
    fn take_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(name) = typed_program_name(self.typed.read(cx).text(), self.exe_only) else {
            return false;
        };
        self.add(name, window, cx);
        true
    }

    fn add(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.typed.update(cx, |typed, cx| typed.set_text("", cx));
        self.open = false;
        if !self.programs.iter().any(|known| {
            if self.exe_only {
                crate::programs::same_program(known, &name)
            } else {
                known == &name
            }
        }) {
            self.programs.push(name);
            (self.change)(self.programs.clone(), window, cx);
        }
        cx.notify();
    }

    fn remove(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.programs.retain(|known| known != name);
        (self.change)(self.programs.clone(), window, cx);
        let next = if self.open || self.programs.is_empty() {
            self.typed.focus_handle(cx)
        } else {
            self.more.clone()
        };
        window.focus(&next, cx);
        cx.notify();
    }
}

fn browse(
    choose: &ChooseProgram,
    steam_app_id: Option<u32>,
    adding: Entity<Adding>,
    model: Entity<Model>,
    window: &mut Window,
    cx: &mut App,
) {
    let chosen = choose(window, steam_app_id);
    window
        .spawn(cx, async move |cx| {
            let chosen = chosen.await;
            // The window may be gone by now, and then nobody waits for the answer.
            let _ = cx.update(|window, cx| match chosen {
                Ok(Some(program)) => {
                    model.update(cx, |model, _| model.remember_icon(&program));
                    adding.update(cx, |adding, cx| {
                        adding.add(program.executable_name, window, cx);
                        window.focus(&adding.more, cx);
                    });
                }
                Ok(None) => {}
                Err(error) => model.update(cx, |model, cx| model.complain(error, cx)),
            });
        })
        .detach();
}

impl RenderOnce for ProgramsField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            key,
            model,
            programs,
            steam_app_id,
            usable,
            change,
        } = self;
        let first = change.clone();
        let exe_only = model.read(cx).exe_only();
        let adding = window.use_keyed_state(key, cx, |window, cx| {
            Adding::new(exe_only, first, window, cx)
        });
        adding.update(cx, |adding, _| {
            adding.programs.clone_from(&programs);
            adding.change = change;
        });
        let (open, more, typed) = {
            let adding = adding.read(cx);
            let open = usable && (adding.open || programs.is_empty());
            (open, adding.more.clone(), adding.typed.clone())
        };
        let has_programs = !programs.is_empty();
        let choose = model.read(cx).choose_program();

        let chips = programs.into_iter().map(|program| {
            let adding = adding.clone();
            let remove = button(
                SharedString::from(format!("remove-{program}")),
                format!("Remove {program}"),
            );
            let name = program.clone();
            let id = SharedString::from(format!("program-{program}"));
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .min_w_0()
                .pl(px(10.))
                .pr(px(5.))
                .py(px(5.))
                .rounded(px(5.))
                .bg(rgb(RAIL))
                .child(div().min_w_0().truncate().child(text!(id = id, name)))
                .child(
                    remove
                        .flex_none()
                        .size(px(18.))
                        .justify_center()
                        .rounded(px(3.))
                        .hover(|style| style.bg(rgb(RAISE)))
                        .child(cross(SOFT))
                        .press(usable, move |_, window, cx| {
                            adding.update(cx, |adding, cx| adding.remove(&program, window, cx));
                        }),
                )
        });
        let [starting, stopping, by_button] = [adding.clone(), adding.clone(), adding.clone()];
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            // As high as the text field, which comes and goes.
            .min_h(px(34.))
            .children(chips)
            .when(!open, |field| {
                field.child(
                    link("add-program", "Add another program", INK)
                        .track_focus(&more.tab_stop(usable))
                        .press(usable, move |_, window, cx| {
                            starting.update(cx, |adding, cx| adding.start(window, cx));
                        }),
                )
            })
            .when(open, |field| {
                field
                    .on_action(move |_: &Dismiss, window, cx| {
                        if has_programs {
                            stopping.update(cx, |adding, cx| adding.stop(window, cx));
                        } else {
                            cx.propagate();
                        }
                    })
                    .children(choose.map(|choose| {
                        outlined("browse", "Browse for its .exe")
                            .flex_none()
                            .px(px(11.))
                            .py(px(6.))
                            .press(true, move |_, window, cx| {
                                let (adding, model) = (adding.clone(), model.clone());
                                browse(&choose, steam_app_id, adding, model, window, cx);
                            })
                    }))
                    .child(div().w(px(170.)).flex_none().child(typed))
                    .child(
                        outlined("add-typed-program", "Add")
                            .flex_none()
                            .px(px(11.))
                            .py(px(6.))
                            .press(true, move |_, window, cx| {
                                by_button.update(cx, |adding, cx| adding.add_typed(window, cx));
                            }),
                    )
            })
    }
}

pub(super) fn pick_launch_program(
    model: &super::model::Model,
    window: &Window,
    cx: &gpui::App,
) -> futures::future::BoxFuture<
    'static,
    Result<Option<crate::programs::Program>, crate::error::AppError>,
> {
    if let Some(choose) = model.choose_program() {
        return choose(window, None);
    }
    let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Choose program".into()),
    });
    Box::pin(async move {
        let failed = || {
            crate::error::AppError::validation("picker_failed", "The program picker couldn’t open.")
        };
        let Some(path) = paths
            .await
            .map_err(|_| failed())?
            .map_err(|_| failed())?
            .and_then(|mut paths| paths.pop())
        else {
            return Ok(None);
        };
        let mut program =
            crate::programs::Program::at(path.to_str().ok_or_else(failed)?, None, None, &[]);
        program.picked_path = Some(path);
        Ok(Some(program))
    })
}

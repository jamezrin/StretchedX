//! The settings, and help when something goes wrong.

use gpui::{
    AnyElement, Context, Div, ElementId, Role, Stateful, Window, div, prelude::*, px, rgb, text,
};

use super::{
    controls::{Press, heading, link, outlined, primary, row, scroll_area, select, switch},
    dialogs::About,
    model::{Command, Model},
    programs::programs_field,
    shell::{Page, Shell},
    theme::{BAD, INK, LINE, SOFT, STRONG},
};
use crate::{
    settings::{AppSettings, RestoreShortcut, Switching},
    update::{ChangeKind, Release, Update, running_version},
    words::{SHORTCUT_UNAVAILABLE, change_heading, diagnostics, update_line},
};

const BACKGROUND: &str = "Opens in the background when you sign in.";
const MINIMISED: &str = "Opens in the tray without a window, also when you start it yourself. Start it again to see the window.";
const SWITCHES: &str = "When a game starts, your monitor changes to its size, and your desktop comes back when it closes. Stretched X has to be running for that. Without this, you paste launch options into Steam.";
const WATCHES_UNSEEN: &str = "Stretched X then watches for your games without a window or an icon. Open it to see the window.";
const RUNS_UNSEEN: &str = "Stretched X goes on watching for your games without a window or an icon. Open it again to see the window, and quit in its menu.";
const KEEPS_RUNNING: &str = "Stretched X stays in the tray and goes on watching for your games.";
const IGNORES: &str = "Going to one of these is not leaving a game, so the screen stays as it is. Alt+Tab, the Start menu and well-known screenshot tools, such as Snipping Tool and ShareX, never count.";
const LOOKS: &str = "Stretched X asks GitHub for a new version while its window is open. It sends nothing about you or your games. Without this it only looks when you tell it to.";
const PRERELEASES: &str = "Offers new versions before they are finished, so you can try them early. They can have more problems. You also get every finished version.";
const SHOWS_ON_DISCORD: &str = "While a game’s settings are on, others see its name, picture and size and that you use Stretched X. It appears next to what Discord shows about the game itself.";

impl Shell {
    pub(super) fn settings_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.read(cx);
        let settings = model.settings();
        let (start_with_os, start_minimised, close_to_tray) = (
            settings.start_with_os,
            settings.start_minimised,
            settings.close_to_tray,
        );
        let run_unseen = settings.run_unseen;
        let look_for_updates = settings.look_for_updates;
        let prereleases = settings.prereleases;
        let show_on_discord = settings.show_on_discord;
        let can_show_on_discord = model.can_show_on_discord();
        let supports_shortcut = model.supports_restore_shortcut();
        let switching = model
            .status()
            .filter(|status| status.recovery_issue.is_none())
            .and_then(|status| status.switching);
        let follows_front = model
            .status()
            .is_some_and(|status| status.capabilities.follows_front);
        let (can_hide, can_run_unseen) = (model.can_hide(), model.can_run_unseen());
        let mut parts = vec![heading("Settings").into_any_element()];
        // Elsewhere nothing happens while nobody is looking.
        if can_hide {
            parts.push(setting(
                switch("start-with-windows", "Start with Windows", start_with_os),
                BACKGROUND,
                |settings| settings.start_with_os = !settings.start_with_os,
                cx,
            ));
            parts.push(setting(
                switch("start-minimised", "Start minimised", start_minimised),
                MINIMISED,
                |settings| settings.start_minimised = !settings.start_minimised,
                cx,
            ));
            parts.push(setting(
                switch(
                    "keep-running",
                    "Keep running when I close the window",
                    close_to_tray,
                ),
                KEEPS_RUNNING,
                |settings| settings.close_to_tray = !settings.close_to_tray,
                cx,
            ));
            parts.push(rule().into_any_element());
        }
        if let Some(issue) = self.model.read(cx).status().and_then(|s| s.recovery_issue) {
            let message = crate::words::recovery_help(issue);
            parts.push(
                div()
                    .text_color(rgb(BAD))
                    .child(text!(id = "recovery-help", message))
                    .into_any_element(),
            );
        }
        if let Some(choice) = switching {
            let enabled = choice.enabled(self.model.read(cx).settings());
            let persistent = choice == Switching::Persistent;
            let name = if persistent {
                "Switch my monitor for games"
            } else {
                "Switch my monitor instead of using Gamescope"
            };
            let meaning = if persistent {
                "Experimental. Plasma saves changes to disk. Keep Stretched X running while you play. Other monitors stay on."
            } else {
                SWITCHES
            };
            let control = switch("switch-desktop", name, enabled).press(
                true,
                cx.listener(move |shell, _, window, cx| {
                    if persistent && !enabled {
                        shell.ask(About::PersistentSwitch, window, cx);
                    } else {
                        shell.model.update(cx, |model, cx| {
                            model.change_settings(|s| choice.set(s, !enabled), cx)
                        });
                    }
                }),
            );
            parts.push(described(control, meaning));
        }
        if can_run_unseen {
            parts.push(setting(
                switch("start-at-sign-in", "Start when I sign in", start_with_os),
                WATCHES_UNSEEN,
                |settings| settings.start_with_os = !settings.start_with_os,
                cx,
            ));
            parts.push(setting(
                switch(
                    "run-unseen",
                    "Keep running when I close the window",
                    run_unseen,
                ),
                RUNS_UNSEEN,
                |settings| settings.run_unseen = !settings.run_unseen,
                cx,
            ));
        }
        if switching.is_some() || can_run_unseen {
            parts.push(rule().into_any_element());
        }
        if supports_shortcut {
            parts.push(self.restore_shortcut(cx).into_any_element());
            parts.push(rule().into_any_element());
        }
        parts.push(self.help(cx).into_any_element());
        parts.push(rule().into_any_element());
        if self.model.read(cx).can_update() {
            parts.push(self.updates(cx).into_any_element());
            parts.push(described(
                switch("prereleases", "Include pre-releases", prereleases).press(
                    true,
                    cx.listener(move |shell, _, _, cx| {
                        shell.model.update(cx, |model, cx| {
                            model.set_prereleases(!prereleases, cx);
                        });
                    }),
                ),
                PRERELEASES,
            ));
            parts.push(setting(
                switch(
                    "look-for-updates",
                    "Look for updates once a day",
                    look_for_updates,
                ),
                LOOKS,
                |settings| settings.look_for_updates = !settings.look_for_updates,
                cx,
            ));
            parts.push(rule().into_any_element());
        }
        if can_show_on_discord {
            parts.push(setting(
                switch(
                    "show-on-discord",
                    "Show my game on Discord",
                    show_on_discord,
                ),
                SHOWS_ON_DISCORD,
                |settings| settings.show_on_discord = !settings.show_on_discord,
                cx,
            ));
            parts.push(rule().into_any_element());
        }
        if follows_front {
            parts.push(self.ignored_programs(cx).into_any_element());
            parts.push(rule().into_any_element());
        }
        parts.push(about(cx).into_any_element());
        let page = scroll_area(
            "settings-page",
            &self.settings_scroll,
            parts,
            window,
            cx,
            |page| page.size_full().gap(px(14.)).px(px(20.)).py(px(12.)),
        );
        page.size_full().into_any_element()
    }

    fn restore_shortcut(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const LABEL: &str = "Restore desktop shortcut";
        const CHOICES: [(Option<RestoreShortcut>, &str); 4] = [
            (None, "Off"),
            (Some(RestoreShortcut::CtrlAltR), "Ctrl+Alt+R"),
            (Some(RestoreShortcut::CtrlShiftF11), "Ctrl+Shift+F11"),
            (Some(RestoreShortcut::CtrlAltHome), "Ctrl+Alt+Home"),
        ];
        let model = self.model.read(cx);
        let current = model.settings().restore_shortcut;
        let chosen = CHOICES.iter().position(|(choice, _)| *choice == current);
        let picker = select(
            "restore-shortcut",
            LABEL,
            CHOICES.iter().map(|(_, label)| (*label).into()).collect(),
            chosen,
            px(322.),
            true,
            cx.listener(|shell, index: &usize, _, cx| {
                shell.model.update(cx, |model, cx| {
                    model.set_restore_shortcut(CHOICES[*index].0, cx);
                });
            }),
        )
        .prefix(LABEL);
        let (hint, colour) = if model.shortcut_unavailable() {
            (SHORTCUT_UNAVAILABLE, BAD)
        } else {
            (
                "Bring your desktop back even when a game is in front or this window is closed.",
                SOFT,
            )
        };
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(4.))
            .child(picker)
            .child(
                said("shortcut-hint", hint)
                    .text_size(px(12.))
                    .text_color(rgb(colour)),
            )
    }

    fn ignored_programs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const LABEL: &str = "Programs to ignore";
        let model = self.model.clone();
        let programs = model.read(cx).settings().ignored_programs.clone();
        div()
            .id("ignored-programs")
            .role(Role::Group)
            .aria_label(LABEL)
            .aria_description(IGNORES)
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(div().font_weight(STRONG).child(text!(LABEL)))
            .child(programs_field(
                "ignored-programs-field",
                model.clone(),
                programs,
                None,
                true,
                move |programs, _, cx| {
                    model.update(cx, |model, cx| {
                        model.change_settings(|settings| settings.ignored_programs = programs, cx);
                    });
                },
            ))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(SOFT))
                    .child(text!(IGNORES)),
            )
    }

    fn help(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let show_history = model.watches() || !model.history().is_empty();
        let small = |button: Stateful<Div>| button.px(px(13.)).py(px(8.));
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .font_weight(STRONG)
                    .child(text!("If something goes wrong")),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        small(outlined("copy-diagnostics", "Copy diagnostics")).press(
                            true,
                            cx.listener(|shell, _, _, cx| shell.copy_diagnostics(cx)),
                        ),
                    )
                    .child(small(outlined("open-logs", "Open logs folder")).press(
                        true,
                        cx.listener(|shell, _, _, cx| {
                            cx.open_with_system(shell.model.read(cx).logs_path());
                        }),
                    ))
                    .when(show_history, |buttons| {
                        buttons.child(
                            small(outlined("switching-history", "Switching history")).press(
                                true,
                                cx.listener(|shell, _, window, cx| {
                                    shell.open(Page::History, window, cx)
                                }),
                            ),
                        )
                    })
                    .children(self.copied.as_ref().map(|_| {
                        div()
                            .text_color(rgb(SOFT))
                            .child(text!("Copied. You can paste it into a report."))
                    })),
            )
    }

    pub(super) fn history_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let history = self.model.read(cx).history();
        let empty = history.is_empty();
        let rows = history
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                row(
                    ("history-entry", index),
                    format!("{}, {}", entry.time, entry.text),
                )
                .role(Role::ListItem)
                .items_start()
                .gap(px(18.))
                .py(px(12.))
                .px(px(10.))
                .border_b_1()
                .border_color(rgb(LINE))
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(SOFT))
                        .child(entry.time.clone()),
                )
                .child(div().flex_1().min_w_0().child(entry.text.clone()))
                .into_any_element()
            })
            .collect();
        let list = scroll_area(
            "history-entries",
            &self.history_scroll,
            rows,
            window,
            cx,
            |list| {
                list.size_full()
                    .role(Role::List)
                    .aria_label("Recent switches")
            },
        );
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .px(px(20.))
            .py(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_none()
                    .h(px(38.))
                    .child(link("history-back", "Back to Settings", INK).press(
                        true,
                        cx.listener(|shell, _, window, cx| shell.open(Page::Settings, window, cx)),
                    ))
                    .when(!empty, |bar| {
                        bar.child(
                            outlined("clear-history", "Clear history")
                                .px(px(13.))
                                .py(px(8.))
                                .press(
                                    true,
                                    cx.listener(|shell, _, _, cx| {
                                        shell.model.update(cx, Model::clear_history)
                                    }),
                                ),
                        )
                    }),
            )
            .child(heading("Switching history"))
            .child(div().text_color(rgb(SOFT)).child(text!(
                "The last 50 events, newest first. History clears when you quit Stretched X."
            )))
            .child(rule())
            .when(empty, |page| {
                page.child(div().child(text!(
                    "No switches yet. Start a game or test its settings to see what happened."
                )))
            })
            .when(!empty, |page| page.child(list.flex_1()))
            .into_any_element()
    }

    fn updates(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let update = model.update_state();
        let can_restart = model.can_restart();
        let small = |button: Stateful<Div>| button.px(px(13.)).py(px(8.));
        // An outline makes the other buttons this much larger.
        let main = |button: Stateful<Div>| button.px(px(14.)).py(px(9.));
        let action = match update {
            Update::Unknown | Update::None | Update::Looking => {
                small(outlined("check-updates", "Check for updates")).press(
                    *update != Update::Looking,
                    cx.listener(|shell, _, _, cx| {
                        shell.model.update(cx, Model::look_for_update);
                    }),
                )
            }
            Update::Available(_) | Update::Downloading(_) => {
                main(primary("download-update", "Download update")).press(
                    matches!(update, Update::Available(_)),
                    cx.listener(|shell, _, _, cx| {
                        shell.model.update(cx, Model::download_update);
                    }),
                )
            }
            Update::Ready(_) => main(primary("restart", "Restart now")).press(
                can_restart,
                cx.listener(|shell, _, _, cx| shell.model.read(cx).send(Command::Restart)),
            ),
        };
        let line = update_line(update, can_restart);
        let release = update.release().cloned();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(div().font_weight(STRONG).child(text!("Updates")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(action.flex_none())
                    .child(
                        div()
                            .id("update-state")
                            .role(Role::Status)
                            .aria_label(line.clone())
                            .flex_1()
                            .min_w_0()
                            .text_color(rgb(SOFT))
                            .child(line),
                    ),
            )
            .children(release.map(|release| notes(&release, cx)))
    }

    fn copy_diagnostics(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let Some(status) = model.status() else {
            return;
        };
        let report = diagnostics(status, model.displays(), model.problems());
        self.copy(report, cx);
    }
}

/// What is new in a release.
fn notes(release: &Release, cx: &mut Context<Shell>) -> impl IntoElement + use<> {
    let page = release.page.clone();
    let kinds = [ChangeKind::New, ChangeKind::Improved, ChangeKind::Fixed];
    let groups = kinds.into_iter().filter_map(|kind| {
        let changes = release.notes.changes.iter();
        let lines: Vec<_> = changes
            .enumerate()
            .filter(|(_, change)| change.kind == kind)
            .map(|(index, change)| {
                div()
                    .flex()
                    .gap(px(7.))
                    .child("•")
                    .child(said(("change", index), &change.text).flex_1().min_w_0())
            })
            .collect();
        (!lines.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(said(("changes", kind as usize), change_heading(kind)).font_weight(STRONG))
                .children(lines)
        })
    });
    let description = release.notes.description.as_deref();
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .children(description.map(|text| said("release-description", text)))
        .children(groups)
        .child(
            div().flex().child(
                link("release-page", "Open its page on GitHub", INK)
                    .press(true, cx.listener(move |_, _, _, cx| cx.open_url(&page))),
            ),
        )
}

/// Text from outside the program, which has no name of its own to be found by.
fn said(id: impl Into<ElementId>, words: &str) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Label)
        .aria_label(words.to_owned())
        .child(words.to_owned())
}

fn about(cx: &mut Context<Shell>) -> impl IntoElement + use<> {
    let version = format!("Stretched X {}", running_version());
    div()
        .flex()
        .flex_wrap()
        .gap(px(14.))
        .text_color(rgb(SOFT))
        .child(said("version", &version))
        .child(link("licences", "Third-party licences", INK).press(
            true,
            cx.listener(|shell, _, window, cx| shell.ask(About::Licences, window, cx)),
        ))
}

/// A switch that changes the settings, and what it means below its name.
fn setting(
    switch: Stateful<Div>,
    meaning: &'static str,
    change: fn(&mut AppSettings),
    cx: &mut Context<Shell>,
) -> AnyElement {
    let switch = switch.press(
        true,
        cx.listener(move |shell, _, _, cx| {
            shell
                .model
                .update(cx, |model, cx| model.change_settings(change, cx));
        }),
    );
    described(switch, meaning)
}

/// A switch with what it means below its name.
fn described(switch: Stateful<Div>, meaning: &'static str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(2.))
        .child(switch.aria_description(meaning))
        .child(
            div()
                .ml(px(48.))
                .text_size(px(12.))
                .text_color(rgb(SOFT))
                .child(text!(id = meaning, meaning)),
        )
        .into_any_element()
}

fn rule() -> impl IntoElement {
    div().h(px(1.)).bg(rgb(LINE))
}

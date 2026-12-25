//! The settings, and help when something goes wrong.

use gpui::{AnyElement, Context, Div, Stateful, Window, div, prelude::*, px, rgb, text};

use super::{
    controls::{Press, heading, link, outlined, scroll_area, switch},
    dialogs::About,
    shell::Shell,
    theme::{INK, LINE, SOFT, STRONG},
};
use crate::{settings::AppSettings, words::diagnostics};

const BACKGROUND: &str = "Opens in the background when you sign in.";
const MINIMISED: &str = "Opens in the tray without a window, also when you start it yourself. Start it again to see the window.";
const SWITCHES: &str = "When a game starts, your monitor changes to its size, and your desktop comes back when it closes. Stretched X has to be running for that. Without this, you paste launch options into Steam.";
const WATCHES_UNSEEN: &str = "Stretched X then watches for your games without a window or an icon. Open it to see the window.";
const RUNS_UNSEEN: &str = "Stretched X goes on watching for your games without a window or an icon. Open it again to see the window, and quit in its menu.";
const KEEPS_RUNNING: &str = "Stretched X stays in the tray and goes on watching for your games.";

impl Shell {
    pub(super) fn settings_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.read(cx);
        let settings = model.settings();
        let (start_with_os, start_minimised, close_to_tray) = (
            settings.start_with_os,
            settings.start_minimised,
            settings.close_to_tray,
        );
        let (switch_desktop, run_unseen) = (settings.switch_desktop, settings.run_unseen);
        let has_alternative = model.status().is_some_and(|status| status.has_alternative);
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
        if has_alternative {
            parts.push(setting(
                switch(
                    "switch-desktop",
                    "Switch my monitor instead of using Gamescope",
                    switch_desktop,
                ),
                SWITCHES,
                |settings| settings.switch_desktop = !settings.switch_desktop,
                cx,
            ));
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
        if has_alternative || can_run_unseen {
            parts.push(rule().into_any_element());
        }
        parts.push(self.help(cx).into_any_element());
        parts.push(rule().into_any_element());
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

    fn help(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
                    .children(self.copied.as_ref().map(|_| {
                        div()
                            .text_color(rgb(SOFT))
                            .child(text!("Copied. You can paste it into a report."))
                    })),
            )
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

fn about(cx: &mut Context<Shell>) -> impl IntoElement + use<> {
    const VERSION: &str = concat!("Stretched X ", env!("CARGO_PKG_VERSION"));
    div()
        .flex()
        .flex_wrap()
        .gap(px(14.))
        .text_color(rgb(SOFT))
        .child(text!(VERSION))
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
    let switch = switch.aria_description(meaning).press(
        true,
        cx.listener(move |shell, _, _, cx| {
            shell
                .model
                .update(cx, |model, cx| model.change_settings(change, cx));
        }),
    );
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(2.))
        .child(switch)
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

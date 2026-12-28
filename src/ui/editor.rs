//! The page of one game: how it will look, and everything that can be set for it.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ClickEvent, Context, Div, Role, Stateful,
    Window, canvas, div, prelude::*, px, relative, rgb, text,
};
use uuid::Uuid;

use super::{
    card,
    controls::{
        Press, Select, heading, link, outlined, primary, scroll_area, segment, select, strip,
        switch,
    },
    dialogs::{About, Proposed},
    model::Model,
    programs::programs_field,
    shell::Shell,
    size_field::size_field,
    theme::{self, BAD, EDGE, INK, LINE, RAIL, SOFT, STRONG},
    vibrance_field::vibrance_field,
};
use crate::{
    app::AppStatus,
    domain::{
        BackendCapabilities, Display, DisplaySettings, GameProfile, GpuVendor, Resolution,
        ScalingMode,
    },
    error::AppError,
    rules::{
        choices::{
            VibranceChoice, derive_vibrance_choice, game_size_choices, monitor_sizes, rate_choices,
            screen_for, screen_of, size_choices, target_display, typed_game_size, typed_size,
        },
        shapes::{
            Screen, Shape, apply_shape, available_shapes, derive_shape, move_to_screen,
            shaped_scaling, with_sizes, with_supported_refresh,
        },
    },
    words::{explain, missing, page_notice, pause_label, picture, size, vendor_name},
};

/// Where people with an AMD card say whether scaling works for them.
const AMD_REPORT: &str =
    "https://github.com/jamezrin/StretchedX/issues/new?template=amd-scaling.yml";
const LABELS: gpui::Pixels = px(82.);
const VRR_LABEL: gpui::Pixels = px(132.);
const BEZEL: gpui::Pixels = px(5.);
/// Room for the monitor's picture, whatever its shape.
const MONITOR: (f32, f32) = (260., 146.25);
const CHANGE: Duration = Duration::from_millis(280);
/// The ones that make a difference to a picture that has another size than the screen.
const SCALING: [(ScalingMode, &str); 4] = [
    (ScalingMode::Stretch, "Stretch"),
    (ScalingMode::Fit, "Fit"),
    (ScalingMode::Fill, "Fill"),
    (ScalingMode::Integer, "Integer"),
];

/// What a game's page shows.
struct Page {
    game: GameProfile,
    can: BackendCapabilities,
    launch_only: bool,
    displays: Vec<Display>,
    screen: Screen,
    shape: Shape,
    vibrance_choice: VibranceChoice,
    /// Whether anything can be changed now.
    usable: bool,
    /// Whether some game's settings are on, so that what the driver says may not be the player's own.
    switched: bool,
}

impl Page {
    fn unknown_monitor(&self) -> bool {
        self.launch_only && self.displays.is_empty()
    }
}

/// Which of the two sizes someone chooses.
#[derive(Clone, Copy)]
enum Side {
    Game,
    Screen,
}

impl Shell {
    fn page_of(&self, model: &Model, game: &GameProfile, status: &AppStatus) -> Page {
        let launch_only = status.launch_only();
        let screen = screen_for(game, model.displays(), &status.capabilities);
        Page {
            shape: self.shape(game, &screen),
            vibrance_choice: self.vibrance_choice(game),
            game: game.clone(),
            can: status.capabilities.clone(),
            launch_only,
            displays: model.displays().to_vec(),
            screen,
            usable: !model.locked(game.id),
            switched: !status.active_profile_ids.is_empty(),
        }
    }

    fn shape(&self, game: &GameProfile, screen: &Screen) -> Shape {
        if self.custom {
            Shape::Custom
        } else {
            derive_shape(&game.display_settings, screen)
        }
    }

    fn vibrance_choice(&self, game: &GameProfile) -> VibranceChoice {
        if self.custom_vibrance {
            VibranceChoice::Custom
        } else {
            derive_vibrance_choice(game.display_settings.color_vibrance)
        }
    }

    /// Changes how the chosen game is shown.
    fn change_settings(
        &self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&DisplaySettings, &Screen, &BackendCapabilities) -> DisplaySettings,
    ) {
        self.model.update(cx, |model, cx| {
            let (Some(game), Some(status)) = (model.selected(), model.status()) else {
                return;
            };
            let screen = screen_for(game, model.displays(), &status.capabilities);
            let settings = change(&game.display_settings, &screen, &status.capabilities);
            model.edit(|game| game.display_settings = settings, cx);
        });
    }

    fn choose_shape(&mut self, shape: Shape, window: &mut Window, cx: &mut Context<Self>) {
        if shape == Shape::Custom {
            self.custom = true;
            return cx.notify();
        }
        self.propose(false, window, cx, |settings, screen, can| {
            apply_shape(shape, settings, screen, can)
        });
    }

    fn choose_size(
        &mut self,
        side: Side,
        chosen: Resolution,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The sizes may make up a shape now, but someone is still choosing them here.
        self.propose(true, window, cx, |settings, screen, can| {
            let (game, output) = match side {
                Side::Game => (chosen, settings.output_resolution),
                Side::Screen => (settings.game_resolution, chosen),
            };
            with_sizes(settings, game, output, screen, can)
        });
    }

    /// Changes the sizes of the chosen game on its monitor. `custom` says that someone chooses them
    /// one by one.
    fn propose(
        &mut self,
        custom: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&DisplaySettings, &Screen, &BackendCapabilities) -> DisplaySettings,
    ) {
        let model = self.model.read(cx);
        let (Some(game), Some(status)) = (model.selected(), model.status()) else {
            return;
        };
        let screen = screen_for(game, model.displays(), &status.capabilities);
        let proposed = Proposed {
            game: game.id,
            preset: game.preset_name.clone(),
            display_id: game.target_display_id.clone(),
            settings: change(&game.display_settings, &screen, &status.capabilities),
            custom,
        };
        let size = proposed.settings.game_resolution;
        // Nobody has to agree twice to the same size.
        let ask = size != game.display_settings.game_resolution && screen.may_refuse(size);
        self.ask_or_accept(proposed, ask, window, cx);
    }

    fn ask_or_accept(
        &mut self,
        proposed: Proposed,
        ask: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.model.read(cx).locked(proposed.game) {
            return;
        }
        if ask {
            self.proposed = Some(proposed);
            self.ask(About::UnlistedSize, window, cx);
        } else {
            self.accept(proposed, cx);
        }
    }

    /// Uses what was proposed, unless another game was chosen since or it started. Says whether.
    pub(super) fn accept(&mut self, proposed: Proposed, cx: &mut Context<Self>) -> bool {
        if !self.is_chosen(proposed.game, &proposed.preset, cx)
            || self.model.read(cx).locked(proposed.game)
        {
            return false;
        }
        self.custom = proposed.custom;
        self.edit(cx, |game| {
            game.target_display_id = proposed.display_id;
            game.display_settings = proposed.settings;
        });
        cx.notify();
        true
    }

    fn choose_vibrance(&mut self, choice: VibranceChoice, cx: &mut Context<Self>) {
        self.custom_vibrance = choice == VibranceChoice::Custom;
        cx.notify();
        let vibrance = match choice {
            VibranceChoice::Unchanged => Some(None),
            VibranceChoice::Preset(level) => Some(Some(level)),
            VibranceChoice::Custom => None,
        };
        if let Some(color_vibrance) = vibrance {
            self.change_settings(cx, move |settings, _, _| DisplaySettings {
                color_vibrance,
                ..settings.clone()
            });
        }
    }

    fn choose_custom_vibrance(&mut self, level: u8, cx: &mut Context<Self>) {
        // The percentage may match a preset, but someone is still typing it here.
        self.custom_vibrance = true;
        self.change_settings(cx, move |settings, _, _| DisplaySettings {
            color_vibrance: Some(level),
            ..settings.clone()
        });
    }

    /// What was typed may be about a game that is no longer the chosen one.
    fn is_chosen(&self, id: Uuid, preset: &str, cx: &gpui::App) -> bool {
        let chosen = self.model.read(cx).selected();
        chosen.is_some_and(|game| game.id == id && game.preset_name == preset)
    }

    fn choose_display(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let (Some(game), Some(status)) = (model.selected(), model.status()) else {
            return;
        };
        let Some(display) = model.displays().iter().find(|display| display.id == id) else {
            return;
        };
        let screen = screen_of(display, &status.capabilities);
        let proposed = Proposed {
            game: game.id,
            preset: game.preset_name.clone(),
            display_id: display.id.clone(),
            settings: self.moved(model, game, status, &screen),
            custom: self.custom,
        };
        let ask = display.id != game.target_display_id
            && screen.may_refuse(proposed.settings.game_resolution);
        self.ask_or_accept(proposed, ask, window, cx);
    }

    /// Says how large a monitor is that was not detected.
    fn choose_monitor_size(&self, native: Resolution, cx: &mut Context<Self>) {
        self.model.update(cx, |model, cx| {
            let (Some(game), Some(status)) = (model.selected(), model.status()) else {
                return;
            };
            let screen = Screen {
                native,
                ..screen_for(game, model.displays(), &status.capabilities)
            };
            let settings = self.moved(model, game, status, &screen);
            model.edit(|game| game.display_settings = settings, cx);
        });
    }

    /// The game's settings on another screen, in the same shape.
    fn moved(
        &self,
        model: &Model,
        game: &GameProfile,
        status: &AppStatus,
        to: &Screen,
    ) -> DisplaySettings {
        let from = screen_for(game, model.displays(), &status.capabilities);
        let shape = self.shape(game, &from);
        move_to_screen(shape, &game.display_settings, to, &status.capabilities)
    }

    pub(super) fn game_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.read(cx);
        let Some(status) = model.status().filter(|_| model.ready()) else {
            return div().into_any_element();
        };
        if let Some((heading, text)) = missing(status) {
            return in_the_middle(heading, text).into_any_element();
        }
        let Some(game) = model.selected() else {
            let invitation = no_games(status.launch_only(), cx);
            return invitation.into_any_element();
        };
        let launch = model.launch_options();
        let page = self.page_of(model, game, status);
        let notice = page_notice(game, status, model.displays(), model.running());
        let can_test = model.can_test();
        let dynamic = model.dynamic_options();
        let playing = model.playing(game.id);
        let pending = model.launching(game.id);
        let id = game.id;
        let cancellable = model.cancelling_available(id);
        let saving = model.saving();

        let mut parts = vec![head(&page, cx).into_any_element()];
        parts.extend(notice.map(|notice| {
            strip("notice", theme::tone(notice.tone))
                .role(Role::Note)
                .aria_label(notice.text.clone())
                .child(notice.text)
                .into_any_element()
        }));
        parts.push(stage(&page.game.display_settings, window, cx).into_any_element());
        parts.push(self.fields(&page, window, cx).into_any_element());
        let steam = page.game.game.steam_app_id;
        let launcher = page
            .game
            .game
            .launcher
            .as_ref()
            .filter(|_| page.game.game.launch.is_none());
        let target = steam.is_some() || page.game.game.launch.is_some() || launcher.is_some();
        let profile_id = page.game.id;
        let mut actions = div();
        if let Some(options) = &launch {
            if steam.is_some() {
                let line = options
                    .clone()
                    .map(|fallback| dynamic.clone().unwrap_or(fallback));
                let mut setup = launch_options(&page.game.game.name, &line, dynamic.is_some(), cx);
                if dynamic.is_some()
                    && let Ok(options) = options
                {
                    setup = setup
                        .child(text!("Static options · Copy again after changing settings"))
                        .child(text!(options.clone()))
                        .child(copy_button(
                            "copy-static",
                            "Copy static options",
                            Some(options.clone()),
                            cx,
                        ));
                }
                parts.push(setup.into_any_element());
                actions = actions.child(copy_button(
                    "copy-launch-options",
                    "Copy launch options",
                    line.ok(),
                    cx,
                ));
            }
        } else {
            parts.push(self.automatic(&page, window, cx).into_any_element());
            actions = for_the_screen(page.game.id, can_test, cx);
        }
        if let Some(launcher) = launcher {
            let label = launcher.provider().label();
            let mut setup = div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(text!(format!("Launch with {label}")))
                .child(
                    foot_outlined("change-program", "Change program")
                        .press(page.usable, cx.listener(choose_click)),
                );
            if let Some(options) = &launch {
                setup = setup.child(text!(crate::words::launcher_setup(launcher.provider())));
                match options {
                    Ok(options) => {
                        let prefix = options.trim_end_matches(" %command%").to_owned();
                        setup = setup.child(text!(prefix.clone())).child(copy_button(
                            "copy-prefix",
                            "Copy Gamescope command",
                            Some(prefix),
                            cx,
                        ));
                    }
                    Err(error) => setup = setup.child(text!(explain(error))),
                }
            }
            parts.push(setup.into_any_element());
        } else if steam.is_none() && target {
            let mut fields = program_fields(&page, &self.model, window, cx);
            if let Some(original) = &page.game.game.launcher {
                let label = format!("Launch with {} instead", original.provider().label());
                fields = fields.child(link("use-launcher", label, SOFT).press(
                    page.usable,
                    cx.listener(|shell, _, _, cx| {
                        shell.edit(cx, |profile| profile.game.launch = None);
                    }),
                ));
            }
            parts.push(fields.into_any_element());
        }
        if cancellable {
            actions = div().child(foot_outlined("cancel-launch", "Cancel switch").press(
                true,
                cx.listener(move |shell, _, _, cx| {
                    shell.model.update(cx, |model, _| model.cancel_launch(id))
                }),
            ));
        }
        let label = if playing {
            "Running"
        } else if pending {
            "Launching…"
        } else if target {
            "Launch game"
        } else {
            "Choose program"
        };
        actions = actions.child(foot_primary("launch-game", label).press(
            !playing && !pending,
            cx.listener(move |shell, _, window, cx| {
                if target {
                    shell
                        .model
                        .update(cx, |model, cx| model.launch_game(profile_id, None, cx))
                } else {
                    choose_target(shell, window, cx)
                }
            }),
        ));
        let body = scroll_area("page", &self.page_scroll, parts, window, cx, |body| {
            body.gap(px(14.)).px(px(20.)).pt(px(12.)).pb(px(14.))
        });
        let copied = matches!((&launch, &self.copied), (Some(Ok(shown)), Some(copied)) if shown == copied || dynamic.as_ref()==Some(copied) || (launcher.is_some() && shown.trim_end_matches(" %command%")==copied));
        let said = if saving {
            "Saving…"
        } else if copied {
            "Copied to the clipboard"
        } else {
            "All changes saved"
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(body.flex_1())
            .child(foot(said, actions))
            .into_any_element()
    }

    fn fields(
        &self,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let settings = &page.game.display_settings;
        let custom = page.shape == Shape::Custom;
        div()
            .flex()
            .flex_col()
            .gap(px(7.))
            .child(self.shapes(page, window, cx))
            .children(custom.then(|| self.sizes(page, cx)))
            .child(self.scaling(page, window, cx))
            .when(!page.launch_only, |fields| {
                let display = target_display(&page.game, &page.displays, false);
                let driver = display.and_then(|display| {
                    let on = display.scaling_on && !page.switched;
                    display.scaling_driver.map(|vendor| (vendor, on))
                });
                if page.can.signal_follows_game {
                    return fields.child(monitor_stretches(settings.stretches()));
                }
                fields.child(stretch_note(settings.stretches(), driver, page, cx))
            })
            .child(self.monitor(page, cx))
            .map(|fields| {
                let display = (!page.launch_only)
                    .then(|| target_display(&page.game, &page.displays, false))
                    .flatten();
                let vrr = crate::rules::choices::vrr_choices(display, settings, &page.can);
                let fields = fields.when(
                    !page.launch_only && (vrr.current.is_some() || settings.vrr.is_some()),
                    |fields| {
                        let choices = [
                            (None, "Keep current"),
                            (Some(true), "On"),
                            (Some(false), "Off"),
                        ];
                        let buttons = choices
                            .into_iter()
                            .filter(|(value, _)| value.is_none_or(|on| vrr.offers(on)))
                            .map(|(value, label)| {
                                segment("vrr", label, settings.vrr == value, page.usable, window)
                                    .press(
                                        page.usable,
                                        cx.listener(move |shell, _, _, cx| {
                                            shell
                                                .edit(cx, |game| game.display_settings.vrr = value);
                                        }),
                                    )
                            });
                        fields
                            .child(
                                group_with_width("vrr", "Variable refresh rate", VRR_LABEL)
                                    .child(div().flex().flex_wrap().gap(px(4.)).children(buttons)),
                            )
                            .children(crate::words::vrr_note(vrr, settings.vrr).map(|note| {
                                note_below().ml(VRR_LABEL + px(12.)).child(text!(note))
                            }))
                    },
                );
                let fields = fields.when(display.is_some_and(|d| d.hdr.is_some()), |fields| {
                    fields.child(hdr(page, window, cx))
                });
                let Some(vendor) = display.and_then(|d| d.vibrance_driver) else {
                    return fields;
                };
                let custom = page.vibrance_choice == VibranceChoice::Custom;
                fields
                    .child(self.vibrance(page, window, cx))
                    .children(custom.then(|| self.custom_vibrance(page, cx)))
                    .child(vibrance_note(settings.color_vibrance.is_some(), vendor))
            })
            .children(desktop_options(page, cx))
    }

    fn shapes(
        &self,
        page: &Page,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut shapes = vec![Shape::Native];
        if page.can.can_change_shape() {
            shapes.extend(
                available_shapes(&page.screen)
                    .into_iter()
                    .map(Shape::Aspect),
            );
        }
        shapes.push(Shape::Custom);
        let shapes = shapes.into_iter().map(|shape| {
            let chosen = shape == page.shape;
            segment("shape", shape.label(), chosen, page.usable, window).press(
                page.usable,
                cx.listener(move |shell, _, window, cx| shell.choose_shape(shape, window, cx)),
            )
        });
        group("shapes", "Shape").child(div().flex().flex_wrap().gap(px(4.)).children(shapes))
    }

    fn sizes(&self, page: &Page, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let settings = &page.game.display_settings;
        let list = |id, label, prefix, side, now| {
            let choices = match side {
                Side::Game => game_size_choices(now, &page.screen),
                Side::Screen => size_choices(now, &page.screen),
            };
            let chosen = choices.iter().position(|choice| *choice == now);
            let options = choices.iter().map(|choice| size(*choice).into()).collect();
            let choose = cx.listener(move |shell, index: &usize, window, cx| {
                shell.choose_size(side, choices[*index], window, cx);
            });
            select(id, label, options, chosen, px(168.), page.usable, choose)
                .keys(vec![page.game.preset_name.clone()])
                .prefix(prefix)
        };
        let game = list(
            "game-size",
            "Game size",
            "Game",
            Side::Game,
            settings.game_resolution,
        );
        // The one of a monitor that was not detected is asked for below. Where the monitor changes to
        // the game's size, there is no other to choose.
        let one_size = page.unknown_monitor() || page.can.signal_follows_game;
        let output = (!one_size).then(|| {
            list(
                "screen-size",
                "Screen size",
                "Screen",
                Side::Screen,
                settings.output_resolution,
            )
        });
        let sizes = group("sizes", "Sizes");
        if !page.can.takes_unlisted_game_sizes() {
            return sizes.child(game);
        }
        let preset = page.game.preset_name.clone();
        let id = page.game.id;
        let native = page.screen.native;
        let shell = cx.weak_entity();
        sizes.items_start().child(size_field(
            format!("typed-game-size-{id}-{preset}"),
            ("Type a game size or shape", "1566 × 1080 or 1.45:1"),
            game,
            output,
            page.usable,
            move |text| typed_game_size(text, native),
            move |typed, window, cx| {
                // The window may be gone by now, and then there is nothing to change.
                let _ = shell.update(cx, |shell, cx| {
                    if shell.is_chosen(id, &preset, cx) {
                        shell.choose_size(Side::Game, typed, window, cx);
                    }
                });
            },
        ))
    }

    fn scaling(
        &self,
        page: &Page,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let settings = &page.game.display_settings;
        // At the monitor's own size nothing is scaled. What it would be is shown anyway.
        // A scaling that is not there is not replaced here, as the game would not get another.
        let now = if settings.game_resolution == settings.output_resolution
            && page.can.supports_scaling(settings.scaling_mode)
        {
            shaped_scaling(settings.scaling_mode, &page.can)
        } else {
            settings.scaling_mode
        };
        let modes = SCALING
            .into_iter()
            .filter(|(mode, _)| page.can.supports_scaling(*mode))
            .map(|(mode, label)| {
                segment("scaling", label, mode == now, page.usable, window).press(
                    page.usable,
                    cx.listener(move |shell, _, _, cx| {
                        shell.change_settings(cx, |settings, _, _| DisplaySettings {
                            scaling_mode: mode,
                            ..settings.clone()
                        });
                    }),
                )
            });
        group("scalings", "Scaling").child(div().flex().flex_wrap().gap(px(4.)).children(modes))
    }

    /// Which monitor a game is for, or how large it is when it was not detected.
    fn which_monitor(&self, page: &Page, cx: &mut Context<Self>) -> Select {
        const WIDTH: gpui::Pixels = px(190.);
        if page.unknown_monitor() {
            let now = page.game.display_settings.output_resolution;
            let choices = monitor_sizes(now);
            let chosen = choices.iter().position(|choice| *choice == now);
            let options = choices.iter().map(|choice| size(*choice).into()).collect();
            let choose = cx.listener(move |shell, index: &usize, _, cx| {
                shell.choose_monitor_size(choices[*index], cx);
            });
            let list = select(
                "screen-size",
                "Screen size",
                options,
                chosen,
                WIDTH,
                page.usable,
                choose,
            );
            return list
                .keys(vec![page.game.preset_name.clone()])
                .prefix("Screen");
        }
        let target = target_display(&page.game, &page.displays, page.launch_only);
        let chosen = page
            .displays
            .iter()
            .position(|display| Some(display) == target);
        let names = page
            .displays
            .iter()
            .map(|display| crate::words::monitor_label(display, &page.displays).into());
        let ids: Vec<String> = page
            .displays
            .iter()
            .map(|display| display.id.clone())
            .collect();
        let mut keys = ids.clone();
        keys.push(page.game.preset_name.clone());
        select(
            "monitor",
            "Monitor",
            names.collect(),
            chosen,
            WIDTH,
            page.usable && !page.displays.is_empty(),
            cx.listener(move |shell, index: &usize, window, cx| {
                shell.choose_display(&ids[*index], window, cx);
            }),
        )
        .keys(keys)
        .ask("Choose a monitor")
    }

    fn monitor(&self, page: &Page, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let settings = &page.game.display_settings;
        let rates = rate_choices(
            &page.screen.modes,
            page.screen.signal(settings),
            settings.refresh_rate_millihertz,
        );
        let now = settings.refresh_rate_millihertz;
        let chosen = rates.iter().position(|rate| rate.value == now);
        let labels = rates.iter().map(|rate| rate.label.clone().into()).collect();
        let choose = cx.listener(move |shell, index: &usize, _, cx| {
            let rate = rates[*index].value;
            shell.change_settings(cx, |settings, screen, _| {
                let settings = DisplaySettings {
                    refresh_rate_millihertz: rate,
                    ..settings.clone()
                };
                with_supported_refresh(settings, screen)
            });
        });
        let rates = select(
            "rate",
            "Refresh rate",
            labels,
            chosen,
            px(136.),
            page.usable,
            choose,
        )
        .keys(vec![page.game.preset_name.clone()]);
        let rates = page.can.refresh_rate.then_some(rates);
        let which = self.which_monitor(page, cx);
        let monitor = group("monitors", "Monitor");
        if !page.unknown_monitor() {
            return monitor.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(which)
                    .children(rates),
            );
        }
        let preset = page.game.preset_name.clone();
        let id = page.game.id;
        let shell = cx.weak_entity();
        monitor.items_start().child(size_field(
            format!("typed-screen-size-{id}-{preset}"),
            ("Type a screen size", "or type its size"),
            which,
            rates,
            page.usable,
            typed_size,
            move |typed, _, cx| {
                let _ = shell.update(cx, |shell, cx| {
                    if shell.is_chosen(id, &preset, cx) {
                        shell.choose_monitor_size(typed, cx);
                    }
                });
            },
        ))
    }

    fn vibrance(
        &self,
        page: &Page,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let choices = VibranceChoice::ALL.into_iter().map(|choice| {
            let chosen = choice == page.vibrance_choice;
            segment("vibrance", choice.label(), chosen, page.usable, window).press(
                page.usable,
                cx.listener(move |shell, _, _, cx| shell.choose_vibrance(choice, cx)),
            )
        });
        group("vibrances", "Vibrance").child(div().flex().flex_wrap().gap(px(4.)).children(choices))
    }

    fn custom_vibrance(&self, page: &Page, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let preset = page.game.preset_name.clone();
        let id = page.game.id;
        let current = page.game.display_settings.color_vibrance;
        let shell = cx.weak_entity();
        group("custom-vibrance", "Level")
            .items_start()
            .child(vibrance_field(
                format!("typed-vibrance-{id}-{preset}"),
                "Type a vibrance percentage",
                current,
                page.usable,
                move |typed, _, cx| {
                    let _ = shell.update(cx, |shell, cx| {
                        if shell.is_chosen(id, &preset, cx) {
                            shell.choose_custom_vibrance(typed, cx);
                        }
                    });
                },
            ))
    }

    fn automatic(
        &self,
        page: &Page,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let game = &page.game;
        let rules = &game.automation_rules;
        let programs: Vec<String> = game
            .game
            .executable_matchers
            .iter()
            .map(|program| program.executable_name.clone())
            .collect();
        let id = game.id;
        let model = self.model.clone();
        let conflict = programs
            .iter()
            .find_map(|program| model.read(cx).conflict(Some(id), program));
        let in_front = page.can.follows_front && rules.only_in_front;
        let on_start = if in_front {
            format!("Switch when {} is in front", game.game.name)
        } else {
            format!("Switch when {} starts", game.game.name)
        };
        let on_close = "Put my desktop back when it closes";
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pt(px(13.))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(26.))
                    .gap_y(px(10.))
                    .child(
                        switch("switch-on-start", on_start, rules.apply_on_process_start).press(
                            page.usable,
                            cx.listener(|shell, _, _, cx| {
                                shell.edit(cx, |game| {
                                    let rules = &mut game.automation_rules;
                                    rules.apply_on_process_start = !rules.apply_on_process_start;
                                });
                            }),
                        ),
                    )
                    // In front only, the desktop always comes back.
                    .child(if in_front {
                        switch(
                            "wait-before-switching",
                            "Wait a few seconds when I change windows",
                            rules.wait_before_switching,
                        )
                        .press(
                            page.usable,
                            cx.listener(|shell, _, _, cx| {
                                shell.edit(cx, |game| {
                                    let rules = &mut game.automation_rules;
                                    rules.wait_before_switching = !rules.wait_before_switching;
                                });
                            }),
                        )
                    } else {
                        switch(
                            "restore-on-close",
                            on_close,
                            rules.restore_on_final_process_exit,
                        )
                        .press(
                            page.usable,
                            cx.listener(|shell, _, _, cx| {
                                shell.edit(cx, |game| {
                                    let rules = &mut game.automation_rules;
                                    rules.restore_on_final_process_exit =
                                        !rules.restore_on_final_process_exit;
                                });
                            }),
                        )
                    }),
            )
            .when(
                page.can.physical_switching
                    && page.can.snapshot_restoration
                    && (game.game.steam_app_id.is_some()
                        || game.game.launch.is_some()
                        || game.game.launcher.is_some()),
                |panel| {
                    panel.child(
                        switch(
                            "switch-before-launch",
                            "Switch before launching",
                            rules.switch_before_launching,
                        )
                        .press(
                            page.usable,
                            cx.listener(|shell, _, _, cx| {
                                shell.edit(cx, |game| {
                                    let rules = &mut game.automation_rules;
                                    rules.switch_before_launching = !rules.switch_before_launching;
                                })
                            }),
                        ),
                    )
                },
            )
            .children(page.can.follows_front.then(|| when(page, window, cx)))
            .child(
                group(
                    "programs",
                    if programs.len() > 1 {
                        "Programs"
                    } else {
                        "Program"
                    },
                )
                .items_start()
                .child(div().flex_1().min_w_0().child(programs_field(
                    format!("programs-{id}"),
                    model.clone(),
                    programs,
                    game.game.steam_app_id,
                    page.usable,
                    move |programs, _, cx| {
                        model.update(cx, |model, cx| model.set_programs(id, programs, cx))
                    },
                ))),
            )
            .children(conflict.map(|message| {
                strip("program-conflict", rgb(BAD))
                    .role(Role::Note)
                    .aria_label(message.clone())
                    .child(message)
            }))
    }

    fn edit(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut GameProfile)) {
        self.model.update(cx, |model, cx| model.edit(change, cx));
    }
}

fn hdr(page: &Page, window: &Window, cx: &Context<Shell>) -> impl IntoElement + use<> {
    let choices = [
        (None, "Unchanged"),
        (Some(true), "On"),
        (Some(false), "Off"),
    ];
    let choices = choices.into_iter().map(|(value, label)| {
        let chosen = page.game.display_settings.hdr == value;
        segment("hdr", label, chosen, page.usable, window).press(
            page.usable,
            cx.listener(move |shell, _, _, cx| {
                shell.edit(cx, |game| game.display_settings.hdr = value);
            }),
        )
    });
    group("hdr", "HDR").child(div().flex().flex_wrap().gap(px(4.)).children(choices))
}

/// When a game has its settings: for as long as it runs, or only while someone is in it.
fn when(page: &Page, window: &Window, cx: &Context<Shell>) -> impl IntoElement + use<> {
    let now = page.game.automation_rules.only_in_front;
    let choices = [(false, "While it runs"), (true, "While it’s in front")];
    let choices = choices.into_iter().map(|(in_front, label)| {
        segment("when", label, in_front == now, page.usable, window).press(
            page.usable,
            cx.listener(move |shell, _, _, cx| {
                shell.edit(cx, |game| game.automation_rules.only_in_front = in_front);
            }),
        )
    });
    group("when", "Settings on").child(div().flex().flex_wrap().gap(px(4.)).children(choices))
}

/// What was done, and what can be done next. The buttons stay where they are, whatever it says.
fn foot(said: &'static str, actions: Div) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .px(px(20.))
        .py(px(11.))
        .border_t_1()
        .border_color(rgb(LINE))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(rgb(SOFT))
                .child(text!(said)),
        )
        .child(actions.flex().flex_none().gap(px(8.)))
}

fn for_the_screen(id: Uuid, can_test: bool, cx: &Context<Shell>) -> Div {
    div()
        .child(foot_outlined("preview", "Preview").press(
            can_test,
            cx.listener(move |shell, _, window, cx| shell.ask(About::Preview(id), window, cx)),
        ))
        .child(foot_outlined("test", "Test for 15 seconds").press(
            can_test,
            cx.listener(|shell, _, _, cx| shell.model.update(cx, Model::test)),
        ))
}

fn choose_target(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    let model = shell.model.clone();
    let Some(id) = model.read(cx).selected().map(|p| p.id) else {
        return;
    };
    let choice = super::programs::pick_launch_program(model.read(cx), window, cx);
    cx.spawn(async move |_, cx| {
        let result = choice.await;
        model.update(cx, |model, cx| match result {
            Ok(Some(program)) => model.set_launch_program(id, program, cx),
            Ok(None) => {}
            Err(error) => model.complain(error, cx),
        });
    })
    .detach();
}

fn program_fields(
    page: &Page,
    model: &gpui::Entity<Model>,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Div {
    use super::text_field::{TextField, TextFieldEvent};
    let mut fields = div().flex().flex_col().gap(px(8.));
    let Some(target) = &page.game.game.launch else {
        return fields;
    };
    let id = page.game.id;
    let name = target
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    fields = fields.child(
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(div().min_w_0().truncate().child(text!(name)))
            .child(
                foot_outlined("change-program", "Change program")
                    .press(page.usable, cx.listener(choose_click)),
            ),
    );
    if !page.usable {
        return fields;
    }
    for (index, value) in target.arguments.iter().enumerate() {
        let key =
            gpui::SharedString::from(format!("argument-{id}-{}-{index}", target.arguments.len()));
        let model = model.clone();
        let state = window.use_keyed_state(key, cx, |_, cx| {
            let field = cx.new(|cx| {
                let mut field =
                    TextField::new(format!("Argument {}", index + 1), "Launch argument", cx);
                field.set_text(value.clone(), cx);
                field
            });
            cx.subscribe(&field, move |_, field, event, cx| {
                if *event == TextFieldEvent::Changed {
                    let text = field.read(cx).text().to_owned();
                    model.update(cx, |model, cx| {
                        model.edit_game(
                            id,
                            |profile| {
                                if let Some(value) = profile
                                    .game
                                    .launch
                                    .as_mut()
                                    .and_then(|t| t.arguments.get_mut(index))
                                {
                                    *value = text;
                                }
                            },
                            cx,
                        )
                    });
                }
            })
            .detach();
            field
        });
        let field = state.read(cx).clone();
        fields = fields.child(
            div()
                .flex()
                .gap(px(8.))
                .child(div().flex_1().child(field))
                .child(
                    outlined(
                        ("remove-argument", index),
                        format!("Remove argument {}", index + 1),
                    )
                    .press(
                        true,
                        cx.listener(move |shell, _, _, cx| {
                            shell.edit(cx, |p| {
                                if let Some(target) = &mut p.game.launch
                                    && index < target.arguments.len()
                                {
                                    target.arguments.remove(index);
                                }
                            });
                        }),
                    ),
                ),
        );
    }
    fields.child(link("add-argument", "Add argument", SOFT).press(
        true,
        cx.listener(|shell, _, _, cx| {
            shell.edit(cx, |p| {
                if let Some(target) = &mut p.game.launch {
                    target.arguments.push(String::new());
                }
            });
        }),
    ))
}

fn choose_click(shell: &mut Shell, _: &ClickEvent, window: &mut Window, cx: &mut Context<Shell>) {
    choose_target(shell, window, cx)
}

fn copy_button(
    id: &'static str,
    label: &'static str,
    options: Option<String>,
    cx: &Context<Shell>,
) -> Stateful<Div> {
    foot_outlined(id, label).press(
        options.is_some(),
        cx.listener(move |shell, _, _, cx| {
            if let Some(options) = &options {
                shell.copy(options.clone(), cx);
            }
        }),
    )
}

fn foot_outlined(id: &'static str, label: &'static str) -> Stateful<Div> {
    outlined(id, label).px(px(13.)).py(px(8.))
}

fn foot_primary(id: &'static str, label: &'static str) -> Stateful<Div> {
    primary(id, label).px(px(14.)).py(px(9.))
}

/// What to paste into Steam, where the screen itself is never switched.
fn launch_options(
    name: &str,
    options: &Result<String, AppError>,
    dynamic: bool,
    cx: &gpui::App,
) -> Div {
    let command = div()
        .debug_selector(|| "launch-options".into())
        .px(px(11.))
        .py(px(9.))
        .rounded(px(5.))
        .bg(rgb(RAIL));
    let command = match options {
        Ok(options) => command
            .font_family(theme::code_font(cx))
            .text_size(px(12.))
            .child(text!(options.clone())),
        Err(error) => command.text_color(rgb(BAD)).child(text!(explain(error))),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .pt(px(13.))
        .border_t_1()
        .border_color(rgb(LINE))
        .children(options.is_ok().then(|| {
            text!(if dynamic {
                format!("Paste this once into {name}’s launch options in Steam")
            } else {
                format!("Paste this into {name}’s launch options in Steam after each change")
            })
        }))
        .child(command)
}

fn head(page: &Page, cx: &Context<Shell>) -> impl IntoElement + use<> {
    let id = page.game.id;
    let paused = page.game.paused();
    let label = if page.game.presets.is_empty() {
        "Presets".to_owned()
    } else {
        format!("Presets · {}", page.game.preset_name)
    };
    let presets = link("presets", label, SOFT)
        .max_w(px(155.))
        .truncate()
        .press(
            page.usable,
            cx.listener(|shell, _, window, cx| shell.open_presets(window, cx)),
        );
    // Where games are not watched there is nothing to pause.
    let pause = page.can.physical_switching.then(|| {
        link("pause-game", pause_label(paused), SOFT).press(
            page.usable,
            cx.listener(move |shell, _, _, cx| {
                shell
                    .model
                    .update(cx, |model, cx| model.set_paused(id, !paused, cx));
            }),
        )
    });
    div()
        .flex()
        .items_baseline()
        .justify_between()
        .gap(px(12.))
        .child(heading(page.game.game.name.clone()).min_w_0())
        .child(
            div()
                .flex()
                .flex_none()
                .gap(px(16.))
                .child(presets)
                .children(pause)
                .child(link("remove-game", "Remove game", SOFT).press(
                    page.usable,
                    cx.listener(move |shell, _, window, cx| {
                        shell.ask(About::Removal(id), window, cx);
                    }),
                )),
        )
}

/// A line of controls with their name in front. What is typed or open in it lasts as long as `id`.
fn group(id: &'static str, name: &'static str) -> Stateful<Div> {
    group_with_width(id, name, LABELS)
}

fn group_with_width(id: &'static str, name: &'static str, width: gpui::Pixels) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(name)
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .w(width)
                .min_h(px(34.))
                .flex_none()
                .text_color(rgb(SOFT))
                .child(name),
        )
}

/// Small print below a line of controls.
fn note_below() -> Div {
    div()
        .ml(LABELS + px(12.))
        .mt(px(-3.))
        .flex()
        .flex_wrap()
        .gap_x(px(4.))
        .text_size(px(12.))
        .text_color(rgb(SOFT))
}

/// What to do about black bars where nothing on the computer decides about them. Keeps its place
/// while it is hidden, so that nothing below it moves.
fn monitor_stretches(shown: bool) -> impl IntoElement {
    const ABOUT: &str = "Your monitor does the stretching. If you see black bars, change the aspect ratio in its own menu.";
    let note = note_below().debug_selector(|| "monitor-stretches".into());
    if shown {
        note.child(text!(ABOUT))
    } else {
        note.invisible().child(ABOUT)
    }
}

/// What happens to the rest of the desktop during the game.
fn desktop_options(page: &Page, cx: &Context<Shell>) -> Option<impl IntoElement + use<>> {
    const SCALE: &str = "Only matters on a desktop that is larger than 100%. A game may then get fewer pixels than its size.";
    const OTHERS: &str =
        "They come back when it closes. Windows on them move to the game’s monitor.";
    let settings = &page.game.display_settings;
    // Nothing to turn off, unless that is why there is only one now.
    let others = page.displays.len() > 1 || settings.turn_off_other_monitors;
    let scale = page.can.desktop_scale.then(|| {
        let keep = switch(
            "keep-scale",
            "Keep my desktop’s scale during the game",
            settings.keep_desktop_scale,
        );
        desktop_option(page, keep, SCALE, cx, |settings| {
            settings.keep_desktop_scale = !settings.keep_desktop_scale;
        })
    });
    let others = (page.can.other_monitors_off && others).then(|| {
        let off = switch(
            "other-monitors-off",
            "Turn off my other monitors during the game",
            settings.turn_off_other_monitors,
        );
        desktop_option(page, off, OTHERS, cx, |settings| {
            settings.turn_off_other_monitors = !settings.turn_off_other_monitors;
        })
    });
    if scale.is_none() && others.is_none() {
        return None;
    }
    let options = div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(7.))
        .min_w_0()
        .children(others)
        .children(scale);
    Some(group("desktop", "Desktop").items_start().child(options))
}

fn desktop_option(
    page: &Page,
    switch: Stateful<Div>,
    about: &'static str,
    cx: &Context<Shell>,
    change: fn(&mut DisplaySettings),
) -> impl IntoElement + use<> {
    let switch = switch.aria_description(about).press(
        page.usable,
        cx.listener(move |shell, _, _, cx| {
            shell.edit(cx, |game| change(&mut game.display_settings));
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
                .child(text!(id = about, about)),
        )
}

/// What stretching needs, and a switch for it where Stretched X can turn it on. `driver` also says
/// whether it is on already. Keeps its place while it is hidden, so that nothing below it moves.
fn stretch_note(
    shown: bool,
    driver: Option<(GpuVendor, bool)>,
    page: &Page,
    cx: &Context<Shell>,
) -> impl IntoElement + use<> {
    const NEEDED: &str = "Stretch needs full-screen scaling turned on in your graphics driver.";
    const HOW: &str = "Show me how";
    let note = note_below().debug_selector(|| "stretch-help".into());
    if let Some((vendor, already_on)) = driver {
        return note.child(driver_scaling(shown, vendor, already_on, page, cx));
    }
    if shown {
        note.child(text!(NEEDED)).child(stretch_help(HOW, cx))
    } else {
        // Without a name and a role, screen readers pass over it too.
        note.invisible().child(NEEDED).child(HOW)
    }
}

fn stretch_help(label: &'static str, cx: &Context<Shell>) -> impl IntoElement + use<> {
    link("show-stretch-help", label, INK).press(
        true,
        cx.listener(|shell, _, window, cx| shell.ask(About::Stretching, window, cx)),
    )
}

/// Lets Stretched X change the driver's setting for a game, beside the way to do it by hand.
fn driver_scaling(
    shown: bool,
    vendor: GpuVendor,
    already_on: bool,
    page: &Page,
    cx: &Context<Shell>,
) -> impl IntoElement + use<> {
    const TURN_ON: &str = "Turn on full-screen scaling";
    const UNTRIED: &str = "This is experimental on AMD: we have no AMD card to try it on. If you have one, please say whether it works.";
    const MANUALLY: &str = "Change manually";
    const REPORT: &str = "Tell us how it went";
    let vendor_name = vendor_name(vendor);
    let needed = if already_on {
        format!("This is already on in your {vendor_name} driver, so nothing has to change there.")
    } else {
        format!(
            "Stretch needs this in your {vendor_name} driver. Your own setting comes back with your desktop."
        )
    };
    let untried = vendor == GpuVendor::Amd;
    let first = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(14.))
        .text_size(px(13.))
        .text_color(rgb(INK));
    let about = div().ml(px(48.)).flex().flex_col().items_start();
    let lines = div().flex().flex_col().gap(px(2.)).min_w_0().mt(px(3.));
    if !shown {
        // Without a name and a role, screen readers pass over it too.
        let switch = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(div().flex_none().w(px(38.)).h(px(22.)))
            .child(div().min_w_0().child(TURN_ON));
        return lines
            .invisible()
            .child(first.child(switch).child(MANUALLY))
            .child(
                about
                    .child(needed)
                    .when(untried, |about| about.child(UNTRIED).child(REPORT)),
            );
    }
    let on = page.game.display_settings.use_driver_scaling;
    let turn_on = switch("use-driver-scaling", TURN_ON, on)
        .aria_description(if untried {
            format!("{needed} {UNTRIED}")
        } else {
            needed.clone()
        })
        .press(
            page.usable,
            cx.listener(|shell, _, _, cx| {
                shell.edit(cx, |game| {
                    let settings = &mut game.display_settings;
                    settings.use_driver_scaling = !settings.use_driver_scaling;
                });
            }),
        );
    let report = || {
        link("report-amd", REPORT, INK)
            .press(true, |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                cx.open_url(AMD_REPORT)
            })
    };
    lines
        .child(first.child(turn_on).child(stretch_help(MANUALLY, cx)))
        .child(
            about
                .child(text!(needed))
                .when(untried, |about| about.child(text!(UNTRIED)).child(report())),
        )
}

/// Explains that color vibrance is changed in the graphics driver and restored afterwards. Keeps
/// its place while vibrance is left unchanged, so that nothing below it moves.
fn vibrance_note(shown: bool, vendor: GpuVendor) -> impl IntoElement {
    const UNTRIED: &str = "Experimental on AMD: we have no AMD card to try it on.";
    const REPORT: &str = "Tell us how it went";
    let about = format!(
        "Changed in your {} driver. Your own setting comes back with your desktop.",
        vendor_name(vendor)
    );
    let untried = vendor == GpuVendor::Amd;
    let note = note_below().debug_selector(|| "vibrance-help".into());
    if !shown {
        return note
            .invisible()
            .child(about)
            .when(untried, |note| note.child(UNTRIED).child(REPORT));
    }
    let report = || {
        link("report-amd-vibrance", REPORT, INK)
            .press(true, |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                cx.open_url(AMD_REPORT)
            })
    };
    note.child(text!(about))
        .when(untried, |note| note.child(text!(UNTRIED)).child(report()))
}

/// The monitor with the game's picture on it, and what that means in words.
fn stage(
    settings: &DisplaySettings,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let words = picture(settings);
    let (game, output) = (settings.game_resolution, settings.output_resolution);
    let shape = output.width as f32 / output.height as f32;
    let width = MONITOR.0.min(MONITOR.1 * shape);
    let facts = words.facts.into_iter().enumerate();
    let facts = facts.map(|(index, fact)| div().child(text!(id = ("fact", index), fact)));
    div()
        .flex()
        .items_center()
        .gap(px(18.))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(px(MONITOR.0) + BEZEL * 2. + px(2.))
                .h(px(MONITOR.1) + BEZEL * 2. + px(2.))
                .child(
                    div()
                        .border_1()
                        .border_color(rgb(EDGE))
                        .rounded(px(4.))
                        .bg(rgb(0x101111))
                        .p(BEZEL)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .overflow_hidden()
                                .w(px(width))
                                .h(px(width / shape))
                                .bg(rgb(0))
                                .child(shown_picture(
                                    game,
                                    settings.color_vibrance,
                                    words.frame,
                                    window,
                                    cx,
                                )),
                        ),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(18.))
                        .line_height(relative(1.28))
                        .font_weight(STRONG)
                        .child(text!(words.sentence)),
                )
                .child(
                    div()
                        .mt(px(8.))
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .text_color(rgb(SOFT))
                        .children(facts),
                ),
        )
}

type Share = (f32, f32);

/// The test card at the picture's share of the monitor. It moves there from where it was.
fn shown_picture(
    game: Resolution,
    vibrance: Option<u8>,
    share: Share,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    struct Move {
        from: Share,
        to: Share,
        /// What is on the screen right now.
        now: Rc<Cell<Share>>,
        count: usize,
    }
    let state = window.use_keyed_state("picture", cx, |_, _| Move {
        from: share,
        to: share,
        now: Rc::new(Cell::new(share)),
        count: 0,
    });
    let (from, now, count) = state.update(cx, |state, _| {
        if state.to != share {
            state.from = state.now.get();
            state.to = share;
            state.count += 1;
        }
        (state.from, state.now.clone(), state.count)
    });
    let (width, height) = (game.width as f32, game.height as f32);
    let card = canvas(
        |_, _, _| (),
        move |area, (), window, _| card::paint(area, width, height, vibrance, window),
    )
    .size_full();
    let picture = div()
        .debug_selector(|| "picture".into())
        .flex_none()
        .child(card);
    if count == 0 {
        return picture
            .w(relative(share.0))
            .h(relative(share.1))
            .into_any_element();
    }
    let slowing_down = |part: f32| 1. - (1. - part.min(1.)).powi(4);
    let animation = Animation::new(CHANGE).with_easing(slowing_down);
    let between = |from: f32, to: f32, part: f32| from + (to - from) * part;
    picture
        .with_animation(("picture", count), animation, move |picture, part| {
            let shown = (
                between(from.0, share.0, part),
                between(from.1, share.1, part),
            );
            now.set(shown);
            picture.w(relative(shown.0)).h(relative(shown.1))
        })
        .into_any_element()
}

/// What a page says that has nothing else to show.
fn in_the_middle(title: &'static str, about: &'static str) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .text_center()
        .child(heading(title).text_size(px(22.)))
        .child(
            div()
                .max_w(px(330.))
                .text_color(rgb(SOFT))
                .child(text!(about)),
        )
}

fn no_games(launch_only: bool, cx: &Context<Shell>) -> impl IntoElement + use<> {
    let invitation = if launch_only {
        "Choose an installed game or a program to run with Gamescope."
    } else {
        "Add a game from any launcher. Stretched X changes your screen when it starts and puts it back when it closes."
    };
    in_the_middle("No games yet", invitation).child(
        primary("add-first-game", "Add game")
            .mt(px(12.))
            .px(px(14.))
            .py(px(9.))
            .press(
                true,
                cx.listener(|shell, _, window, cx| shell.open_add_game(window, cx)),
            ),
    )
}

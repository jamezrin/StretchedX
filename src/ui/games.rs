//! The list of games.

use std::sync::Arc;

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Image, ImageFormat, IntoElement as _, RenderImage,
    Rgba, Role, SharedString, Window, div, img, prelude::*, px, rgb,
};

use super::{
    controls::{Press, TILE, TILE_CORNER, button, link, row, scroll_area, tile},
    shell::{Menu, Page, Shell},
    theme::{self, EDGE, INK, RAIL, RAISE, SIGNAL, SOFT, STRONG},
    title_bar::{RAIL_WIDTH, corner},
};
use crate::words::{game_detail, missing};

const HOVER: u32 = 0x2a2d2e;
/// Dark enough for a white letter.
const TILES: [u32; 10] = [
    0xb5452c, 0x8f5f10, 0x8a2f35, 0x2f5d73, 0x6b5f49, 0x3b6b4a, 0x5b2d2d, 0x5a6b6a, 0x7a2323,
    0x5561c9,
];

/// The game's picture. Without one, the first letter of its name stands for it on a tile. The colour
/// of that comes from the name too, so a game looks the same wherever it is listed.
pub fn picture_of(name: &str, picture: Option<&Arc<RenderImage>>) -> AnyElement {
    match picture {
        Some(picture) => img(picture.clone())
            .debug_selector(|| format!("picture-{name}"))
            .flex_none()
            .size(TILE)
            .rounded(TILE_CORNER)
            .into_any_element(),
        None => tile(name, tile_colour(name)).into_any_element(),
    }
}

/// Reads a PNG or a JPEG file.
pub fn decode(file: &[u8], cx: &App) -> Option<Arc<RenderImage>> {
    let format = if file.starts_with(b"\x89PNG") {
        ImageFormat::Png
    } else {
        ImageFormat::Jpeg
    };
    let image = Image::from_bytes(format, file.to_vec());
    let image = image.to_image_data(cx.svg_renderer());
    image
        .inspect_err(|error| tracing::warn!(%error, "could not read a picture"))
        .ok()
}

fn tile_colour(name: &str) -> Rgba {
    let sum: usize = name.bytes().map(usize::from).sum();
    rgb(TILES[sum % TILES.len()])
}

/// A name with something about it below.
pub fn two_lines(
    name: impl Into<SharedString>,
    about: impl Into<SharedString>,
    colour: Rgba,
) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .child(div().truncate().font_weight(STRONG).child(name.into()))
        .child(
            div()
                .truncate()
                .text_size(px(11.5))
                .text_color(colour)
                .child(about.into()),
        )
}

impl Shell {
    pub(super) fn game_list(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let open = model
            .selected()
            .filter(|_| self.page() == Page::Game)
            .map(|game| game.id);
        let details = model.profiles().iter().map(|game| {
            let detail = model
                .status()
                .map(|status| game_detail(game, status, model.running()));
            let paused = model.watches() && game.paused();
            let picture = picture_of(&game.game.name, model.picture(game.id));
            (game.id, game.game.name.clone(), picture, detail, paused)
        });
        let details: Vec<_> = details.collect();
        let can_add = model.ready()
            && model
                .status()
                .is_some_and(|status| missing(status).is_none());
        let has_update = model.update_state().release().is_some();
        let rows = details.into_iter().enumerate();
        let rows = rows.map(|(index, (id, name, picture, detail, paused))| {
            let (about, colour) = detail.map_or_else(
                || (String::new(), rgb(SOFT)),
                |detail| (detail.text, theme::tone(detail.tone)),
            );
            row(("game", index), name.clone())
                .role(Role::Tab)
                .aria_selected(open == Some(id))
                .aria_description(about.clone())
                .gap(px(9.))
                .px(px(8.))
                .py(px(7.))
                .when(paused, |row| row.text_color(rgb(SOFT)))
                .map(|row| {
                    if open == Some(id) {
                        row.bg(rgb(RAISE))
                    } else {
                        row.hover(|style| style.bg(rgb(HOVER)))
                    }
                })
                .child(picture)
                .child(two_lines(name, about, colour))
                .press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.model.update(cx, |model, cx| model.select(id, cx));
                        shell.open(Page::Game, window, cx);
                    }),
                )
                .on_aux_click(cx.listener(move |shell, click: &ClickEvent, window, cx| {
                    if click.is_right_click() {
                        shell.open_menu(Menu::Game(id, click.position()), window, cx);
                    }
                }))
                .into_any_element()
        });
        let rows = rows.collect();
        let games = scroll_area("games", &self.games_scroll, rows, window, cx, |games| {
            games.role(Role::TabList).aria_label("Your games")
        });
        div()
            .w(RAIL_WIDTH)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .px(px(8.))
            .pt(px(6.))
            .pb(px(12.))
            .bg(rgb(RAIL))
            .rounded_bl(corner(window))
            .child(games)
            .child(
                button("add-game", "Add game")
                    .flex_none()
                    .justify_center()
                    .mt(px(6.))
                    .p(px(8.))
                    .rounded(px(5.))
                    .border_1()
                    .border_dashed()
                    .border_color(rgb(EDGE))
                    .text_color(rgb(SOFT))
                    .hover(|style| style.text_color(rgb(INK)))
                    .child("Add game")
                    .press(
                        can_add,
                        cx.listener(|shell, _, window, cx| shell.open_add_game(window, cx)),
                    ),
            )
            .child(div().flex_1().min_h(px(12.)))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .px(px(8.))
                    .child(link("settings", "Settings", INK).press(
                        true,
                        cx.listener(|shell, _, window, cx| {
                            shell.open(Page::Settings, window, cx);
                        }),
                    ))
                    .when(has_update, |row| {
                        row.child(link("update-available", "Update", SIGNAL).press(
                            true,
                            cx.listener(|shell, _, window, cx| {
                                shell.open(Page::Settings, window, cx);
                            }),
                        ))
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::rgb;

    use super::{TILES, tile_colour};

    #[test]
    fn a_games_colour_comes_from_its_name() {
        // 82 + 117 + 115 + 116 = 430
        assert_eq!(tile_colour("Rust"), rgb(0xb5452c));
        assert_eq!(tile_colour("Rusu"), rgb(0x8f5f10));
    }

    #[test]
    fn a_white_letter_is_readable_on_every_tile() {
        for tile in TILES {
            let channel = |shift: u32| {
                let value = f64::from(tile >> shift & 0xff) / 255.;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            let light = 0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0);
            assert!(1.05 / (light + 0.05) >= 4.5, "{tile:06x}");
        }
    }
}

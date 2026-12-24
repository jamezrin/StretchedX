//! The list of games.

use gpui::{Context, IntoElement as _, Rgba, Role, Window, div, prelude::*, px, rgb};
use uuid::Uuid;

use super::{
    controls::{Press, button, link, row, scroll_area, tile},
    shell::{Page, Shell},
    theme::{self, EDGE, INK, RAIL, RAISE, SOFT, STRONG},
    title_bar::RAIL_WIDTH,
};
use crate::words::{Tone, game_detail};

const HOVER: u32 = 0x2a2d2e;
/// Dark enough for a white letter.
const TILES: [u32; 10] = [
    0xb5452c, 0x8f5f10, 0x8a2f35, 0x2f5d73, 0x6b5f49, 0x3b6b4a, 0x5b2d2d, 0x5a6b6a, 0x7a2323,
    0x5561c9,
];

/// A game keeps its colour whatever happens to the other games.
pub fn tile_colour(id: Uuid) -> Rgba {
    let sum: usize = id.as_bytes().iter().map(|byte| usize::from(*byte)).sum();
    rgb(TILES[sum % TILES.len()])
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
            (game.id, game.game.name.clone(), detail)
        });
        let details: Vec<_> = details.collect();
        let rows = details.into_iter().enumerate();
        let rows = rows.map(|(index, (id, name, detail))| {
            let about = detail.as_ref().map(|detail| detail.text.clone());
            row(("game", index), name.clone())
                .role(Role::Tab)
                .aria_selected(open == Some(id))
                .aria_description(about.unwrap_or_default())
                .gap(px(9.))
                .px(px(8.))
                .py(px(7.))
                .map(|row| {
                    if open == Some(id) {
                        row.bg(rgb(RAISE))
                    } else {
                        row.hover(|style| style.bg(rgb(HOVER)))
                    }
                })
                .child(tile(&name, tile_colour(id)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().font_weight(STRONG).child(name))
                        .children(detail.map(|detail| {
                            div()
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(match detail.tone {
                                    Tone::Quiet => rgb(SOFT),
                                    tone => theme::tone(tone),
                                })
                                .child(detail.text)
                        })),
                )
                .press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.model.update(cx, |model, cx| model.select(id, cx));
                        shell.open(Page::Game, window, cx);
                    }),
                )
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
                    .press(self.model.read(cx).ready(), |_, _, _| {}),
            )
            .child(div().flex_1().min_h(px(12.)))
            .child(
                div()
                    .flex()
                    .px(px(8.))
                    .child(link("settings", "Settings", INK).press(
                        true,
                        cx.listener(|shell, _, window, cx| {
                            shell.open(Page::Settings, window, cx);
                        }),
                    )),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::rgb;
    use uuid::Uuid;

    use super::{TILES, tile_colour};

    #[test]
    fn a_games_colour_comes_from_its_own_number_alone() {
        let colour = |id: u128| tile_colour(Uuid::from_u128(id));

        assert_eq!(colour(3), rgb(0x2f5d73));
        assert_eq!(colour(3 << 64), rgb(0x2f5d73));
        assert_eq!(colour(14), rgb(0x6b5f49));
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

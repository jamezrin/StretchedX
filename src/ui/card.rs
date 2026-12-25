//! The television test card, which shows what happens to a picture's shape and color vibrance.

use gpui::{Bounds, PathBuilder, Pixels, Point, Window, fill, point, px, rgb, size};

const GROUND: u32 = 0x55595a;
const GRID: u32 = 0x8b9190;
const DISC: u32 = 0x3a3d3e;
const WHITE: u32 = 0xf3f4f0;
const BARS: [u32; 7] = [
    0xc4c4c4, 0xc2bd2a, 0x2fb9bb, 0x35b04a, 0xb646b2, 0xb93a34, 0x3a48b5,
];

/// Shifts a 24-bit RGB colour's chroma the way Digital Vibrance does (`50` is neutral, `0` is
/// grayscale, `100` is maximum boost).
pub fn vibrant_colour(colour: u32, vibrance: Option<u8>) -> u32 {
    let Some(level) = vibrance.filter(|level| *level != 50) else {
        return colour;
    };
    let level = f32::from(level.min(100));
    let factor = if level < 50. {
        level / 50.
    } else {
        1. + (level - 50.) / 50. * 1.2
    };
    let [r, g, b] = [
        ((colour >> 16) & 0xff) as f32,
        ((colour >> 8) & 0xff) as f32,
        (colour & 0xff) as f32,
    ];
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let boost = |channel: f32| (luma + (channel - luma) * factor).round().clamp(0., 255.) as u32;
    (boost(r) << 16) | (boost(g) << 8) | boost(b)
}

/// Draws a card of `width` by `height` over all of `area`, stretched when their shapes differ.
pub fn paint(
    area: Bounds<Pixels>,
    width: f32,
    height: f32,
    vibrance: Option<u8>,
    window: &mut Window,
) {
    let card = Card {
        area,
        across: f32::from(area.size.width) / width,
        down: f32::from(area.size.height) / height,
    };
    let (x, y, unit) = (width / 2., height / 2., height / 9.);

    window.paint_quad(fill(area, rgb(GROUND)));
    let columns = (width / unit).ceil() as usize;
    for column in 0..columns {
        let left = x % unit + column as f32 * unit;
        card.block((left - 1., 0.), (2., height), GRID, window);
    }
    for row in 0..=9 {
        let top = row as f32 * unit;
        card.block((0., top - 1.), (width, 2.), GRID, window);
    }

    let radius = unit * 4.;
    card.shape(&circle(x, y, radius), PathBuilder::fill(), DISC, window);
    let bar = radius * 2. / BARS.len() as f32;
    for (index, colour) in BARS.into_iter().enumerate() {
        let colour = vibrant_colour(colour, vibrance);
        let left = index as f32 * bar - radius;
        // The outer ends follow the circle.
        let steps = (0..=8).map(|step| left + bar * step as f32 / 8.);
        let half = |at: f32| (radius * radius - at * at).max(0.).sqrt().min(unit);
        let top = steps.clone().map(|at| (x + at, y - half(at)));
        let bottom = steps.rev().map(|at| (x + at, y + half(at)));
        let outline: Vec<(f32, f32)> = top.chain(bottom).collect();
        card.shape(&outline, PathBuilder::fill(), colour, window);
    }

    card.ring(x, y, radius, 9., window);
    let corner = unit * 1.2;
    for left in [corner, width - corner] {
        for top in [corner, height - corner] {
            card.ring(left, top, unit * 0.85, 6., window);
        }
    }
    for top in [y - unit * 2.6, y + unit * 1.3] {
        card.block((x - 3.5, top), (7., unit * 1.3), WHITE, window);
    }
}

struct Card {
    area: Bounds<Pixels>,
    across: f32,
    down: f32,
}

impl Card {
    fn place(&self, (x, y): (f32, f32)) -> Point<Pixels> {
        self.area.origin + point(px(x * self.across), px(y * self.down))
    }

    /// A rectangle. Lines stay visible on a small card.
    fn block(&self, at: (f32, f32), by: (f32, f32), colour: u32, window: &mut Window) {
        let by = size(
            px((by.0 * self.across).max(0.6)),
            px((by.1 * self.down).max(0.6)),
        );
        window.paint_quad(fill(Bounds::new(self.place(at), by), rgb(colour)));
    }

    fn shape(
        &self,
        outline: &[(f32, f32)],
        mut path: PathBuilder,
        colour: u32,
        window: &mut Window,
    ) {
        let outline: Vec<Point<Pixels>> = outline.iter().map(|at| self.place(*at)).collect();
        path.add_polygon(&outline, true);
        if let Ok(path) = path.build() {
            window.paint_path(path, rgb(colour));
        }
    }

    fn ring(&self, x: f32, y: f32, radius: f32, width: f32, window: &mut Window) {
        let width = (width * self.across.min(self.down)).max(0.8);
        let path = PathBuilder::stroke(px(width));
        self.shape(&circle(x, y, radius), path, WHITE, window);
    }
}

fn circle(x: f32, y: f32, radius: f32) -> Vec<(f32, f32)> {
    (0..72)
        .map(|step| (step as f32 * 5.).to_radians())
        .map(|angle| (x + radius * angle.cos(), y + radius * angle.sin()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channels(colour: u32) -> [u32; 3] {
        [(colour >> 16) & 0xff, (colour >> 8) & 0xff, colour & 0xff]
    }

    fn spread(colour: u32) -> u32 {
        let rgb = channels(colour);
        rgb.into_iter().max().unwrap() - rgb.into_iter().min().unwrap()
    }

    #[test]
    fn vibrance_leaves_neutral_and_gray_alone_and_scales_colour_bars() {
        for colour in BARS {
            assert_eq!(vibrant_colour(colour, None), colour);
            assert_eq!(vibrant_colour(colour, Some(50)), colour);
        }
        // The first bar is neutral gray, so vibrance never tints it.
        assert_eq!(vibrant_colour(BARS[0], Some(0)), BARS[0]);
        assert_eq!(vibrant_colour(BARS[0], Some(100)), BARS[0]);

        for colour in &BARS[1..] {
            assert_eq!(spread(vibrant_colour(*colour, Some(0))), 0);
            assert!(spread(vibrant_colour(*colour, Some(100))) > spread(*colour));
        }
    }
}

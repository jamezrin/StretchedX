//! The mockup's colours and typeface.

use std::borrow::Cow;

use gpui::{App, FontWeight, Pixels, Rgba, px, rgb};

use crate::words::Tone;

pub const RAIL: u32 = 0x1f2122;
pub const PANEL: u32 = 0x292c2d;
pub const RAISE: u32 = 0x373b3c;
pub const LINE: u32 = 0x4a4f50;
pub const EDGE: u32 = 0x7d8584;
pub const INK: u32 = 0xf3f4f0;
/// Text on a surface in the colour of text.
pub const ON_INK: u32 = 0x1b1d1e;
pub const SOFT: u32 = 0xb4bbb9;
pub const SIGNAL: u32 = 0xf0c93a;
pub const SIGNAL_INK: u32 = 0x221c05;
pub const OK: u32 = 0x7fd49a;
pub const BAD: u32 = 0xff9a86;
/// What Windows itself uses.
#[cfg(not(target_os = "linux"))]
pub const CLOSE: u32 = 0xc42b1c;

pub const FONT: &str = "Archivo";
pub const STRONG: FontWeight = FontWeight::SEMIBOLD;
pub const TEXT_SIZE: Pixels = px(13.);

pub fn tone(tone: Tone) -> Rgba {
    rgb(match tone {
        Tone::Quiet => SOFT,
        Tone::Live => OK,
        Tone::Bad => BAD,
    })
}

pub fn add_fonts(cx: &App) {
    let fonts = [
        include_bytes!("../../assets/Archivo-400.ttf").as_slice(),
        include_bytes!("../../assets/Archivo-600.ttf").as_slice(),
        include_bytes!("../../assets/Archivo-700.ttf").as_slice(),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts.map(Cow::Borrowed).into()) {
        tracing::warn!(%error, "could not add the app's typeface");
    }
}

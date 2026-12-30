//! Colors and type of the interface.

use rune::{Color, Family, TextStyle};

#[derive(Clone, Copy, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color,
    pub panel: Color,
    pub raise: Color,
    pub hover: Color,
    pub line: Color,
    pub ink: Color,
    pub soft: Color,
    pub faint: Color,
    pub glass: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub add: Color,
    pub del: Color,
    pub changed: Color,
    /// Text on one of the three colors of changes.
    pub on_change: Color,
}

pub fn theme(dark: bool) -> Theme {
    let c = Color::srgb;
    match dark {
        true => Theme {
            dark,
            bg: c(0x15171a),
            panel: c(0x1b1e22),
            raise: c(0x24282d),
            hover: c(0x2c3137),
            line: c(0x2f343b),
            ink: c(0xeceef1),
            soft: c(0xa3abb7),
            faint: c(0x717a87),
            glass: Color::srgba(0x1d2024e8),
            accent: c(0xeceef1),
            on_accent: c(0x15171a),
            add: c(0x2fcf6b),
            del: c(0xff5263),
            changed: c(0xffb93d),
            on_change: c(0x0c0e10),
        },
        false => Theme {
            dark,
            bg: c(0xeceef1),
            panel: c(0xf7f8f9),
            raise: c(0xe8eaee),
            hover: c(0xdde1e6),
            line: c(0xd5d9df),
            ink: c(0x15181c),
            soft: c(0x535c69),
            faint: c(0x7d8693),
            glass: Color::srgba(0xfbfcfdee),
            accent: c(0x1b1f24),
            on_accent: c(0xffffff),
            add: c(0x12903f),
            del: c(0xd3263a),
            changed: c(0xa86a00),
            on_change: c(0xffffff),
        },
    }
}

const REGULAR: f32 = 400.;
const MEDIUM: f32 = 550.;
const BOLD: f32 = 600.;

/// Regular, medium and bold text with digits of one width.
pub const fn font(size: f32) -> TextStyle {
    TextStyle::new(size, REGULAR).lh(size * 1.4).features("'tnum' 1")
}
pub const fn medium(size: f32) -> TextStyle {
    TextStyle { weight: MEDIUM, ..font(size) }
}
pub const fn bold(size: f32) -> TextStyle {
    TextStyle { weight: BOLD, ..font(size) }
}
pub const fn mono(size: f32) -> TextStyle {
    TextStyle { family: Family::Mono, ..font(size) }
}

pub const TEXT: TextStyle = font(13.);
pub const SMALL: TextStyle = font(12.);

pub static FONTS: &[&[u8]] = &[include_bytes!("../fonts/Geist-Variable.woff2"), include_bytes!("../fonts/GeistMono-Variable.woff2")];
pub const FAMILIES: (&str, &str) = ("Geist", "Geist Mono");

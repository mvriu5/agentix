//! Colours and type shared by the canvas and its blocks. White, quiet, one accent.

use gpui::{Hsla, rgb};

pub const FONT: &str = "Geist";
pub const MONO: &str = "Geist Mono";

macro_rules! colors {
    ($($(#[$doc:meta])* $name:ident = $hex:literal;)*) => {
        $($(#[$doc])* pub fn $name() -> Hsla { rgb($hex).into() })*
    };
}

colors! {
    surface = 0xffffff;
    /// Hovered rows, inline code, table heads.
    subtle = 0xf5f6f7;
    border = 0xe7e8ea;
    text = 0x111827;
    /// Secondary text. Readable on white.
    muted = 0x6b7280;
    /// Placeholders and disabled icons only.
    faint = 0x9ca3af;
    accent = 0x2a78d6;
    good = 0x15803d;
    bad = 0xc2352b;
}

/// A fixed sequence of ink, blue and desaturated secondary tones. Keep explicit
/// colour names independent so existing requests for e.g. orange stay orange.
pub const SERIES: [u32; 8] = [
    0x2a78d6, 0x334155, 0x8db7e7, 0x477774, 0x94a3b8, 0x52649c, 0x83b4ad, 0x725f78,
];
pub const GRAY: u32 = 0x9aa1ac;

/// The names `guide.md` offers, or "#rrggbb".
pub fn named(name: &str) -> Option<u32> {
    let name = name.trim().to_lowercase();
    Some(match name.as_str() {
        "blue" => SERIES[0],
        "orange" => 0xf47230,
        "teal" => 0x00b894,
        "yellow" => 0xf2a600,
        "pink" => 0xee7fac,
        "green" => 0x008a17,
        "purple" => 0x6a4ce2,
        "red" => 0xec4647,
        "gray" | "grey" => GRAY,
        _ => {
            let hex = name.strip_prefix('#')?;
            let value = u32::from_str_radix(hex, 16).ok()?;
            match hex.len() {
                6 => value,
                3 => ((value & 0xf00) * 0x1100) | ((value & 0xf0) * 0x110) | ((value & 0xf) * 0x11),
                _ => return None,
            }
        }
    })
}

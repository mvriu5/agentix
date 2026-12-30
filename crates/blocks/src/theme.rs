//! Colours and type shared by the canvas and its blocks.

use gpui::{Hsla, rgb};
use std::sync::atomic::{AtomicBool, Ordering};

pub const FONT: &str = "Geist";
pub const MONO: &str = "Geist Mono";

// Appearance belongs to the application, not the document. Resolve colours
// when painting so changing a preference never mutates the user's canvas.
static DARK: AtomicBool = AtomicBool::new(false);

pub fn set_dark(dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

macro_rules! colors {
    ($($(#[$doc:meta])* $name:ident = $light:literal, $dark:literal;)*) => {
        $($(#[$doc])* pub fn $name() -> Hsla {
            rgb(if is_dark() { $dark } else { $light }).into()
        })*
    };
}

colors! {
    surface = 0xffffff, 0x14171d;
    raised = 0xffffff, 0x1b2029;
    /// Hovered rows, inline code, table heads.
    subtle = 0xf5f6f7, 0x20252e;
    border = 0xe7e8ea, 0x333b48;
    text = 0x111827, 0xedf1f7;
    muted = 0x6b7280, 0xa9b5c7;
    /// Placeholders and disabled icons only.
    faint = 0x9ca3af, 0x818fa5;
    accent = 0x2a78d6, 0x76b4ff;
    good = 0x15803d, 0x64d99b;
    bad = 0xc2352b, 0xff8c82;
    provider_claude = 0xd56b47, 0xff9976;
    provider_codex = 0x2563cf, 0x80b0ff;
    baseline = 0xc4c8ce, 0x566271;
}

/// A fixed sequence of ink, blue and desaturated secondary tones. Keep explicit
/// colour names independent so existing requests for e.g. orange stay orange.
pub const SERIES: [u32; 8] = [
    0x2a78d6, 0x334155, 0x8db7e7, 0x477774, 0x94a3b8, 0x52649c, 0x83b4ad, 0x725f78,
];
const DARK_SERIES: [u32; 8] = [
    0x76b4ff, 0xdee7f5, 0x5391d8, 0x47c2ae, 0x94a3b8, 0x9b9cf6, 0x9cded2, 0xd9a5d6,
];
pub const GRAY: u32 = 0x9aa1ac;

/// Charts can outlive a theme switch. Keep palette selection out of the parser.
pub(crate) fn series_color(index: usize) -> u32 {
    if is_dark() {
        DARK_SERIES[index]
    } else {
        SERIES[index]
    }
}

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

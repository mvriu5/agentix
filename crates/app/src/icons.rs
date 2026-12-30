//! Icons as inline SVG, 16 x 16 with a 1.5 line.

use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

macro_rules! icons {
    ($($name:literal: $body:literal,)*) => {
        fn find(path: &str) -> Option<&'static str> {
            match path {
                // @lobehub/icons-static-svg 1.102.0, see brands/LobeHub-LICENSE.txt.
                "brand-claude" => Some(include_str!("../brands/claude.svg")),
                "brand-codex" => Some(include_str!("../brands/codex.svg")),
                $($name => Some(concat!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">"#,
                    $body,
                    "</svg>"
                )),)*
                _ => None,
            }
        }
    };
}

icons! {
    "settings": r#"<path stroke-width="1.35" d="M6.8 1h2.4l.35 1.65 1.12.46 1.42-.91 1.71 1.71-.91 1.42.46 1.12L15 6.8v2.4l-1.65.35-.46 1.12.91 1.42-1.71 1.71-1.42-.91-1.12.46L9.2 15H6.8l-.35-1.65-1.12-.46-1.42.91-1.71-1.71.91-1.42-.46-1.12L1 9.2V6.8l1.65-.35.46-1.12-.91-1.42L3.91 2.2l1.42.91 1.12-.46Z"/><circle cx="8" cy="8" r="2.35"/>"#,
    "auto-layout": r#"<rect x="1.5" y="1.5" width="5" height="5" rx="1"/><rect x="9.5" y="1.5" width="5" height="5" rx="1"/><rect x="1.5" y="9.5" width="5" height="5" rx="1"/><rect x="9.5" y="9.5" width="5" height="5" rx="1"/>"#,
    "back": r#"<path d="M10 3L5 8l5 5"/>"#,
    "forward": r#"<path d="M6 3l5 5-5 5"/>"#,
    "external": r#"<path d="M9 2h5v5M14 2 7 9M6 3H2v11h11v-4"/>"#,
    "expand": r#"<path d="M2 6V2h4M10 2h4v4M2 10v4h4M10 14h4v-4"/>"#,
    "copy": r#"<rect x="5" y="5" width="9" height="9" rx="2"/><path d="M2 10V3a1 1 0 0 1 1-1h7"/>"#,
"mic": r#"<rect x="5.5" y="1" width="5" height="9" rx="2.5"/><path d="M3 7a5 5 0 0 0 10 0M8 12v3"/>"#,
"atlas": r#"<path d="M1 3l5-2 4 2 5-2v12l-5 2-4-2-5 2zM6 1v12M10 3v12"/>"#,
"tools": r#"<path d="M1 6V2h4M11 2h4v4M15 10v4h-4M5 14H1v-4"/><circle cx="8" cy="8" r="2"/>"#,
    "alert": r#"<circle cx="8" cy="8" r="6.25"/><path d="M8 5v3.5M8 11v.01"/>"#,
    "check": r#"<path d="m3.5 8.5 3 3 6-7"/>"#,
    "chevron-up": r#"<path d="m4.5 9.5 3.5-3.5 3.5 3.5"/>"#,
    "chevron": r#"<path d="m4.5 6.5 3.5 3.5 3.5-3.5"/>"#,
    "clock": r#"<circle cx="8" cy="8" r="6.25"/><path d="M8 4.75V8l2.25 1.5"/>"#,
    "close": r#"<path d="m4.25 4.25 7.5 7.5M11.75 4.25l-7.5 7.5"/>"#,
    "folder": r#"<path d="M2 12V4.25C2 3.56 2.56 3 3.25 3h2.6c.4 0 .77.19 1 .5l.8 1h5.1c.69 0 1.25.56 1.25 1.25V12c0 .69-.56 1.25-1.25 1.25h-9.5C2.56 13.25 2 12.69 2 12Z"/>"#,
    "grip": r#"<path stroke-width="2" d="M6 3.5v.01M10 3.5v.01M6 8v.01M10 8v.01M6 12.5v.01M10 12.5v.01"/>"#,
    "pencil": r#"<path d="M10.5 3.25 12.75 5.5 5.5 12.75l-3 .75.75-3 7.25-7.25Z"/>"#,
    "plus": r#"<path d="M8 3.25v9.5M3.25 8h9.5"/>"#,
    "reset": r#"<path d="M3 6.5h6.25a3.25 3.25 0 0 1 0 6.5H6.5M5.75 3.5 3 6.5l2.75 3"/>"#,
    "send": r#"<path d="M8 13V3.25M3.75 7.5 8 3.25l4.25 4.25"/>"#,
    "stop": r#"<rect x="4.25" y="4.25" width="7.5" height="7.5" rx="1.25" fill="black"/>"#,
    "note-block":r#"<path d="M2 3h12v8H7l-4 3v-3H2zM5 6h6M5 8h4"/>"#,
    "target-block":r#"<circle cx="8" cy="8" r="5"/><path d="M8 1v4M8 11v4M1 8h4M11 8h4"/>"#,
    "agent-pointer":r#"<path d="M2 1.6l11.5 6-5.3 1.1L6.6 14z" fill="currentColor"/>"#,
    "agent-pointer-down":r#"<path d="M2 14.4l11.5-6-5.3-1.1L6.6 2z" fill="currentColor"/>"#,
    "sidebar":r#"<rect x="1.5" y="2" width="13" height="12" rx="2.5"/><path d="M6 2v12"/>"#,
    "trash": r#"<path d="M2.75 4.25h10.5M6 4.25V3c0-.4.35-.75.75-.75h2.5c.4 0 .75.35.75.75v1.25M4 4.25l.55 8.3c.04.67.6 1.2 1.27 1.2h4.36c.67 0 1.23-.53 1.27-1.2l.55-8.3M6.75 7v4M9.25 7v4"/>"#,
}

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path == "agentix.png" {
            return Ok(Some(Cow::Borrowed(include_bytes!("../assets/agentix.png"))));
        }
        Ok(find(path).map(|svg| Cow::Borrowed(svg.as_bytes())))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

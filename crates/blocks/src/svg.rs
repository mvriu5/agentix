//! Drawings by the agent. GPUI's own renderer only knows system fonts and would follow
//! links to files, so SVG is drawn here with our fonts and without any access to the outside.

use crate::{BlockEvent, BlockView, Content, background, note, skeleton, theme, unfenced};
use gpui::{
    AnyElement, Bounds, Context, Corners, RenderImage, canvas, point, prelude::*,
    px, size,
};
use image::{Frame, RgbaImage};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{self, fontdb},
};
use std::sync::{Arc, LazyLock};

const MAX_SOURCE: usize = 4 << 20;
const MAX_SIDE: f32 = 8192.;
const MAX_PIXELS: f32 = 24e6;

static FONTS: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
    let mut db = fontdb::Database::new();
    // For signs our fonts lack.
    db.load_system_fonts();
    for font in [
        include_bytes!("../../app/fonts/Geist400.ttf").as_slice(),
        include_bytes!("../../app/fonts/Geist500.ttf"),
        include_bytes!("../../app/fonts/Geist600.ttf"),
        include_bytes!("../../app/fonts/GeistMono400.ttf"),
    ] {
        db.load_font_data(font.to_vec());
    }
    db.set_sans_serif_family(theme::FONT);
    db.set_serif_family(theme::FONT);
    db.set_cursive_family(theme::FONT);
    db.set_fantasy_family(theme::FONT);
    db.set_monospace_family(theme::MONO);
    Arc::new(db)
});

/// A sign no font has, see `mark_signs`.
const NOWHERE: char = '\u{10fffd}';

struct Drawing {
    tree: Arc<usvg::Tree>,
    image: Arc<RenderImage>,
    /// Width of `image` in device pixels.
    width: u32,
}

#[derive(Default)]
pub struct SvgView {
    shown: Option<Drawing>,
    /// `shown` is a finished drawing and not one that is still being written.
    finished: bool,
    problem: bool,
    /// At most one thread works at a time, the newest wish waits.
    busy: bool,
    next: Option<(String, bool)>,
    /// Width on screen in device pixels, known after the first paint.
    wanted: u32,
}

impl BlockView {
    pub(crate) fn read_svg(&mut self, cx: &mut Context<Self>) {
        let Content::Svg(view) = &mut self.content else {
            return;
        };
        let source = unfenced(&self.body);
        if self.streaming {
            // An earlier drawing stays until the new one is complete, a first one grows live.
            if view.finished || !source.contains('>') {
                return;
            }
            view.next = Some((closed(source), false));
        } else {
            view.next = Some((source.to_owned(), true));
        }
        self.draw_svg(cx);
    }

    /// Starts the next piece of work: a new source, or the same drawing in another size.
    fn draw_svg(&mut self, cx: &mut Context<Self>) {
        let Content::Svg(view) = &mut self.content else {
            return;
        };
        if view.busy {
            return;
        }
        let wanted = view.wanted;
        let job = view.next.take();
        let tree = match (&job, &view.shown) {
            (Some(_), _) => None,
            (None, Some(shown)) if wanted > 0 && shown.width != wanted => Some(shown.tree.clone()),
            _ => return,
        };
        view.busy = true;
        let finished = job.as_ref().map(|job| job.1);
        let work = move || {
            let tree = match (tree, job) {
                (Some(tree), _) => tree,
                (None, Some((source, _))) => Arc::new(parse(&source)?),
                _ => return None,
            };
            let width = if wanted > 0 { wanted } else { tree.size().width().min(1200.) as u32 };
            Some(Drawing { image: rasterize(&tree, width)?, tree, width })
        };
        background(cx, work, move |block, drawing, cx| {
            let Content::Svg(view) = &mut block.content else {
                return;
            };
            view.busy = false;
            match (drawing.flatten(), finished) {
                (Some(drawing), _) => {
                    let ratio = |d: &Drawing| d.tree.size().width() / d.tree.size().height();
                    let resized = view.shown.as_ref().is_none_or(|old| ratio(old) != ratio(&drawing));
                    if let Some(old) = view.shown.replace(drawing) {
                        cx.drop_image(old.image, None);
                    }
                    if let Some(finished) = finished {
                        view.finished = finished;
                        view.problem = false;
                    }
                    if resized {
                        cx.emit(BlockEvent::Resized);
                    }
                }
                // Unfinished markup often fails, the next piece will do.
                (None, Some(true)) => view.problem = true,
                // Remember the failed size, or it would be tried forever.
                (None, None) => {
                    if let Some(shown) = &mut view.shown {
                        shown.width = wanted;
                    }
                }
                _ => {}
            }
            cx.notify();
            block.draw_svg(cx);
        });
    }
}

impl SvgView {
    pub fn render(&self, scale: f32, streaming: bool, cx: &mut Context<BlockView>) -> AnyElement {
        if self.problem && !streaming {
            return note("Die Zeichnung ist nicht lesbar.", scale);
        }
        let Some(shown) = &self.shown else {
            return skeleton(crate::Kind::Svg, scale);
        };
        let natural = shown.tree.size();
        let ratio = natural.width() / natural.height();
        let image = shown.image.clone();
        let (has, known) = (shown.width, self.wanted);
        let view = cx.weak_entity();
        let drawing = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let factor = window.scale_factor();
                let wanted = (f32::from(bounds.size.width) * factor).round() as u32;
                if wanted != known {
                    cx.defer(move |cx| {
                        view.update(cx, |block, cx| {
                            if let Content::Svg(svg) = &mut block.content {
                                svg.wanted = wanted;
                            }
                            block.draw_svg(cx);
                        })
                        .ok();
                    });
                }
                let bounds = if has == wanted {
                    // One image pixel per screen pixel, or thin lines blur.
                    let pixels = image.size(0);
                    let device = |v: gpui::DevicePixels| px(i32::from(v) as f32 / factor);
                    let origin = window.pixel_snap_point(point(bounds.left(), bounds.top()));
                    Bounds::new(origin, size(device(pixels.width), device(pixels.height)))
                } else {
                    bounds
                };
                window
                    .paint_image(bounds, bounds, Corners::default(), image, 0, false)
                    .ok();
            },
        )
        .size_full();
        // Small drawings may grow a little, but text must not become huge.
        // SVG text defaults to black. Keep authored drawings on their original paper.
        crate::fitted(px(natural.width().max(120.) * 1.25 * scale), ratio, drawing)
            .when(theme::is_dark(), |paper| paper.bg(gpui::white()))
            .into_any_element()
    }
}

/// None if this is not a drawing.
fn parse(source: &str) -> Option<usvg::Tree> {
    if source.len() > MAX_SOURCE {
        return None;
    }
    let options = usvg::Options {
        font_family: theme::FONT.into(),
        fontdb: FONTS.clone(),
        resources_dir: None,
        font_resolver: usvg::FontResolver {
            select_font: usvg::FontResolver::default_font_selector(),
            select_fallback: Box::new(|sign, used, db| {
                if sign == NOWHERE { None } else { usvg::FontResolver::default_fallback_selector()(sign, used, db) }
            }),
        },
        // Markup from an agent must not read files or decode hidden pictures.
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(&tidy(source)?, &options).ok()?;
    let size = tree.size();
    let ratio = size.width() / size.height();
    (0.02..50.).contains(&ratio).then_some(tree)
}

fn rasterize(tree: &usvg::Tree, width: u32) -> Option<Arc<RenderImage>> {
    let size = tree.size();
    let ratio = size.height() / size.width();
    let width = (width.max(1) as f32)
        .min(MAX_SIDE)
        .min(MAX_SIDE / ratio)
        .min((MAX_PIXELS / ratio).sqrt());
    let height = (width * ratio).round().max(1.);
    let mut pixmap = Pixmap::new(width as u32, height as u32)?;
    let transform = Transform::from_scale(width / size.width(), height / size.height());
    resvg::render(tree, transform, &mut pixmap.as_mut());
    let (w, h) = (pixmap.width(), pixmap.height());
    let mut pixels = Vec::with_capacity(pixmap.data().len());
    for pixel in pixmap.pixels() {
        let color = pixel.demultiply();
        // GPUI wants BGRA.
        pixels.extend([color.blue(), color.green(), color.red(), color.alpha()]);
    }
    let frame = Frame::new(RgbaImage::from_raw(w, h, pixels)?);
    Some(Arc::new(RenderImage::new(vec![frame])))
}

/// Repairs what language models get wrong: text around the markup, missing namespaces,
/// bare ampersands and HTML entities.
fn tidy(source: &str) -> Option<String> {
    let start = source.find("<svg")?;
    let end = source.rfind("</svg>").map_or(source.len(), |i| i + 6);
    let svg = source.get(start..end)?;
    let head = &svg[..svg.find('>')?];
    let mut out = String::with_capacity(svg.len() + 100);
    out.push_str("<svg");
    if !head.contains("xmlns=") {
        out.push_str(r#" xmlns="http://www.w3.org/2000/svg""#);
    }
    if svg.contains("xlink:") && !head.contains("xmlns:xlink") {
        out.push_str(r#" xmlns:xlink="http://www.w3.org/1999/xlink""#);
    }
    let mut rest = &svg[4..];
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let name = rest.split_once(';').map_or("", |(name, _)| name);
        let known = matches!(name, "amp" | "lt" | "gt" | "quot" | "apos") || name.starts_with('#');
        if name == "nbsp" {
            out.push('\u{a0}');
            rest = &rest[5..];
        } else {
            out.push_str(if known { "&" } else { "&amp;" });
        }
    }
    out.push_str(rest);
    Some(mark_signs(&out))
}

/// If a text has a sign our font lacks, such as a check mark, usvg looks for another font and
/// sets the whole text in it if it can. One invisible sign that no font has keeps it from
/// succeeding, so that only the missing sign is taken from there.
fn mark_signs(svg: &str) -> String {
    let mut parts = svg.split("</text>").peekable();
    let mut out = String::with_capacity(svg.len() + 100);
    while let Some(part) = parts.next() {
        out.push_str(part);
        if parts.peek().is_none() {
            break;
        }
        let text = part.rfind("<text").map_or("", |i| &part[i..]);
        if text.contains(|c| c > '\u{2100}') {
            out.push_str(&format!(r#"<tspan font-size="0.01" fill="none" stroke="none">{NOWHERE}</tspan>"#));
        }
        out.push_str("</text>");
    }
    out
}

/// Closes the open tags of unfinished markup, so that it can be shown while it is written.
fn closed(source: &str) -> String {
    let mut open: Vec<&str> = Vec::new();
    let mut at = 0;
    while let Some(start) = source[at..].find('<').map(|i| at + i) {
        let tag = &source[start..];
        let end = if tag.starts_with("<!--") { "-->" } else { ">" };
        let Some(length) = tag.find(end).map(|i| i + end.len()) else {
            // The unfinished tag itself is left out.
            return finish(&source[..start], &open);
        };
        let tag = &tag[1..length - 1];
        if let Some(name) = tag.strip_prefix('/') {
            if open.last() == Some(&name.trim()) {
                open.pop();
            }
        } else if !tag.starts_with(['!', '?']) && !tag.ends_with('/') {
            open.push(tag.split_whitespace().next().unwrap_or_default());
        }
        at = start + length;
    }
    finish(source, &open)
}

fn finish(source: &str, open: &[&str]) -> String {
    let mut out = source.to_owned();
    for name in open.iter().rev() {
        out.push_str(&format!("</{name}>"));
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    fn dark_pixels(svg: &str) -> usize {
        let image = rasterize(&parse(svg).expect(svg), 200).unwrap();
        image.as_bytes(0).unwrap().chunks(4).filter(|p| p[3] > 100).count()
    }

    #[test]
    fn text_appears_in_our_font() {
        let names: Vec<_> = FONTS.faces().flat_map(|f| f.families.iter().map(|n| n.0.clone())).collect();
        assert!(names.iter().any(|n| n == "Geist") && names.iter().any(|n| n == "Geist Mono"));
        let text = |family: &str| {
            dark_pixels(&format!(r#"<svg viewBox="0 0 200 40"><text x="5" y="30" font-size="28" font-family="{family}">Hallo iii</text></svg>"#))
        };
        assert!(text("Geist") > 100);
        assert_eq!(text("Geist"), text("Nicht installiert"));
        assert_eq!(text("Geist"), text("Inter9, sans-serif"));
        assert_ne!(text("Geist"), text("Arial"));
    }

    #[test]
    fn a_sign_from_another_font_does_not_change_the_text() {
        let text = |text: &str| {
            let svg = format!(r#"<svg viewBox="0 0 200 40"><text x="5" y="30" font-size="28" font-family="Geist">{text}</text></svg>"#);
            let image = rasterize(&parse(&svg).unwrap(), 200).unwrap();
            // Only the word, not the sign behind it.
            image.as_bytes(0).unwrap().chunks(800).flat_map(|row| row[..280].to_vec()).collect::<Vec<u8>>()
        };
        assert!(text("Hallo ✓") == text("Hallo"));
    }

    #[test]
    fn nothing_outside_is_loaded() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/none.png");
        for href in [path, "https://example.com/a.png", "data:image/png;base64,iVBORw0KGgo="] {
            for name in ["href", "xlink:href"] {
                let svg = format!(r#"<svg viewBox="0 0 9 9"><image {name}="{href}" width="9" height="9"/></svg>"#);
                assert_eq!(dark_pixels(&svg), 0);
            }
        }
    }

    #[test]
    fn common_mistakes_are_repaired() {
        let rect = r#"<rect width="9" height="9"/>"#;
        for svg in [
            format!("Hier: <svg viewBox=\"0 0 9 9\">{rect}</svg> fertig"),
            format!("<svg viewBox=\"0 0 9 9\">{rect}<text>F&E &nbsp;&rarr; &lt;</text></svg>"),
            closed(&format!("<svg viewBox=\"0 0 9 9\"><g><!-- a > b -->{rect}<text x=\"1\">Ha")),
            closed(&format!("<svg viewBox=\"0 0 9 9\"><g fill=\"red\">{rect}<path d=\"M0")),
        ] {
            assert!(dark_pixels(&svg) > 1000, "{svg}");
        }
        for svg in ["", "hello", "<svg", "<svg>", "<svg viewBox=\"0 0 9 9\"><g></svg>"] {
            assert!(parse(svg).is_none(), "{svg}");
        }
    }
}

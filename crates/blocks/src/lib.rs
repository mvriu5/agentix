//! Draws the content of canvas blocks: markdown, charts, stats, images, SVG.

mod chart;
mod expr;
mod image;
mod markdown;
mod number;
mod public_net;
mod stats;
mod svg;
pub mod theme;

use agentix_core::model::{Block, Kind};
use chart::{Chart, ChartView};
use gpui::{
    Animation, AnimationExt, AnyElement, Context, EventEmitter, IntoElement, Render, Window, div,
    prelude::*, pulsating_between, px,
};
use image::ImageView;
use markdown::Markdown;
use serde_json::Value;
use stats::Stats;
use std::{path::PathBuf, time::Duration};
use svg::SvgView;

pub enum BlockEvent {
    /// The user changed the block itself, for example with a slider. The new body.
    Edited(String),
    /// The content changed its size by itself, for example a loaded image.
    Resized,
}

enum Content {
    /// Nothing readable yet.
    Empty,
    Text(Box<Markdown>),
    Chart(Box<ChartView>),
    Stats(Stats),
    Image(ImageView),
    Svg(SvgView),
}

/// One block's content. It fills the width it is given and has its own height.
/// Title, frame, selection and dragging belong to the app.
pub struct BlockView {
    kind: Kind,
    body: String,
    streaming: bool,
    base: PathBuf,
    scale: f32,
    content: Content,
    /// Shown instead of the content if the finished body cannot be read.
    problem: Option<String>,
}

impl EventEmitter<BlockEvent> for BlockView {}

impl BlockView {
    /// `base` resolves relative image paths.
    pub fn new(block: &Block, base: PathBuf, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            kind: block.kind,
            body: block.body.clone(),
            streaming: block.streaming,
            base,
            scale: 1.,
            content: Content::Empty,
            problem: None,
        };
        view.read(cx);
        view
    }

    /// Called for every streamed change, so it must be cheap when little changed.
    pub fn set_block(&mut self, block: &Block, cx: &mut Context<Self>) {
        if self.kind == block.kind && self.streaming == block.streaming && self.body == block.body {
            return;
        }
        if self.kind != block.kind {
            self.content = Content::Empty;
        }
        self.kind = block.kind;
        self.streaming = block.streaming;
        self.body.clone_from(&block.body);
        self.read(cx);
        cx.notify();
    }

    /// Canvas zoom. Every size in the content is multiplied by it.
    pub fn set_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if self.scale != scale {
            self.scale = scale;
            cx.notify();
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.problem = match self.kind {
            Kind::Text => {
                match &mut self.content {
                    Content::Text(text) => text.set(&self.body, self.streaming),
                    content => {
                        *content = Content::Text(Box::new(Markdown::new(&self.body, self.streaming)));
                    }
                }
                None
            }
            Kind::Svg => {
                if !matches!(self.content, Content::Svg(_)) {
                    self.content = Content::Svg(SvgView::default());
                }
                self.read_svg(cx);
                None
            }
            Kind::Chart | Kind::Stats | Kind::Image => self.read_json(cx).err(),
        };
        if self.streaming {
            // Half a body is not wrong yet, and what was there before stays visible.
            self.problem = None;
        }
    }

    fn read_json(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let source = unfenced(&self.body);
        if source.is_empty() {
            return Err("Der Block ist leer.".into());
        }
        // Parsing every streamed piece of a long body would be wasted work.
        if self.streaming && !source.ends_with(['}', ']']) {
            return Ok(());
        }
        let json: Value =
            serde_json::from_str(source).map_err(|_| "Die Daten dieses Blocks sind nicht lesbar.")?;
        self.content = match self.kind {
            Kind::Chart => {
                let before = match &self.content {
                    Content::Chart(view) => Some(&**view),
                    _ => None,
                };
                Content::Chart(Box::new(ChartView::new(Chart::parse(&json, source)?, before)))
            }
            Kind::Stats => Content::Stats(Stats::parse(&json)?),
            _ => return self.read_image(&json, cx),
        };
        Ok(())
    }
}

/// Agents like to wrap raw content in a code fence.
fn unfenced(body: &str) -> &str {
    let body = body.trim();
    let Some(inside) = body.strip_prefix("```") else {
        return body;
    };
    let inside = inside.split_once('\n').map_or("", |(_, rest)| rest);
    inside.trim_end().trim_end_matches('`').trim()
}

/// Only web links are ever opened or loaded.
fn is_web(url: &str) -> bool {
    let scheme = url.split_once("://").map(|(s, _)| s.to_ascii_lowercase());
    matches!(scheme.as_deref(), Some("http" | "https"))
        && !url.contains(|c: char| c.is_control() || c.is_whitespace())
}

/// Runs slow work on its own thread. None means that it panicked.
fn background<T: Send + 'static>(
    cx: &mut Context<BlockView>,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&mut BlockView, Option<T>, &mut Context<BlockView>) + 'static,
) {
    let (sender, receiver) = async_channel::bounded(1);
    // Decoders and the SVG parser recurse, so they get more than the usual stack.
    let thread = std::thread::Builder::new().stack_size(16 << 20).spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok();
        sender.send_blocking(result).ok();
    });
    if let Err(error) = thread {
        eprintln!("cannot start a thread: {error}");
    }
    cx.spawn(async move |view, cx| {
        let result = receiver.recv().await.ok().flatten();
        view.update(cx, |view, cx| done(view, result, cx)).ok();
    })
    .detach();
}

/// Quiet grey area where content is about to appear.
fn skeleton(height: f32, scale: f32) -> AnyElement {
    div()
        .w_full()
        .h(px(height * scale))
        .rounded(px(8. * scale))
        .bg(theme::subtle())
        .with_animation(
            "skeleton",
            Animation::new(Duration::from_secs(2))
                .repeat()
                .with_easing(pulsating_between(0.5, 1.)),
            |el, opacity| el.opacity(opacity),
        )
        .into_any_element()
}

fn note(text: &str, scale: f32) -> AnyElement {
    div()
        .text_size(px(13. * scale))
        .line_height(px(20. * scale))
        .text_color(theme::muted())
        .child(text.to_owned())
        .into_any_element()
}

impl Render for BlockView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = self.scale;
        let content = if let Some(problem) = &self.problem {
            note(problem, scale)
        } else {
            match &mut self.content {
                Content::Empty => skeleton(
                    match self.kind {
                        Kind::Stats => 84.,
                        Kind::Text => 24.,
                        _ => 240.,
                    },
                    scale,
                ),
                Content::Text(text) => text.render(scale, window, cx),
                Content::Chart(chart) => chart.render(scale, window, cx),
                Content::Stats(stats) => stats.render(scale),
                Content::Image(image) => image.render(scale, cx),
                Content::Svg(svg) => svg.render(scale, self.streaming, cx),
            }
        };
        div()
            .w_full()
            .font_family(theme::FONT)
            .text_color(theme::text())
            .text_size(px(15. * scale))
            .line_height(px(24. * scale))
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_fences_are_removed() {
        assert_eq!(unfenced("```json\n{\"a\":1}\n```"), "{\"a\":1}");
        assert_eq!(unfenced(" {} "), "{}");
        assert_eq!(unfenced("```"), "");
    }

    #[test]
    fn only_web_links_count() {
        assert!(is_web("https://example.com/a?b=c") && is_web("HTTP://example.com"));
        for url in ["file:///C:/x", "javascript:alert(1)", "ms-settings://x", "https://a b", "//x", ""] {
            assert!(!is_web(url), "{url}");
        }
    }
}

/// Shows `child` with a fixed ratio of width to height, as wide as there is room.
/// `aspect_ratio` does not work here: with a `max_w` above the available width,
/// the layout derives the height from the maximum and distorts the child.
fn fitted(max_width: gpui::Pixels, ratio: f32, child: impl IntoElement) -> gpui::Div {
    div().w_full().max_w(max_width).child(
        div()
            .relative()
            .w_full()
            // Relative padding always refers to the width.
            .pb(gpui::relative(1. / ratio))
            .child(div().absolute().inset_0().child(child)),
    )
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    use gpui::{TestAppContext, point, px, size};

    #[gpui::test]
    fn pictures_keep_their_ratio(cx: &mut TestAppContext) {
        let cx = cx.add_empty_window();
        for (room, width) in [(300., 300.), (1000., 600.)] {
            cx.draw(point(px(0.), px(0.)), size(px(room), px(2000.)), |_, _| {
                let child = div().size_full().debug_selector(|| "child".into());
                div().w(px(room)).child(fitted(px(600.), 1.5, child))
            });
            let bounds = cx.debug_bounds("child").unwrap();
            assert_eq!(bounds.size, size(px(width), px(width / 1.5)));
        }
    }
}

//! Draws the content of canvas blocks: markdown, charts, stats, images, SVG.

mod calendar;
mod chart;
mod comparison;
mod embed;
pub use embed::preview_url;
mod feeds;
mod flowchart;
pub mod form;
mod grid;
mod kanban;
mod map;
mod mindmap;
mod scene;
mod simulation;
mod skeletons;
mod timeline;
mod tool;
mod widget;
use agentix_core::expr;
mod image;
mod markdown;
mod number;
mod public_net;
mod stats;
mod svg;
pub mod theme;

use agentix_core::model::{Block, Kind};
use chart::{Chart, ChartView};
use gpui::{AnyElement, Context, EventEmitter, IntoElement, Render, Window, div, prelude::*, px};
use image::ImageView;
use markdown::Markdown;
use serde_json::Value;
use skeletons::skeleton;
use stats::Stats;
use std::path::PathBuf;
use svg::SvgView;

pub enum BlockEvent {
    Reference(String),
    OpenTool,
    Action(Value),
    Highlight(Vec<String>),
    /// The user changed the block itself, for example with a slider. The new body.
    Edited(String),
    /// An ordinary web link was clicked.
    Preview(String),
    /// The user requested a sandboxed iframe on the canvas.
    Embed(String),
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
    Interactive(Value),
}

/// One block's content. It fills the width it is given and has its own height.
/// Title, frame, selection and dragging belong to the app.
pub struct BlockView {
    kind: Kind,
    /// Persisted expressions and user state, distinct from the resolved view.
    raw: String,
    playback: scene::Playback,
    feed: feeds::Feed,
    widget_source: bool,
    widget_clock: widget::Clock,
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
            raw: block.body.clone(),
            playback: Default::default(),
            feed: Default::default(),
            widget_source: false,
            widget_clock: Default::default(),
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
    pub fn tool_spec(&self) -> Option<&Value> {
        if self.kind == Kind::Tool
            && !self.streaming
            && self.problem.is_none()
            && let Content::Interactive(data) = &self.content
        {
            Some(data)
        } else {
            None
        }
    }
    pub fn set_block(&mut self, block: &Block, cx: &mut Context<Self>) {
        self.set_resolved(block, &block.body, cx);
    }

    pub fn set_resolved(&mut self, block: &Block, raw: &str, cx: &mut Context<Self>) -> bool {
        let unchanged = self.raw == raw;
        if !unchanged || self.kind != block.kind || block.streaming {
            self.feed.cancel();
        }
        if !unchanged {
            raw.clone_into(&mut self.raw);
        }
        if self.kind == block.kind && self.streaming == block.streaming && self.body == block.body {
            if !unchanged {
                cx.notify();
            }
            return !unchanged;
        }
        if self.kind != block.kind {
            self.playback = Default::default();
            self.widget_source = false;
            self.widget_clock = Default::default();
            self.content = Content::Empty;
        }
        self.kind = block.kind;
        self.streaming = block.streaming;
        self.body.clone_from(&block.body);
        self.read(cx);
        cx.notify();
        true
    }

    /// Change one field of the source document without flattening any formulas.
    pub fn edit(&mut self, pointer: &str, value: Value, cx: &mut Context<Self>) {
        if self.streaming || !self.kind.is_json() {
            return;
        }
        let Ok(mut source) = serde_json::from_str::<Value>(unfenced(&self.raw)) else {
            return;
        };
        if !write_pointer(&mut source, pointer, value) {
            return;
        }
        self.raw = source.to_string();
        cx.emit(BlockEvent::Edited(self.raw.clone()));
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
                        *content =
                            Content::Text(Box::new(Markdown::new(&self.body, self.streaming)));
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
            _ => self.read_json(cx).err(),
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
        let json: Value = serde_json::from_str(source)
            .map_err(|_| "Die Daten dieses Blocks sind nicht lesbar.")?;
        self.content = match self.kind {
            Kind::Chart => {
                let before = match &self.content {
                    Content::Chart(view) => Some(&**view),
                    _ => None,
                };
                Content::Chart(Box::new(ChartView::new(
                    Chart::parse(&json, source)?,
                    before,
                )))
            }
            Kind::Stats => Content::Stats(Stats::parse(&json)?),
            Kind::Image => return self.read_image(&json, cx),
            _ if json.is_object() => Content::Interactive(json),
            _ => return Err("Für diesen Block wird ein JSON-Objekt benötigt.".into()),
        };
        Ok(())
    }
}

fn escape_pointer(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

// Bound inputs are driven by their source. A gesture on a derived view
// must never silently replace the expression with the current result.
fn bound(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|obj| obj.keys().any(|key| key.starts_with('$')))
}

fn contains_binding(value: &Value) -> bool {
    match value {
        Value::Array(values) => values.iter().any(contains_binding),
        Value::Object(obj) => bound(value) || obj.values().any(contains_binding),
        _ => false,
    }
}

fn write_pointer(source: &mut Value, pointer: &str, value: Value) -> bool {
    if source
        .pointer(pointer)
        .is_some_and(|v| v == &value || contains_binding(v))
    {
        return false;
    }
    if pointer.is_empty() {
        *source = value;
        return true;
    }
    let Some(path) = pointer.strip_prefix('/') else {
        return false;
    };
    let mut target = source;
    for token in path.split('/') {
        if bound(target) {
            return false;
        }
        let key = token.replace("~1", "/").replace("~0", "~");
        if target.is_null() {
            *target = serde_json::json!({});
        }
        target = match target {
            Value::Object(map) => map.entry(key).or_insert(Value::Null),
            Value::Array(items) => {
                let Some(item) = key.parse::<usize>().ok().and_then(|i| items.get_mut(i)) else {
                    return false;
                };
                item
            }
            _ => return false,
        };
    }
    *target = value;
    true
}

/// Agents like to wrap raw content in a code fence.
pub fn unfenced(body: &str) -> &str {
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
    let thread = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(move || {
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
                Content::Empty => skeleton(self.kind, scale),
                Content::Text(_) if self.streaming && self.body.trim().is_empty() => {
                    skeleton(Kind::Text, scale)
                }
                Content::Text(text) => text.render(scale, window, cx),
                Content::Chart(chart) => chart.render(scale, window, cx),
                Content::Stats(stats) => stats.render(scale),
                Content::Image(image) => image.render(scale, cx),
                Content::Svg(svg) => svg.render(scale, self.streaming, cx),
                Content::Interactive(json) => match self.kind {
                    Kind::Grid => grid::render(json, &self.raw, scale, window, cx),
                    Kind::Comparison => comparison::render(json, scale, window, cx),
                    Kind::Form => form::render(json, scale, window, cx),
                    Kind::Tool => tool::render(json, scale, window, cx),
                    Kind::Variants => feeds::variants(json, scale, cx),
                    Kind::Live => feeds::render(json, &self.raw, &self.feed, scale, cx),
                    Kind::Iframe => embed::render(json, &self.raw, self.streaming, scale, cx),
                    Kind::Kanban => kanban::render(json, scale, window, cx),
                    Kind::Calendar => calendar::render(json, scale, window, cx),
                    Kind::Timeline => timeline::render(json, scale, window, cx),
                    Kind::Mindmap => mindmap::render(json, scale, window, cx),
                    Kind::Flowchart => flowchart::render(json, scale, window, cx),
                    Kind::Map => map::render(json, scale, window, cx),
                    Kind::Scene => scene::render(json, &mut self.playback, scale, window, cx),
                    Kind::Simulation => {
                        simulation::render(json, &mut self.playback, scale, window, cx)
                    }
                    Kind::Widget => widget::render(
                        json,
                        &self.raw,
                        self.widget_source,
                        &mut self.widget_clock,
                        scale,
                        window,
                        cx,
                    ),
                    _ => unreachable!("built-in block dispatched as widget"),
                },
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
    fn edits_preserve_expressions_and_accept_escaped_keys() {
        let mut source = serde_json::json!({"values":{"rate":{"$ref":"loan.values.rate"}}});
        for pointer in ["/values/rate", "/values/rate/x", "/values"] {
            assert!(!write_pointer(&mut source, pointer, Value::from(1)));
        }
        assert!(write_pointer(&mut source, "/values/a~1b~0", Value::from(5)));
        assert_eq!(source["values"]["a/b~"], 5);
        assert_eq!(source["values"]["rate"]["$ref"], "loan.values.rate");
    }

    #[test]
    fn code_fences_are_removed() {
        assert_eq!(unfenced("```json\n{\"a\":1}\n```"), "{\"a\":1}");
        assert_eq!(unfenced(" {} "), "{}");
        assert_eq!(unfenced("```"), "");
    }

    #[test]
    fn only_web_links_count() {
        assert!(is_web("https://example.com/a?b=c") && is_web("HTTP://example.com"));
        for url in [
            "file:///C:/x",
            "javascript:alert(1)",
            "ms-settings://x",
            "https://a b",
            "//x",
            "",
        ] {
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

//! Markdown with real typography. The text can be selected across paragraphs and copied.

use crate::{BlockEvent, BlockView, Content, chart::pen::tabular, preview_url, theme};
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, DispatchPhase, Div, Entity,
    FocusHandle, FontStyle, FontWeight, HighlightStyle, HitboxBehavior, Hsla, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString, StrikethroughStyle,
    StyledText, TextLayout, TextRun, UnderlineStyle, Window, canvas, div, fill, font, point,
    prelude::*, px, size,
};
use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd, TextMergeStream};
use std::{
    cell::RefCell,
    iter::Peekable,
    ops::Range,
    rc::Rc,
    time::Duration,
};

/// Longer lines are hard to read, however wide the block is.
const MEASURE: f32 = 760.;
/// Deeper lists and quotes are drawn on this level.
const MAX_DEPTH: usize = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Look {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    link: bool,
}

/// Text that is laid out as one piece.
#[derive(Debug, Default)]
struct Rich {
    /// Position among all texts of the block, in reading order.
    id: usize,
    text: SharedString,
    spans: Vec<(Range<usize>, Look)>,
    links: Vec<(Range<usize>, String)>,
}

#[derive(Debug)]
struct Item {
    checked: Option<bool>,
    nodes: Vec<Node>,
}

#[derive(Debug)]
struct Table {
    /// Which columns are set flush right.
    right: Vec<bool>,
    head: Vec<Rich>,
    rows: Vec<Vec<Rich>>,
    /// Natural and smallest width of each column at scale 1.
    widths: RefCell<Vec<(f32, f32)>>,
}

#[derive(Debug)]
enum Node {
    Paragraph(Rich),
    Heading(usize, Rich),
    Code(Rich),
    List(Option<u64>, Vec<Item>),
    Quote(Vec<Node>),
    Table(Table),
    Rule,
}

/// A place in the text: which `Rich` and which byte in it.
type Place = (usize, usize);

#[derive(Default)]
pub struct Markdown {
    nodes: Vec<Node>,
    /// All texts by id, with what stands before each when copied.
    texts: Vec<(&'static str, SharedString)>,
    selection: Option<(Place, Place)>,
    selecting: bool,
    /// Text and index of the link under the mouse.
    hovered: Option<(usize, usize)>,
    /// The code block that was just copied.
    copied: Option<usize>,
    focus: Option<FocusHandle>,
}

impl Markdown {
    pub fn new(source: &str, streaming: bool) -> Self {
        let mut text = Self::default();
        text.set(source, streaming);
        text
    }

    pub fn set(&mut self, source: &str, streaming: bool) {
        let mut reader = Reader::default();
        if streaming {
            (self.nodes, self.texts) = reader.read(&repair(source));
        } else {
            (self.nodes, self.texts) = reader.read(source);
        }
        self.selection = None;
        self.selecting = false;
        self.hovered = None;
    }

    fn selected_text(&self) -> Option<String> {
        let (start, end) = ordered(self.selection?);
        let mut out = String::new();
        for (id, (before, text)) in self.texts.iter().enumerate().take(end.0 + 1).skip(start.0) {
            if id > start.0 {
                out.push_str(before);
            }
            let from = if id == start.0 { start.1 } else { 0 };
            let to = if id == end.0 { end.1 } else { text.len() };
            out.push_str(text.get(from..to).unwrap_or_default());
        }
        (!out.is_empty()).then_some(out)
    }
}

fn ordered((a, b): (Place, Place)) -> (Place, Place) {
    if a <= b { (a, b) } else { (b, a) }
}

// Reading ------------------------------------------------------------------------------------

type Events<'a> = Peekable<TextMergeStream<'a, Parser<'a>>>;

#[derive(Default)]
struct Reader {
    texts: Vec<(&'static str, SharedString)>,
    depth: usize,
}

/// Collects inline events into one text.
#[derive(Default)]
struct Inline {
    text: String,
    look: Look,
    spans: Vec<(Range<usize>, Look)>,
    links: Vec<(Range<usize>, String)>,
    /// Start and target of the link being read.
    link: Option<(usize, String)>,
}

impl Inline {
    fn push(&mut self, text: &str, look: Look) {
        let start = self.text.len();
        self.text.push_str(text);
        if look != Look::default() && !text.is_empty() {
            self.spans.push((start..self.text.len(), look));
        }
    }

    /// Plain text, in which bare web addresses become links.
    fn plain(&mut self, mut text: &str) {
        while self.link.is_none() {
            let start = ["https://", "http://"].iter().filter_map(|s| text.find(s)).min();
            let Some(start) = start else { break };
            let rest = &text[start..];
            let end = rest
                .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '|'))
                .unwrap_or(rest.len());
            // The full stop behind an address belongs to the sentence.
            let mut url = rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', '*']);
            if !url.contains('(') {
                url = url.trim_end_matches(')');
            }
            self.push(&text[..start], self.look);
            let at = self.text.len();
            if preview_url(url, false).is_some() {
                self.push(url, Look { link: true, ..self.look });
                self.links.push((at..self.text.len(), url.to_owned()));
            } else {
                self.push(url, self.look);
            }
            text = &rest[url.len()..];
        }
        self.push(text, self.look);
    }

    /// False if the event does not belong inside a line of text.
    fn event(&mut self, event: &Event) -> bool {
        match event {
            Event::Text(text) => self.plain(text),
            Event::Code(text) => self.push(text, Look { code: true, ..self.look }),
            Event::SoftBreak => self.push(" ", self.look),
            Event::HardBreak => self.text.push('\n'),
            Event::InlineHtml(html) if html.to_ascii_lowercase().starts_with("<br") => {
                self.text.push('\n');
            }
            Event::InlineHtml(_) | Event::FootnoteReference(_) => {}
            Event::Start(Tag::Strong) => self.look.bold = true,
            Event::End(TagEnd::Strong) => self.look.bold = false,
            Event::Start(Tag::Emphasis) => self.look.italic = true,
            Event::End(TagEnd::Emphasis) => self.look.italic = false,
            Event::Start(Tag::Strikethrough) => self.look.strike = true,
            Event::End(TagEnd::Strikethrough) => self.look.strike = false,
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                // Anything but a web address stays plain text.
                self.look.link = preview_url(dest_url, false).is_some();
                self.link = Some((self.text.len(), dest_url.to_string()));
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                if let Some((start, url)) = self.link.take()
                    && self.look.link
                {
                    self.links.push((start..self.text.len(), url));
                }
                self.look.link = false;
            }
            _ => return false,
        }
        true
    }
}

impl Reader {
    fn read(&mut self, source: &str) -> (Vec<Node>, Vec<(&'static str, SharedString)>) {
        let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
        let mut events = TextMergeStream::new(Parser::new_ext(source, options)).peekable();
        let nodes = self.nodes(&mut events);
        (nodes, std::mem::take(&mut self.texts))
    }

    fn rich(&mut self, inline: Inline, before: &'static str) -> Rich {
        let mut text = inline.text;
        text.truncate(text.trim_end().len());
        let text = SharedString::from(text);
        let inside = |range: &Range<usize>| range.end <= text.len();
        let id = self.texts.len();
        self.texts.push((before, text.clone()));
        Rich {
            id,
            spans: inline.spans.into_iter().filter(|s| inside(&s.0)).collect(),
            links: inline.links.into_iter().filter(|s| inside(&s.0)).collect(),
            text,
        }
    }

    fn inline(&mut self, events: &mut Events, before: &'static str) -> Rich {
        let mut inline = Inline::default();
        while let Some(event) = events.peek() {
            if !inline.event(event) {
                break;
            }
            events.next();
        }
        self.rich(inline, before)
    }

    /// Everything up to the end of the enclosing container, whose end is consumed too.
    fn nodes(&mut self, events: &mut Events) -> Vec<Node> {
        let mut out = Vec::new();
        while let Some(event) = events.peek() {
            // Tight list items have their text without a paragraph around it.
            if Inline::default().event(event) {
                let text = self.inline(events, "\n");
                if !text.text.is_empty() {
                    out.push(Node::Paragraph(text));
                }
                continue;
            }
            let Some(event) = events.next() else { break };
            match event {
                Event::Start(Tag::Paragraph) => {
                    let text = self.inline(events, "\n\n");
                    out.push(Node::Paragraph(text));
                    events.next();
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    let text = self.inline(events, "\n\n");
                    out.push(Node::Heading(level as usize, text));
                    events.next();
                }
                Event::Start(Tag::CodeBlock(_)) => {
                    let mut code = Inline::default();
                    for event in events.by_ref() {
                        match event {
                            Event::Text(text) => code.text.push_str(&text),
                            Event::End(TagEnd::CodeBlock) => break,
                            _ => {}
                        }
                    }
                    code.text = code.text.replace('\t', "    ").replace('\r', "");
                    out.push(Node::Code(self.rich(code, "\n\n")));
                }
                Event::Start(Tag::List(start)) => {
                    let items = self.items(events);
                    out.push(Node::List(start, items));
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    let nodes = self.nested(events);
                    if self.depth < MAX_DEPTH {
                        out.push(Node::Quote(nodes));
                    } else {
                        out.extend(nodes);
                    }
                }
                Event::Start(Tag::Table(alignment)) => out.push(Node::Table(self.table(events, &alignment))),
                Event::Rule => out.push(Node::Rule),
                Event::Start(Tag::HtmlBlock) => {
                    for event in events.by_ref() {
                        if matches!(event, Event::End(TagEnd::HtmlBlock)) {
                            break;
                        }
                    }
                }
                Event::Start(_) => out.extend(self.nested(events)),
                Event::End(_) => break,
                _ => {}
            }
        }
        out
    }

    fn nested(&mut self, events: &mut Events) -> Vec<Node> {
        self.depth += 1;
        let nodes = self.nodes(events);
        self.depth -= 1;
        nodes
    }

    fn items(&mut self, events: &mut Events) -> Vec<Item> {
        let mut items = Vec::new();
        while let Some(event) = events.next() {
            match event {
                Event::Start(Tag::Item) => {
                    let checked = match events.peek() {
                        Some(Event::TaskListMarker(checked)) => Some(*checked),
                        _ => None,
                    };
                    if checked.is_some() {
                        events.next();
                    }
                    let nodes = self.nested(events);
                    items.push(Item { checked, nodes });
                }
                Event::End(_) => break,
                _ => {}
            }
        }
        items
    }

    fn table(&mut self, events: &mut Events, alignment: &[Alignment]) -> Table {
        let mut head = Vec::new();
        let mut rows = Vec::new();
        let mut row = Vec::new();
        while let Some(event) = events.next() {
            match event {
                Event::Start(Tag::TableCell) => {
                    let before = if row.is_empty() { "\n" } else { "\t" };
                    row.push(self.inline(events, before));
                    events.next();
                }
                Event::End(TagEnd::TableHead) => head = std::mem::take(&mut row),
                Event::End(TagEnd::TableRow) => rows.push(std::mem::take(&mut row)),
                Event::End(TagEnd::Table) => break,
                _ => {}
            }
        }
        let right = alignment
            .iter()
            .enumerate()
            .map(|(i, alignment)| match alignment {
                Alignment::Right => true,
                Alignment::None => {
                    let mut cells = rows
                        .iter()
                        .filter_map(|row| row.get(i))
                        .map(|cell| cell.text.as_ref())
                        .filter(|text| !matches!(*text, "" | "-" | "–" | "—"))
                        .peekable();
                    cells.peek().is_some() && cells.all(numeric)
                }
                _ => false,
            })
            .collect();
        Table { right, head, rows, widths: RefCell::default() }
    }
}

/// A figure with a sign and a unit, but not a date or a sentence that starts with a number.
fn numeric(text: &str) -> bool {
    let digits = text.chars().filter(char::is_ascii_digit).count();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let first = text.trim_start_matches(['+', '-', '−', '±', '~', '≈', '<', '>', '€', '$', '£', ' ', '\u{a0}']);
    digits > 0
        && letters <= 4
        && first.starts_with(|c: char| c.is_ascii_digit())
        && !text.contains(':')
        && text.matches('-').count() < 2
        && !(text.matches('.').count() == 2 && text.len() <= 10 && !text.contains(".000"))
}

/// Completes text that is still being written, so that half a table or an open `**`
/// already looks like what it is going to be.
fn repair(source: &str) -> String {
    let mut text = source.trim_end_matches(['\n', '\r']).to_owned();
    let ends_with_line = text.len() < source.len();
    let start = |text: &str| text.rfind('\n').map_or(0, |i| i + 1);

    if !ends_with_line {
        // The beginning of a heading, list item, rule or fence is not text yet.
        let line = text[start(&text)..].trim();
        let marker = !line.is_empty()
            && (line.chars().all(|c| "#-*_=+>`~|".contains(c)) && line != "```"
                || line.strip_suffix(['.', ')']).is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())));
        if marker {
            text.truncate(start(&text));
        }
    }
    let fences = text.lines().filter(|l| l.trim_start().starts_with("```")).count();
    if fences % 2 == 1 {
        return text;
    }

    let paragraph = text.rfind("\n\n").map_or(0, |i| i + 2);
    let table = text[paragraph..].trim_start().starts_with('|');
    if table {
        let lines: Vec<&str> = text[paragraph..].trim_start().lines().collect();
        let columns = lines[0].trim().trim_matches('|').split('|').count();
        let delimiter = lines.get(1).is_some_and(|l| l.contains("--"));
        if !delimiter || lines.len() == 2 {
            // Without its second line it is not a table yet, only bars. Show the header.
            let head = format!("{}|\n|{}", lines[0].trim_end().trim_end_matches('|'), "---|".repeat(columns));
            let from = paragraph + text[paragraph..].len() - text[paragraph..].trim_start().len();
            let aligned = delimiter && lines[1].trim().trim_matches('|').split('|').count() == columns;
            if !aligned {
                text.truncate(from);
                text.push_str(&head);
            }
            return text;
        }
    }
    let from = if table { start(&text) } else { paragraph };
    let line = text.split_off(from);
    text.push_str(&close_inline(&line));
    text
}

/// Closes open emphasis, code and links at the end of a paragraph.
fn close_inline(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + 4);
    // Open markers and where they stand in `out`.
    let mut open: Vec<(&str, usize)> = Vec::new();
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        let in_code = open.last().is_some_and(|o| o.0 == "`");
        if c == '\\' && !in_code {
            let length = 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
            out.push_str(&rest[..length]);
            rest = &rest[length..];
            continue;
        }
        if c == '[' && !in_code {
            match link(rest) {
                Link::Complete(length) => {
                    out.push_str(&rest[..length]);
                    rest = &rest[length..];
                }
                // Show the words of an unfinished link, not its address.
                Link::Open(label) => {
                    out.push_str(label);
                    rest = "";
                }
                Link::None => {
                    out.push('[');
                    rest = &rest[1..];
                }
            }
            continue;
        }
        let marker = ["**", "~~", "`", "*"].into_iter().find(|m| rest.starts_with(*m));
        let Some(marker) = marker.filter(|m| !in_code || *m == "`") else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        let after = rest[marker.len()..].chars().next();
        if let Some(at) = open.iter().rposition(|o| o.0 == marker) {
            open.truncate(at);
        } else if after.is_none_or(|c| !c.is_whitespace()) {
            // A star between spaces is a bullet or a multiplication.
            open.push((marker, out.len()));
        }
        out.push_str(marker);
        rest = &rest[marker.len()..];
    }
    while let Some((marker, at)) = open.pop() {
        if out[at + marker.len()..].trim().is_empty() {
            out.truncate(at);
        } else {
            // Emphasis cannot end after a space.
            out.truncate(out.trim_end().len());
            // Half of a closing "**" was already read as an opened and empty "*".
            out.push_str(marker);
        }
    }
    out
}

enum Link<'a> {
    Complete(usize),
    Open(&'a str),
    None,
}

fn link(text: &str) -> Link<'_> {
    let Some(end) = text.find(']') else {
        let label = &text[1..];
        // A task box or a footnote is no link.
        return if label.trim().len() < 2 { Link::None } else { Link::Open(label) };
    };
    let label = &text[1..end];
    let rest = &text[end + 1..];
    if let Some(target) = rest.strip_prefix('(') {
        return match target.find(')') {
            Some(close) => Link::Complete(end + 2 + close + 1),
            None => Link::Open(label),
        };
    }
    Link::None
}

// Drawing ------------------------------------------------------------------------------------

/// What every part needs to draw itself.
struct Draw {
    scale: f32,
    view: Entity<BlockView>,
    /// Layouts of all texts of this frame, for finding the text under the mouse.
    layouts: Rc<RefCell<Vec<(usize, TextLayout)>>>,
    selection: Option<(Place, Place)>,
    hovered: Option<(usize, usize)>,
    copied: Option<usize>,
}

impl Markdown {
    pub fn render(&mut self, scale: f32, window: &mut Window, cx: &mut Context<BlockView>) -> AnyElement {
        let focus = self.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        // The selection belongs to the block that has the focus, so there is only ever one.
        let focused = focus.is_focused(window);
        let selection = self.selection.filter(|_| focused);
        let draw = Draw {
            scale,
            view: cx.entity(),
            layouts: Rc::default(),
            selection: selection.map(ordered),
            hovered: self.hovered,
            copied: self.copied,
        };
        let content = draw.nodes(&self.nodes, false, window);
        div()
            .relative()
            .w_full()
            // Taking the focus on every click would steal it from the text field.
            .when(selection.is_some() || self.selecting, |el| {
                el.track_focus(&focus).on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                    let key = &event.keystroke;
                    if key.modifiers.secondary(cx)
                        && key.key == "c"
                        && let Content::Text(text) = &view.content
                        && let Some(text) = text.selected_text()
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        cx.stop_propagation();
                    }
                }))
            })
            // First, so that buttons painted later get the mouse before the text does.
            .child(mouse(&draw, self, focus))
            .child(content)
            .into_any_element()
    }
}

fn distance(bounds: Bounds<Pixels>, at: Point<Pixels>) -> (f32, f32) {
    let outside = |v: Pixels, lo: Pixels, hi: Pixels| f32::from((lo - v).max(v - hi).max(px(0.)));
    (
        outside(at.y, bounds.top(), bounds.bottom()),
        outside(at.x, bounds.left(), bounds.right()),
    )
}

/// The letter exactly under the mouse.
fn place_at(layouts: &[(usize, TextLayout)], at: Point<Pixels>) -> Option<Place> {
    let (id, layout) = layouts.iter().find(|(_, l)| l.bounds().contains(&at))?;
    Some((*id, layout.index_for_position(at).ok()?))
}

/// The closest place in the text, for dragging beyond its edge.
fn nearest(layouts: &[(usize, TextLayout)], at: Point<Pixels>) -> Option<Place> {
    let (id, layout) = layouts.iter().min_by(|a, b| {
        let (a, b) = (distance(a.1.bounds(), at), distance(b.1.bounds(), at));
        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
    })?;
    let index = if at.y > layout.bounds().bottom() {
        layout.len()
    } else {
        layout.index_for_position(at).unwrap_or_else(|index| index)
    };
    Some((*id, index.min(layout.len())))
}

fn mouse(draw: &Draw, text: &Markdown, focus: FocusHandle) -> impl IntoElement + use<> {
    let layouts = draw.layouts.clone();
    let view = draw.view.clone();
    let preview = draw.view.clone();
    let (selecting, over_link) = (text.selecting, text.hovered.is_some());
    let update = move |cx: &mut App, change: &mut dyn FnMut(&mut Markdown) -> bool| {
        view.update(cx, |view, cx| {
            if let Content::Text(text) = &mut view.content
                && change(text)
            {
                cx.notify();
            }
        });
    };
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            let over_text = place_at(&layouts.borrow(), window.mouse_position()).is_some();
            if over_link {
                window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
            } else if over_text || selecting {
                window.set_cursor_style(CursorStyle::IBeam, &hitbox);
            }
            window.on_mouse_event({
                let (layouts, hitbox, update) = (layouts.clone(), hitbox.clone(), update.clone());
                let focus = focus.clone();
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble
                        || event.button != MouseButton::Left
                        || !hitbox.is_hovered(window)
                    {
                        return;
                    }
                    let place = place_at(&layouts.borrow(), event.position);
                    let mut focused = false;
                    let mut pressed_link = false;
                    update(cx, &mut |text| {
                        pressed_link = place.is_some_and(|(id, at)| find_link(&text.nodes, id, at).is_some());
                        text.selection = place.map(|place| (place, place));
                        // Two clicks take the word, three the whole paragraph.
                        if let Some((id, at)) = place
                            && event.click_count > 1
                        {
                            let words = &text.texts[id].1;
                            let range = if event.click_count == 2 { word(words, at) } else { 0..words.len() };
                            text.selection = Some(((id, range.start), (id, range.end)));
                            focused = true;
                        }
                        text.selecting = place.is_some();
                        true
                    });
                    if focused {
                        window.focus(&focus, cx);
                        window.prevent_default();
                    }
                    if pressed_link {
                        cx.stop_propagation();
                    }
                }
            });
            window.on_mouse_event({
                let (layouts, hitbox, update) = (layouts.clone(), hitbox.clone(), update.clone());
                let shown = over_text;
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    if !selecting {
                        let place = hitbox
                            .is_hovered(window)
                            .then(|| place_at(&layouts.borrow(), event.position))
                            .flatten();
                        update(cx, &mut |text| {
                            let link = place.and_then(|(id, at)| Some((id, find_link(&text.nodes, id, at)?)));
                            let changed = text.hovered != link || place.is_some() != shown;
                            text.hovered = link;
                            changed
                        });
                        return;
                    }
                    if event.pressed_button != Some(MouseButton::Left) {
                        update(cx, &mut |text| std::mem::take(&mut text.selecting));
                        return;
                    }
                    // The app must not drag the block while text is being selected.
                    cx.stop_propagation();
                    if let Some(place) = nearest(&layouts.borrow(), event.position) {
                        let mut started = false;
                        update(cx, &mut |text| {
                            let Some((from, to)) = &mut text.selection else {
                                return false;
                            };
                            started = *from != place;
                            std::mem::replace(to, place) != place
                        });
                        if started {
                            window.focus(&focus, cx);
                        }
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                    return;
                }
                let mut open = None;
                update(cx, &mut |text| {
                    let still = text.selection.is_some_and(|(a, b)| a == b);
                    if text.selecting && still && hitbox.is_hovered(window)
                        && let Some(((id, at), _)) = text.selection
                        && let Some(link) = find_link(&text.nodes, id, at)
                        && let Some((end_id, end_at)) = place_at(&layouts.borrow(), event.position)
                        && end_id == id && find_link(&text.nodes, id, end_at) == Some(link)
                    {
                        open = find_url(&text.nodes, id, link).and_then(|url| preview_url(url, false));
                    }
                    if still {
                        text.selection = None;
                    }
                    std::mem::take(&mut text.selecting)
                });
                if let Some(url) = open {
                    preview.update(cx, |_, cx| cx.emit(BlockEvent::Preview(url)));
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn word(text: &str, at: usize) -> Range<usize> {
    let inside = |c: char| c.is_alphanumeric() || c == '_';
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|(_, c)| inside(*c))
        .last()
        .map_or(at, |(i, _)| i);
    let end = text[at..].find(|c| !inside(c)).map_or(text.len(), |i| at + i);
    start..end
}

fn find(nodes: &[Node], id: usize) -> Option<&Rich> {
    nodes.iter().find_map(|node| match node {
        Node::Paragraph(text) | Node::Heading(_, text) | Node::Code(text) => (text.id == id).then_some(text),
        Node::List(_, items) => items.iter().find_map(|item| find(&item.nodes, id)),
        Node::Quote(nodes) => find(nodes, id),
        Node::Table(table) => table.head.iter().chain(table.rows.iter().flatten()).find(|c| c.id == id),
        Node::Rule => None,
    })
}

fn find_link(nodes: &[Node], id: usize, at: usize) -> Option<usize> {
    find(nodes, id)?.links.iter().position(|(range, _)| range.contains(&at))
}

fn find_url(nodes: &[Node], id: usize, link: usize) -> Option<&str> {
    Some(find(nodes, id)?.links.get(link)?.1.as_str())
}

impl Draw {
    fn s(&self, v: f32) -> Pixels {
        px(v * self.scale)
    }

    fn nodes(&self, nodes: &[Node], tight: bool, window: &mut Window) -> Div {
        let mut out = div().flex().flex_col().w_full().min_w_0();
        for (i, node) in nodes.iter().enumerate() {
            let above = match (i.checked_sub(1).map(|i| &nodes[i]), node) {
                (None, _) => 0.,
                (Some(Node::Heading(..)), Node::Heading(..)) => 12.,
                (_, Node::Heading(1, _)) => 32.,
                (_, Node::Heading(2, _)) => 28.,
                (_, Node::Heading(..)) => 22.,
                (Some(Node::Heading(..)), Node::Table(_) | Node::Code(_)) => 12.,
                (Some(Node::Heading(..)), _) => 8.,
                (_, Node::Rule) | (Some(Node::Rule), _) => 20.,
                _ if tight => 4.,
                (Some(Node::Table(_)), Node::Table(_)) => 28.,
                (_, Node::Table(_) | Node::Code(_)) | (Some(Node::Table(_) | Node::Code(_)), _) => 16.,
                _ => 12.,
            };
            out = out.child(self.node(node, window).mt(self.s(above)));
        }
        out
    }

    fn node(&self, node: &Node, window: &mut Window) -> Div {
        let s = |v: f32| self.s(v);
        match node {
            Node::Paragraph(text) => div().w_full().max_w(s(MEASURE)).child(self.text(text)),
            Node::Heading(level, text) => {
                let (size, line) = match level {
                    1 => (26., 34.),
                    2 => (20., 28.),
                    3 => (16.5, 24.),
                    _ => (15., 24.),
                };
                div()
                    .w_full()
                    .max_w(s(MEASURE))
                    .text_size(s(size))
                    .line_height(s(line))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.text(text))
            }
            Node::Code(text) => self.code(text),
            Node::List(start, items) => self.list(*start, items, window),
            Node::Quote(nodes) => div()
                .w_full()
                .max_w(s(MEASURE))
                .pl(s(16.))
                .border_l(s(2.).max(px(1.)))
                .border_color(theme::border())
                .text_color(theme::muted())
                .child(self.nodes(nodes, false, window)),
            Node::Table(table) => self.table(table, window),
            Node::Rule => div().w_full().h(px(1.)).bg(theme::border()),
        }
    }

    fn text(&self, rich: &Rich) -> Div {
        let highlights = rich.spans.iter().map(|(range, look)| {
            let hovered = self.hovered.is_some_and(|(id, link)| {
                id == rich.id && rich.links.get(link).is_some_and(|l| l.0.start <= range.start && range.end <= l.0.end)
            });
            let style = HighlightStyle {
                color: look.link.then(theme::accent),
                font_weight: look.bold.then_some(FontWeight::SEMIBOLD),
                font_style: look.italic.then_some(FontStyle::Italic),
                strikethrough: look.strike.then(|| StrikethroughStyle {
                    thickness: px(1.),
                    color: None,
                }),
                underline: (look.link && hovered).then(|| UnderlineStyle {
                    thickness: px(1.),
                    color: Some(theme::accent()),
                    wavy: false,
                }),
                ..Default::default()
            };
            (range.clone(), style)
        });
        let mono = rich
            .spans
            .iter()
            .filter(|(_, look)| look.code)
            .map(|(range, _)| (range.clone(), theme::MONO.into()));
        let styled = StyledText::new(rich.text.clone())
            .with_highlights(highlights.collect::<Vec<_>>())
            .with_font_family_overrides(mono.collect::<Vec<_>>());
        let layout = styled.layout().clone();
        self.layouts.borrow_mut().push((rich.id, layout.clone()));

        let chips: Vec<Range<usize>> =
            rich.spans.iter().filter(|(_, look)| look.code).map(|(range, _)| range.clone()).collect();
        let selected = self.selection.and_then(|(start, end)| {
            if rich.id < start.0 || rich.id > end.0 {
                return None;
            }
            let from = if rich.id == start.0 { start.1 } else { 0 };
            let to = if rich.id == end.0 { end.1 } else { rich.text.len() };
            (from < to).then_some(from..to)
        });
        let text = rich.text.clone();
        let scale = self.scale;
        let behind = canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let line = layout.line_height();
                for range in &chips {
                    for bounds in range_bounds(&layout, &text, range.clone()) {
                        let inset = (line - px(20. * scale)).max(px(0.)) / 2.;
                        let chip = Bounds::new(
                            bounds.origin + point(px(-3. * scale), inset),
                            size(bounds.size.width + px(6. * scale), line - inset * 2.),
                        );
                        window.paint_quad(fill(chip, theme::subtle()).corner_radii(px(4. * scale)));
                    }
                }
                for bounds in selected.iter().flat_map(|r| range_bounds(&layout, &text, r.clone())) {
                    window.paint_quad(fill(bounds, selection_color()));
                }
            },
        );
        div()
            .relative()
            .min_w_0()
            .child(behind.absolute().top_0().left_0().size_full())
            .child(styled)
    }

    fn code(&self, text: &Rich) -> Div {
        let s = |v: f32| self.s(v);
        let id = text.id;
        let copied = self.copied == Some(id);
        let view = self.view.clone();
        let source = text.text.clone();
        let button = div()
            .id(("copy", id))
            .absolute()
            .top(s(8.))
            .right(s(8.))
            .px(s(8.))
            .py(s(3.))
            .rounded(s(6.))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .cursor_pointer()
            .text_size(s(12.))
            .line_height(s(16.))
            .text_color(theme::muted())
            .hover(|el| el.text_color(theme::text()))
            .when(!copied, |el| el.invisible().group_hover("code", |el| el.visible()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(source.to_string()));
                view.update(cx, |_, cx| copied_code(id, cx));
            })
            .child(if copied { "Kopiert" } else { "Kopieren" });
        div()
            .group("code")
            .relative()
            .w_full()
            .rounded(s(8.))
            .bg(theme::subtle())
            .child(
                div()
                    .id(("code", id))
                    .w_full()
                    .overflow_x_scroll()
                    // The wheel belongs to the canvas.
                    .restrict_scroll_to_axis()
                    .px(s(16.))
                    .py(s(14.))
                    .font_family(theme::MONO)
                    .text_size(s(13.))
                    .line_height(s(20.))
                    .whitespace_nowrap()
                    .child(self.text(text)),
            )
            .child(button)
    }

    fn list(&self, start: Option<u64>, items: &[Item], window: &mut Window) -> Div {
        let s = |v: f32| self.s(v);
        // Wide enough for the largest number.
        let digits = start.map_or(1, |n| (n + items.len() as u64).to_string().len());
        let indent = 14. + 8. * digits as f32;
        let mut out = div().flex().flex_col().w_full().max_w(s(MEASURE)).gap(s(4.));
        for (i, item) in items.iter().enumerate() {
            let marker = match (item.checked, start) {
                (Some(checked), _) => self.checkbox(checked).into_any_element(),
                (None, Some(start)) => div()
                    .font_features(tabular())
                    .text_color(theme::muted())
                    .child(format!("{}.", start + i as u64))
                    .into_any_element(),
                (None, None) => div()
                    .mt(s(9.5))
                    .ml(s(4.))
                    .size(s(5.))
                    .rounded(s(2.5))
                    .bg(theme::faint())
                    .into_any_element(),
            };
            out = out.child(
                div()
                    .flex()
                    .w_full()
                    .child(div().flex_none().w(s(indent)).child(marker))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(item.checked == Some(true), |el| el.text_color(theme::muted()))
                            .child(self.nodes(&item.nodes, true, window)),
                    ),
            );
        }
        out
    }

    fn checkbox(&self, checked: bool) -> Div {
        let s = |v: f32| self.s(v);
        let scale = self.scale;
        div()
            .mt(s(5.))
            .size(s(14.))
            .rounded(s(4.))
            .border_1()
            .border_color(if checked { theme::accent() } else { theme::faint() })
            .when(checked, |el| {
                let tick = canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let mut pen = crate::chart::pen::Pen { origin: bounds.origin, s: scale, window, cx };
                        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                        let points = [(0.24, 0.52), (0.43, 0.70), (0.76, 0.32)].map(|(x, y)| (x * w, y * h));
                        pen.line(&points, 1.6 * scale, theme::surface());
                    },
                );
                el.bg(theme::accent()).child(tick.size_full())
            })
    }

    fn table(&self, table: &Table, window: &mut Window) -> Div {
        let s = |v: f32| self.s(v);
        if table.widths.borrow().is_empty() {
            *table.widths.borrow_mut() = column_widths(table, window);
        }
        let widths = table.widths.borrow().clone();
        const GAP: f32 = 28.;
        let row = |cells: &[Rich], head: bool| {
            let mut out = div().flex().w_full();
            for (i, (natural, least)) in widths.iter().enumerate() {
                let gap = if i + 1 < widths.len() { GAP } else { 0. };
                let right = table.right.get(i).copied().unwrap_or(false);
                out = out.child(
                    div()
                        .flex_grow(*natural)
                        .flex_shrink(1.)
                        .flex_basis(s(natural + gap))
                        .min_w(s(least + gap))
                        .pr(s(gap))
                        .when(right, |el| el.text_right().font_features(tabular()))
                        .children(cells.get(i).map(|cell| self.text(cell))),
                );
            }
            if head {
                out.pb(s(8.))
                    .border_b_1()
                    .border_color(theme::faint().opacity(0.6))
                    .text_size(s(13.))
                    .line_height(s(20.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::muted())
            } else {
                out.py(s(9.)).text_size(s(14.)).line_height(s(21.))
            }
        };
        // Short columns pulled apart over the full width are hard to follow.
        let most = (widths.iter().map(|w| w.0 + GAP).sum::<f32>() * 1.5).max(MEASURE);
        let least: f32 = widths.iter().map(|w| w.1 + GAP).sum::<f32>() - GAP;
        let mut body = div().flex().flex_col().w_full().min_w(s(least)).child(row(&table.head, true));
        for (i, cells) in table.rows.iter().enumerate() {
            let last = i + 1 == table.rows.len();
            body = body.child(
                row(cells, false).when(!last, |el| el.border_b_1().border_color(theme::border())),
            );
        }
        let id = table.head.first().map_or(0, |c| c.id);
        div().w_full().child(
            div()
                .id(("table", id))
                .w_full()
                .max_w(s(most))
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .child(body),
        )
    }
}

fn copied_code(id: usize, cx: &mut Context<BlockView>) {
    let set = |view: &mut BlockView, copied: Option<usize>| {
        if let Content::Text(text) = &mut view.content {
            text.copied = copied;
        }
    };
    cx.spawn(async move |view, cx| {
        view.update(cx, |view, cx| {
            set(view, Some(id));
            cx.notify();
        })
        .ok();
        cx.background_executor().timer(Duration::from_millis(1500)).await;
        view.update(cx, |view, cx| {
            set(view, None);
            cx.notify();
        })
        .ok();
    })
    .detach();
}

fn selection_color() -> Hsla {
    theme::accent().opacity(0.18)
}

/// Where a part of the text is on screen, one rectangle per line.
fn range_bounds(layout: &TextLayout, text: &str, range: Range<usize>) -> Vec<Bounds<Pixels>> {
    let line = layout.line_height();
    let left = layout.bounds().left();
    let mut out: Vec<Bounds<Pixels>> = Vec::new();
    let Some(part) = text.get(range.clone()) else {
        return out;
    };
    for (i, c) in part.char_indices() {
        let at = range.start + i;
        let (Some(from), Some(to)) = (
            layout.position_for_index(at),
            layout.position_for_index(at + c.len_utf8()),
        ) else {
            continue;
        };
        // The index at a wrap counts as the end of the upper line.
        let start = if from.y == to.y { from.x } else { left };
        match out.last_mut() {
            Some(last) if last.top() == to.y => last.size.width = to.x - last.left(),
            _ if to.x > start => out.push(Bounds::new(point(start, to.y), size(to.x - start, line))),
            _ => {}
        }
    }
    out
}

/// Widths of the longest cell and the longest word of each column.
fn column_widths(table: &Table, window: &Window) -> Vec<(f32, f32)> {
    let measure = |text: &str, size: f32, weight: FontWeight, figures: bool| {
        let mut font = font(theme::FONT);
        font.weight = weight;
        if figures {
            font.features = tabular();
        }
        let run = TextRun {
            len: text.len(),
            font,
            color: theme::text(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(text.to_owned().into(), px(size), &[run], None);
        // A word needs room for the space behind it, or that starts the next line.
        f32::from(line.width()).ceil() + 5.
    };
    (0..table.head.len())
        .map(|i| {
            let head = table.head.get(i).map(|c| (c, 13.));
            let cells = table.rows.iter().filter_map(|r| r.get(i)).map(|c| (c, 14.));
            let mut widest = (0f32, 0f32);
            // Figures never wrap.
            let whole = table.right.get(i) == Some(&true);
            for (cell, size) in head.into_iter().chain(cells) {
                let bold = size < 14. || cell.spans.iter().any(|s| s.1.bold || s.1.code);
                let weight = if bold { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
                // Code is set wider than text.
                let wider = if cell.spans.iter().any(|s| s.1.code) { 1.15 } else { 1. };
                for line in cell.text.lines() {
                    widest.0 = widest.0.max(measure(line, size, weight, whole) * wider);
                }
                let longest = cell.text.split_whitespace().max_by_key(|w| w.chars().count());
                let least = if whole { Some(cell.text.as_ref()).filter(|t| !t.contains('\n')) } else { longest };
                if let Some(least) = least {
                    widest.1 = widest.1.max((measure(least, size, weight, whole) * wider).min(240.));
                }
            }
            (widest.0.clamp(12., 520.), widest.1.max(12.))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(source: &str) -> Vec<Node> {
        Reader::default().read(source).0
    }

    fn live(source: &str) -> String {
        format!("{:?}", read(&repair(source)))
    }

    fn texts(source: &str) -> Vec<String> {
        let (_, texts) = Reader::default().read(source);
        texts.into_iter().map(|t| t.1.to_string()).collect()
    }

    #[test]
    fn keeps_structure_and_text() {
        let source = "# Titel\n\nEin **fetter** Text.\n\n- a\n- b\n  1. c\n\n> Zitat\n\n```rust\nlet x;\n```\n\n| A | B |\n|---|---|\n| x | 1,5 |";
        assert_eq!(
            texts(source),
            ["Titel", "Ein fetter Text.", "a", "b", "c", "Zitat", "let x;", "A", "B", "x", "1,5"]
        );
        let nodes = read(source);
        let Some(Node::Table(table)) = nodes.last() else { panic!("{nodes:?}") };
        assert_eq!(table.right, [false, true]);
    }

    #[test]
    fn finds_web_links_only() {
        let nodes = read("[a](https://a.de) [b](file:///c) siehe https://c.de/x_y, dort.");
        let Node::Paragraph(text) = &nodes[0] else { panic!() };
        let urls: Vec<&str> = text.links.iter().map(|l| l.1.as_str()).collect();
        assert_eq!(urls, ["https://a.de", "https://c.de/x_y"]);
        assert_eq!(text.text.as_ref(), "a b siehe https://c.de/x_y, dort.");
        assert_eq!(&text.text[text.links[1].0.clone()], "https://c.de/x_y");
    }

    #[test]
    fn open_markers_are_closed_while_streaming() {
        for (source, expected) in [
            ("Ein **fet", "Ein **fet**"),
            ("Ein **fett*", "Ein **fett**"),
            ("Ein **", "Ein "),
            ("Ein *k", "Ein *k*"),
            ("`co", "`co`"),
            ("a `x * y` und **b", "a `x * y` und **b**"),
            ("2 * 3", "2 * 3"),
            ("Siehe [die Quelle](https://ex", "Siehe die Quelle"),
            ("Siehe [die Que", "Siehe die Que"),
            ("**[Quelle](https://a.de)", "**[Quelle](https://a.de)**"),
            ("- a\n-", "- a\n"),
            ("Text\n--", "Text\n"),
            ("#", ""),
            ("```rust\nlet **x", "```rust\nlet **x"),
        ] {
            assert_eq!(repair(source), expected, "{source:?}");
        }
    }

    #[test]
    fn half_a_table_is_already_a_table() {
        for source in [
            "| Stadt | Einw",
            "| Stadt | Einwohner |\n",
            "| Stadt | Einwohner |\n|--",
            "| Stadt | Einwohner |\n|---|--:|",
            "| Stadt | Einwohner |\n|---|---|\n| Ber",
            "Text\n\n| Stadt | Einwohner |\n|---|---|\n| **Ber",
        ] {
            let nodes = live(source);
            assert!(nodes.contains("Table(") && !nodes.contains('|') && !nodes.contains("**"), "{source:?} {nodes}");
        }
    }

    #[test]
    fn any_prefix_can_be_read() {
        let source = "# Ä [x] **b *c* `d`**\n\n1. [ ] a\\\n2. ~~b~~ [l](https://ü.de \"t\")\n\n| ä | b |\n|:-|-:|\n| `|` | 2 |\n\n---\n```\nx\n```\n<b>h</b>\n> > q\\";
        for (i, _) in source.char_indices() {
            live(&source[..i]);
        }
        live(&">".repeat(5000));
        live(&"- ".repeat(3000));
        live(&"[".repeat(3000));
    }

    #[test]
    fn figures_are_recognised() {
        for text in ["12", "1.234,5 €", "+8 %", "−3", "$4.2M", "~20 km", "1.000.000"] {
            assert!(numeric(text), "{text}");
        }
        for text in ["", "a", "12:30", "01.02.2026", "2026-01-02", "3 von 5 Eiern", "Q1"] {
            assert!(!numeric(text), "{text}");
        }
    }

    #[test]
    fn copies_across_paragraphs() {
        let mut text = Markdown::new("Eins\n\nzwei\n\n| a | b |\n|---|---|\n| c | d |", false);
        text.selection = Some(((3, 1), (0, 2)));
        assert_eq!(text.selected_text().unwrap(), "ns\n\nzwei\na\tb");
        assert_eq!(word("Hallo schöne Welt", 9), 6..13);
    }
}

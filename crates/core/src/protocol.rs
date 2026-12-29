//! Streaming parser for the tags described in `guide.md`.

use crate::model::{Block, Canvas, Kind, Space, Width};
use crate::spatial::Layout;
use serde_json::{Map, Value};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Creates the block, or replaces the content of an existing one with this id.
    Open {
        id: String,
        kind: Kind,
        title: Option<String>,
        width: Option<Width>,
        after: Option<String>,
    },
    /// More text for the open block.
    Append {
        id: String,
        text: String,
    },
    Close {
        id: String,
    },
    /// JSON merge patch for a structured block.
    Patch {
        id: String,
        json: String,
    },
    Remove {
        id: String,
    },
    Layout(Layout),
    Clear,
    Title(String),
    /// Text outside every tag.
    Stray(String),
}

/// Text outside of tags is collected in a block with this id, or `notiz-2` and
/// so on if an earlier reply already left one.
const NOTE: &str = "notiz";

/// A tag that is spread over lines is given up after this many bytes.
const MAX_TAG: usize = 2000;

/// Reads one reply. Call `finish` at its end, also after a cancelled run.
#[derive(Default)]
pub struct Parser {
    /// Input that cannot be judged yet.
    buf: String,
    body: Option<Body>,
    /// A code fence outside of blocks: wraps the tags if one follows, else it is text.
    fence: Option<String>,
    in_code: bool,
    stray: Stray,
    unnamed: usize,
}

#[derive(Default, PartialEq)]
enum Stray {
    #[default]
    None,
    /// The last thing was stray text.
    Line,
    /// There was a gap since, so the next text is a new paragraph.
    Gap,
}

struct Body {
    id: String,
    kind: Kind,
    /// Collects the JSON of a patch, which is only useful as a whole.
    patch: Option<String>,
    /// Still on the line of the opening tag.
    first: bool,
    /// The start of the current line was already passed on.
    mid: bool,
    /// Line breaks to write before the next text. Dropped at the end.
    gap: String,
    written: bool,
}

impl Body {
    /// Only markdown can contain lines that look like tags or fences.
    fn is_text(&self) -> bool {
        self.patch.is_none() && self.kind == Kind::Text
    }

    fn ends(&self) -> &'static [&'static str] {
        if self.patch.is_some() {
            &["</patch>", "</block>"]
        } else {
            &["</block>"]
        }
    }

    /// Whether the closing tag also counts at the end of a line with content.
    fn closes_inline(&self) -> bool {
        self.first || !self.is_text()
    }

    /// Whether this line belongs to the next tag because the closing one is missing.
    fn is_next_tag(&self, line: &str) -> bool {
        match Tag::parse(line, false) {
            Some((tag, _)) if self.is_text() => tag.name == "block" && tag.get("id").is_some(),
            Some((tag, _)) => !tag.end,
            None => false,
        }
    }

    /// Whether an unfinished line may still turn out to be a tag or a fence.
    fn undecided(&self, line: &str) -> bool {
        let line = line.trim_start();
        let tag = |name: &&str| {
            name.starts_with(line)
                || line
                    .strip_prefix(*name)
                    .is_some_and(|rest| rest.starts_with([' ', '\t', '/', '>']))
        };
        let end = |end: &&str| {
            end.starts_with(line)
                || line
                    .strip_prefix(*end)
                    .is_some_and(|rest| rest.trim().is_empty())
        };
        line.is_empty()
            || self.ends().iter().any(end)
            || if self.is_text() {
                tag(&"<block")
            } else {
                "```".starts_with(line)
                    || line.starts_with("```")
                    || ["<block", "<patch", "<remove", "<clear", "<canvas", "<layout"]
                        .iter()
                        .any(tag)
            }
    }

    /// Splits an unfinished line before what may be the closing tag.
    fn split_end<'a>(&self, line: &'a str) -> (&'a str, &'a str) {
        if self.closes_inline()
            && let Some(at) = line.rfind('<')
        {
            let tail = line[at..].trim_end();
            if self.ends().iter().any(|end| end.starts_with(tail)) {
                return line.split_at(at);
            }
        }
        (line, "")
    }

    fn write(&mut self, text: &str, ops: &mut Vec<Op>) {
        if text.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.gap) + text;
        self.written = true;
        match &mut self.patch {
            Some(json) => json.push_str(&text),
            None => ops.push(Op::Append {
                id: self.id.clone(),
                text,
            }),
        }
    }

    fn line_break(&mut self) {
        if self.written {
            self.gap.push('\n');
        }
        self.mid = false;
        self.first = false;
    }
}

impl Parser {
    /// Takes any slice of the stream, even half a tag.
    pub fn feed(&mut self, text: &str) -> Vec<Op> {
        let mut ops = Vec::new();
        self.buf.extend(text.chars().filter(|c| *c != '\r'));
        loop {
            let more = match self.body {
                Some(_) => self.step_body(&mut ops),
                None => self.step_outside(&mut ops),
            };
            if !more {
                return ops;
            }
        }
    }

    /// Flushes what is buffered and closes an open block.
    pub fn finish(&mut self) -> Vec<Op> {
        let mut ops = self.feed("\n");
        self.close(&mut ops);
        if self.stray != Stray::None {
            ops.push(Op::Close { id: NOTE.into() });
        }
        *self = Parser::default();
        ops
    }

    fn close(&mut self, ops: &mut Vec<Op>) {
        if let Some(body) = self.body.take() {
            let id = body.id;
            ops.push(match body.patch {
                Some(json) => Op::Patch { id, json },
                None => Op::Close { id },
            });
        }
    }

    /// Handles the start of `buf` outside of a block. False if more input is needed.
    fn step_outside(&mut self, ops: &mut Vec<Op>) -> bool {
        // An opening tag counts as soon as it is complete, so that text on the same line streams.
        if let Some((tag, rest)) = Tag::parse(&self.buf, false)
            && matches!(tag.name, "block" | "patch")
            && !tag.end
        {
            self.buf = rest.to_owned();
            self.open(tag, ops);
            return true;
        }
        let Some(end) = self.buf.find('\n') else {
            return false;
        };
        let line = self.buf[..end].trim().to_owned();
        if (line.starts_with("<block") || line.starts_with("<patch") || line.starts_with("<layout"))
            && !line.contains('>')
            && end < MAX_TAG
        {
            self.buf.replace_range(end..=end, " ");
            return self.buf.contains('\n');
        }
        if let Some((tag, rest)) = Tag::parse(&line, false).or_else(|| Tag::parse(&line, true)) {
            let rest = rest.trim_start();
            let opens = matches!(tag.name, "block" | "patch") && !tag.end;
            if opens || rest.is_empty() || Tag::parse(rest, false).is_some() {
                self.buf.replace_range(..end, rest);
                self.open(tag, ops);
                return true;
            }
        }
        self.buf.drain(..=end);
        self.stray_line(&line, ops);
        true
    }

    fn open(&mut self, tag: Tag, ops: &mut Vec<Op>) {
        self.fence = None;
        self.in_code = false;
        if self.stray == Stray::Line {
            self.stray = Stray::Gap;
        }
        if tag.end {
            return;
        }
        let id = tag.get("id").map(sanitise).filter(|id| !id.is_empty());
        match (tag.name, id) {
            ("clear", _) => ops.push(Op::Clear),
            ("canvas", _) => ops.extend(
                tag.get("title")
                    .map(|title| Op::Title(title.trim().to_owned())),
            ),
            ("remove", Some(id)) => ops.push(Op::Remove { id }),
            ("layout", _) => ops.extend(Layout::parse(&tag).map(Op::Layout)),
            ("patch", Some(id)) if !tag.closed => {
                self.body = Some(Body::new(id, Kind::Text, Some(String::new())))
            }
            ("block", id) => {
                let title = tag.get("title").map(|title| title.trim().to_owned());
                let id = id.or_else(|| title.as_deref().map(sanitise).filter(|id| !id.is_empty()));
                let id = id.unwrap_or_else(|| {
                    self.unnamed += 1;
                    format!("block-{}", self.unnamed)
                });
                let kind = Kind::parse(tag.get("type").unwrap_or_default());
                ops.push(Op::Open {
                    id: id.clone(),
                    kind,
                    title,
                    width: tag.get("width").and_then(Width::parse),
                    after: tag.get("after").map(sanitise).filter(|id| !id.is_empty()),
                });
                self.body = Some(Body::new(id, kind, None));
                if tag.closed {
                    self.close(ops);
                }
            }
            _ => {}
        }
    }

    fn stray_line(&mut self, line: &str, ops: &mut Vec<Op>) {
        if line.is_empty() {
            if self.stray == Stray::Line {
                self.stray = Stray::Gap;
            }
            return;
        }
        if line.starts_with("```") && !self.in_code {
            self.fence = Some(line.to_owned());
            return;
        }
        if let Some(fence) = self.fence.take() {
            self.in_code = true;
            self.push_stray(&fence, ops);
        } else if line.starts_with("```") {
            self.in_code = false;
        }
        self.push_stray(line, ops);
    }

    fn push_stray(&mut self, line: &str, ops: &mut Vec<Op>) {
        let gap = if self.stray == Stray::Gap { "\n" } else { "" };
        ops.push(Op::Stray(format!("{gap}{line}")));
        self.stray = Stray::Line;
    }

    /// Handles the start of `buf` inside a block or patch. False if more input is needed.
    fn step_body(&mut self, ops: &mut Vec<Op>) -> bool {
        let Some(body) = &mut self.body else {
            return false;
        };
        let end = self.buf.find('\n');
        let line = &self.buf[..end.unwrap_or(self.buf.len())];
        if !body.mid && body.is_next_tag(line) {
            self.close(ops);
            return true;
        }
        let Some(end) = end else {
            if body.mid || !body.undecided(line) {
                let (text, rest) = body.split_end(line);
                body.mid |= !text.is_empty();
                body.write(text, ops);
                self.buf = rest.to_owned();
            }
            return false;
        };

        let trimmed = line.trim();
        let closing = body.ends().iter().find_map(|end| {
            let content = line.trim_end().strip_suffix(end)?;
            (body.closes_inline() || !body.mid && content.trim().is_empty()).then_some(content)
        });
        let mut closed = false;
        if let Some(content) = closing {
            if body.mid || !content.trim().is_empty() {
                body.write(content, ops);
            }
            closed = true;
        } else if !body.mid && !body.is_text() && trimmed.starts_with("```") {
            // A fence around JSON or SVG.
            body.first = false;
        } else {
            if body.mid || !trimmed.is_empty() {
                body.write(line, ops);
            }
            body.line_break();
        }
        self.buf.drain(..=end);
        if closed {
            self.close(ops);
        }
        true
    }
}

impl Body {
    fn new(id: String, kind: Kind, patch: Option<String>) -> Body {
        Body {
            id,
            kind,
            patch,
            first: true,
            mid: false,
            gap: String::new(),
            written: false,
        }
    }
}

pub(crate) struct Tag {
    name: &'static str,
    attributes: Vec<(String, String)>,
    /// `</name>`
    end: bool,
    /// `<name/>`
    closed: bool,
}

impl Tag {
    /// Parses the tag at the start of the first line and returns what follows it.
    /// `lenient` ends an attribute whose closing quote is missing at the last `>`.
    fn parse(text: &str, lenient: bool) -> Option<(Tag, &str)> {
        let line = text.trim_start_matches([' ', '\t']);
        let stop = line.find('\n').unwrap_or(line.len());
        let mut rest = line[..stop].strip_prefix('<')?;
        let after = |rest: &str| &line[stop - rest.len()..];

        let end = rest.starts_with('/');
        rest = rest.strip_prefix('/').unwrap_or(rest);
        let name = ["block", "patch", "remove", "clear", "canvas", "layout"]
            .into_iter()
            .find(|name| rest.starts_with(name))?;
        rest = &rest[name.len()..];
        if !rest.starts_with(|c: char| c.is_whitespace() || c == '/' || c == '>') {
            return None;
        }
        let mut tag = Tag {
            name,
            attributes: Vec::new(),
            end,
            closed: false,
        };
        loop {
            rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('>') {
                return Some((tag, after(rest)));
            }
            if let Some(rest) = rest.strip_prefix("/>") {
                tag.closed = true;
                return Some((tag, after(rest)));
            }
            let first = rest.chars().next()?;
            let length = rest
                .find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/'))
                .unwrap_or(rest.len());
            let key = rest[..length].to_ascii_lowercase();
            rest = rest[length..].trim_start();
            let Some(value) = rest.strip_prefix('=') else {
                // Not an attribute. Skip it, and at least one character.
                if length == 0 {
                    rest = &rest[first.len_utf8()..];
                }
                continue;
            };
            rest = value.trim_start();
            let value;
            if let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) {
                rest = &rest[1..];
                (value, rest) = match rest.split_once(quote) {
                    Some(split) => split,
                    None if lenient => rest.split_at(rest.rfind('>')?),
                    None => return None,
                };
            } else {
                let length = rest
                    .find(|c: char| c.is_whitespace() || c == '>')
                    .unwrap_or(rest.len());
                let bare = &rest[..length];
                let bare = if rest[length..].starts_with('>') {
                    bare.strip_suffix('/').unwrap_or(bare)
                } else {
                    bare
                };
                (value, rest) = rest.split_at(bare.len());
            }
            tag.attributes.push((key, unescape(value)));
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }
}

fn unescape(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace(['\n', '\r'], " ")
}

/// Turns any id into lower case a-z, 0-9 and hyphens.
pub(crate) fn sanitise(id: &str) -> String {
    let mut out = String::new();
    for c in id.chars().flat_map(char::to_lowercase) {
        match c {
            'a'..='z' | '0'..='9' => out.push(c),
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            _ if !out.is_empty() && !out.ends_with('-') => out.push('-'),
            _ => {}
        }
        if out.len() >= 64 {
            break;
        }
    }
    out.trim_end_matches('-').to_owned()
}

impl Canvas {
    /// Applies one operation and returns the id of the block it touched.
    pub fn apply(&mut self, op: Op) -> Option<String> {
        match op {
            Op::Open {
                id,
                kind,
                title,
                width,
                after,
            } => {
                let at = self
                    .blocks
                    .iter()
                    .position(|block| block.id == id)
                    .unwrap_or_else(|| {
                        let after = after.and_then(|after| {
                            self.blocks.iter().position(|block| block.id == after)
                        });
                        let at = after.map_or(self.blocks.len(), |at| at + 1);
                        self.blocks.insert(
                            at,
                            Block {
                                id: id.clone(),
                                kind,
                                ..Default::default()
                            },
                        );
                        at
                    });
                let block = &mut self.blocks[at];
                if block.kind != kind {
                    block.kind = kind;
                    block.body.clear();
                }
                if let Some(title) = title {
                    block.title = Some(title).filter(|title| !title.is_empty());
                }
                block.width = width.unwrap_or(block.width);
                block.streaming = true;
                block.draft.clear();
                Some(id)
            }
            Op::Append { id, text } => {
                let block = self.block_mut(&id)?;
                let live = block.kind == Kind::Text || block.body == block.draft;
                block.draft.push_str(&text);
                if live {
                    block.body.clone_from(&block.draft);
                }
                Some(id)
            }
            Op::Close { id } => {
                let block = if id == NOTE {
                    self.open_note()
                } else {
                    self.block_mut(&id)
                }?;
                block.streaming = false;
                let draft = std::mem::take(&mut block.draft);
                // A cancelled or broken replacement must not cost the user the old block.
                if !draft.is_empty() && (block.body.is_empty() || is_complete(block.kind, &draft)) {
                    block.body = draft;
                }
                Some(block.id.clone())
            }
            Op::Patch { id, json } => {
                let block = self.block_mut(&id)?;
                if !block.kind.is_json() {
                    return None;
                }
                let Ok(Value::Object(mut patch)) = serde_json::from_str(&json) else {
                    return None;
                };
                let mut body: Value = serde_json::from_str(&block.body)
                    .ok()
                    .filter(Value::is_object)?;
                if let Some(title) = patch.shift_remove("title") {
                    block.title = title
                        .as_str()
                        .filter(|title| !title.is_empty())
                        .map(str::to_owned);
                }
                if let Some(width) = patch.shift_remove("width") {
                    block.width = width.as_str().and_then(Width::parse).unwrap_or(block.width);
                }
                merge(&mut body, Value::Object(patch));
                block.body = body.to_string();
                Some(id)
            }
            Op::Remove { id } => {
                let at = self.blocks.iter().position(|block| block.id == id)?;
                self.blocks.remove(at);
                for block in &mut self.blocks {
                    block.connections.retain(|other| other != &id);
                }
                Some(id)
            }
            Op::Layout(_) => self.apply_spatial(op, &HashMap::new(), None).into_iter().next(),
            Op::Clear => {
                self.blocks.clear();
                None
            }
            Op::Title(title) => {
                self.title = Some(title).filter(|title| !title.is_empty());
                None
            }
            Op::Stray(text) => {
                // The note stays open until the end of the reply, which tells it
                // apart from the notes of earlier replies.
                if let Some(note) = self.open_note() {
                    note.draft.push('\n');
                    note.draft.push_str(&text);
                    note.body.clone_from(&note.draft);
                    return Some(note.id.clone());
                }
                let id = (1..)
                    .map(|n| {
                        if n == 1 {
                            NOTE.to_owned()
                        } else {
                            format!("{NOTE}-{n}")
                        }
                    })
                    .find(|id| self.blocks.iter().all(|block| block.id != *id))?;
                let body = text.trim_start().to_owned();
                self.blocks.push(Block {
                    id: id.clone(),
                    draft: body.clone(),
                    body,
                    streaming: true,
                    ..Default::default()
                });
                Some(id)
            }
        }
    }

    fn block_mut(&mut self, id: &str) -> Option<&mut Block> {
        self.blocks.iter_mut().find(|block| block.id == id)
    }

    fn open_note(&mut self) -> Option<&mut Block> {
        self.blocks
            .iter_mut()
            .find(|block| block.streaming && block.id.starts_with(NOTE))
    }

    /// The canvas as the agent sees it: sent along with every user message.
    /// `selected` are the blocks the message refers to.
    pub fn describe(&self, selected: &[String]) -> String {
        self.describe_spatial(selected, &HashMap::new(), None)
    }

    pub fn describe_spatial(
        &self,
        selected: &[String],
        frames: &HashMap<String, Space>,
        viewport: Option<Space>,
    ) -> String {
        const BODY: usize = 12_000;
        const SELECTED_BODY: usize = 40_000;
        const TOTAL: usize = 80_000;
        const LEAST: usize = 200;

        let mut out = String::from("<canvas");
        if let Some(title) = &self.title {
            out += &format!(" title=\"{}\"", escape(title));
        }
        if let Some(v) = viewport {
            out += &format!(
                " viewport=\"{:.1},{:.1},{:.1},{:.1}\"",
                v.left, v.top, v.right, v.bottom
            );
        }
        out += ">\n";
        for block in &self.blocks {
            out += &format!(
                "<block id=\"{}\" type=\"{}\"",
                escape(&block.id),
                block.kind.as_str()
            );
            if let Some(title) = &block.title {
                out += &format!(" title=\"{}\"", escape(title));
            }
            if let Some(frame) = frames.get(&block.id) {
                out += &format!(
                    " frame=\"{:.1},{:.1},{:.1},{:.1}\"",
                    frame.left, frame.top, frame.right, frame.bottom
                );
            }
            if let Some(pin) = block.pin {
                let y = block.dashboard.and_then(|_| frames.get(&block.id)).map_or(pin.y, |f| f.top);
                out += &format!(" x=\"{:.1}\" y=\"{:.1}\"", pin.x, y);
                if let Some(w) = pin.w {
                    out += &format!(" w=\"{w:.1}\"");
                }
            }
            if let Some(name) = &block.group {
                out += &format!(" group=\"{}\"", escape(name));
            }
            if !block.connections.is_empty() {
                out += &format!(" connects=\"{}\"", escape(&block.connections.join(",")));
            }
            out += &format!(" width=\"{}\">\n", block.width.as_str());
            let limit = if selected.contains(&block.id) {
                SELECTED_BODY
            } else {
                BODY.min(TOTAL.saturating_sub(out.len())).max(LEAST)
            };
            let body = block.body.trim_end();
            let shown = &body[..body.floor_char_boundary(limit)];
            for line in shown.lines() {
                // Markdown shows `\<` as `<`, so a copied line keeps its meaning.
                let start = line.trim_start();
                let start = start
                    .strip_prefix("</")
                    .or_else(|| start.strip_prefix('<'))
                    .unwrap_or_default();
                if ["block", "patch", "remove", "clear", "canvas", "selected", "layout"]
                    .iter()
                    .any(|name| start.starts_with(name))
                {
                    out.push('\\');
                    out += line.trim_start();
                } else {
                    out += line;
                }
                out.push('\n');
            }
            if shown.len() < body.len() {
                let hidden = body[shown.len()..].chars().count();
                out += &format!(
                    "[truncated, {hidden} more characters exist. Do not rewrite this block from the excerpt.]\n"
                );
            }
            out += "</block>\n";
        }
        out += "</canvas>";
        let selected: Vec<_> = self
            .blocks
            .iter()
            .map(|block| block.id.as_str())
            .filter(|id| selected.iter().any(|s| s == id))
            .collect();
        if !selected.is_empty() {
            out += &format!("\n<selected>{}</selected>", escape(&selected.join(", ")));
        }
        out
    }
}

fn is_complete(kind: Kind, body: &str) -> bool {
    match kind {
        Kind::Text => true,
        Kind::Svg => body.contains("</svg>"),
        _ => serde_json::from_str::<Value>(body).is_ok(),
    }
}

/// JSON merge patch, RFC 7396.
fn merge(target: &mut Value, patch: Value) {
    let Value::Object(patch) = patch else {
        *target = patch;
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    let Value::Object(target) = target else {
        return;
    };
    for (key, value) in patch {
        if value.is_null() {
            target.shift_remove(&key);
        } else {
            merge(target.entry(key).or_insert(Value::Null), value);
        }
    }
}

#[cfg(test)]
mod tests;

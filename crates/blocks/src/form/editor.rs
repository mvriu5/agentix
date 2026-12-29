//! A text field: caret, selection, word movement, clipboard, undo and IME.
//! The multi-line version wraps, grows with its text and then scrolls.

mod element;

use super::Binding;
use crate::theme;
use element::{Lines, TextElement};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, KeyBinding, MouseButton, MouseDownEvent, Pixels, Point, ScrollHandle,
    SharedString, Task, UTF16Selection, Window, actions, div, point, prelude::*, px,
};
use std::{
    ops::Range,
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;

actions!(
    input,
    [
        Backspace,
        Delete,
        BackspaceWord,
        DeleteWord,
        Left,
        Right,
        Up,
        Down,
        WordLeft,
        WordRight,
        Home,
        End,
        Start,
        Finish,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectWordLeft,
        SelectWordRight,
        SelectHome,
        SelectEnd,
        SelectStart,
        SelectFinish,
        SelectAll,
        Newline,
        Submit,
        Paste,
        Cut,
        Copy,
        Undo,
        Redo,
    ]
);

const LINE_HEIGHT: f32 = 22.;
const MAX_LINES: f32 = 8.;
const BLINK: Duration = Duration::from_millis(530);
/// Typing without a longer pause is undone in one step.
const TYPING: Duration = Duration::from_millis(900);
const UNDO_LIMIT: usize = 200;

pub fn bind_keys(cx: &mut App) {
    let input = Some("Input");
    let multiline = Some("Input && multiline");
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-a", SelectAll, input),
        KeyBinding::new("cmd-c", Copy, input),
        KeyBinding::new("cmd-x", Cut, input),
        KeyBinding::new("cmd-v", Paste, input),
        KeyBinding::new("alt-left", WordLeft, input),
        KeyBinding::new("alt-right", WordRight, input),
        KeyBinding::new("alt-backspace", BackspaceWord, input),
    ]);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, input),
        KeyBinding::new("shift-backspace", Backspace, input),
        KeyBinding::new("delete", Delete, input),
        KeyBinding::new("ctrl-backspace", BackspaceWord, input),
        KeyBinding::new("ctrl-delete", DeleteWord, input),
        KeyBinding::new("left", Left, input),
        KeyBinding::new("right", Right, input),
        KeyBinding::new("up", Up, input),
        KeyBinding::new("down", Down, input),
        KeyBinding::new("ctrl-left", WordLeft, input),
        KeyBinding::new("ctrl-right", WordRight, input),
        KeyBinding::new("home", Home, input),
        KeyBinding::new("end", End, input),
        KeyBinding::new("ctrl-home", Start, input),
        KeyBinding::new("ctrl-end", Finish, input),
        KeyBinding::new("shift-left", SelectLeft, input),
        KeyBinding::new("shift-right", SelectRight, input),
        KeyBinding::new("shift-up", SelectUp, input),
        KeyBinding::new("shift-down", SelectDown, input),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, input),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, input),
        KeyBinding::new("shift-home", SelectHome, input),
        KeyBinding::new("shift-end", SelectEnd, input),
        KeyBinding::new("ctrl-shift-home", SelectStart, input),
        KeyBinding::new("ctrl-shift-end", SelectFinish, input),
        KeyBinding::new("ctrl-a", SelectAll, input),
        KeyBinding::new("ctrl-c", Copy, input),
        KeyBinding::new("ctrl-insert", Copy, input),
        KeyBinding::new("ctrl-x", Cut, input),
        KeyBinding::new("ctrl-v", Paste, input),
        KeyBinding::new("shift-insert", Paste, input),
        KeyBinding::new("enter", Submit, input),
        KeyBinding::new("shift-enter", Newline, multiline),
    ]);
}

pub enum InputEvent {
    Changed,
    /// The user pressed Enter.
    Submit,
}

#[derive(Clone)]
struct Step {
    text: String,
    selected: Range<usize>,
}

pub struct Input {
    focus: FocusHandle,
    /// Only fields inside a zoomable block have a binding.
    binding: Option<Binding>,
    line_height: Pixels,
    text: String,
    placeholder: SharedString,
    multiline: bool,
    selected: Range<usize>,
    /// The caret is at the start of the selection.
    reversed: bool,
    /// Text an input method is still composing.
    marked: Option<Range<usize>>,
    selecting: bool,
    /// Column the caret returns to when moving through shorter lines.
    column: Option<Pixels>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    typed: Option<Instant>,
    blink: Option<Task<()>>,
    caret_hidden: bool,
    scroll: ScrollHandle,
    /// Caret position the scroll offset was last adjusted for.
    revealed: usize,
    /// As painted in the last frame.
    lines: Lines,
    bounds: Option<Bounds<Pixels>>,
}

impl EventEmitter<InputEvent> for Input {}

impl Focusable for Input {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Input {
    pub fn new(placeholder: &'static str, multiline: bool, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            binding: None,
            line_height: px(LINE_HEIGHT),
            text: String::new(),
            placeholder: placeholder.into(),
            multiline,
            selected: 0..0,
            reversed: false,
            marked: None,
            selecting: false,
            column: None,
            undo: vec![],
            redo: vec![],
            typed: None,
            blink: None,
            caret_hidden: false,
            scroll: ScrollHandle::new(),
            revealed: 0,
            lines: Lines::default(),
            bounds: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub(super) fn configure(
        &mut self,
        binding: Binding,
        placeholder: &str,
        scale: f32,
        window: &Window,
    ) {
        self.line_height = px(LINE_HEIGHT * scale);
        self.placeholder = placeholder.to_owned().into();
        let changed = self
            .binding
            .as_ref()
            .is_none_or(|old| old.value != binding.value);
        if changed || !self.focus.is_focused(window) {
            let text = self.clean(&binding.display());
            if text != self.text {
                self.text = text;
                self.selected = self.text.len()..self.text.len();
                self.marked = None;
                self.undo.clear();
                self.redo.clear();
                self.typed = None;
                self.reversed = false;
            }
        }
        self.binding = Some(binding);
    }

    /// Replaces everything and forgets the undo history.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text = self.clean(text);
        self.selected = self.text.len()..self.text.len();
        self.reversed = false;
        self.marked = None;
        self.undo.clear();
        self.redo.clear();
        self.scroll.set_offset(Point::default());
        self.changed(cx);
    }

    pub fn select_everything(&mut self, cx: &mut Context<Self>) {
        self.selected = 0..self.text.len();
        self.reversed = false;
        cx.notify();
    }

    /// Types text at the caret, for keys that arrived elsewhere.
    pub fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        self.replace(self.selected.clone(), text, cx);
    }

    fn clean(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if self.multiline {
            text
        } else {
            text.replace('\n', " ")
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.show_caret();
        if self.marked.is_none()
            && let Some(binding) = &mut self.binding
        {
            binding.publish(&self.text, cx);
        }
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn show_caret(&mut self) {
        self.blink = None;
        self.caret_hidden = false;
        self.column = None;
    }

    fn step(&self) -> Step {
        Step {
            text: self.text.clone(),
            selected: self.selected.clone(),
        }
    }

    fn record(&mut self, typing: bool) {
        let now = Instant::now();
        let joined = typing && self.typed.is_some_and(|at| now - at < TYPING);
        if !joined || self.undo.is_empty() {
            self.undo.push(self.step());
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.typed = typing.then_some(now);
        self.redo.clear();
    }

    fn replace(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        let text = self.clean(text);
        if range.is_empty() && text.is_empty() {
            return;
        }
        // Composed text was already recorded when the composition started.
        if self.marked.is_none() {
            let typing = range.is_empty() && text.graphemes(true).count() == 1 && text != "\n";
            self.record(typing);
        }
        self.text.replace_range(range.clone(), &text);
        let caret = range.start + text.len();
        self.selected = caret..caret;
        self.reversed = false;
        self.marked = None;
        self.changed(cx);
    }

    fn restore(&mut self, step: Step, cx: &mut Context<Self>) {
        self.text = step.text;
        self.selected = step.selected;
        self.reversed = false;
        self.marked = None;
        self.typed = None;
        self.changed(cx);
    }

    fn caret(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    fn move_to(&mut self, to: usize, cx: &mut Context<Self>) {
        self.show_caret();
        self.selected = to..to;
        self.reversed = false;
        self.typed = None;
        cx.notify();
    }

    fn select_to(&mut self, to: usize, cx: &mut Context<Self>) {
        self.show_caret();
        let anchor = if self.reversed {
            self.selected.end
        } else {
            self.selected.start
        };
        self.reversed = to < anchor;
        self.selected = to.min(anchor)..to.max(anchor);
        self.typed = None;
        cx.notify();
    }

    fn line(&self, at: usize) -> Range<usize> {
        let start = self.text[..at].rfind('\n').map_or(0, |i| i + 1);
        let end = self.text[at..]
            .find('\n')
            .map_or(self.text.len(), |i| at + i);
        start..end
    }

    /// Caret position one visual line further, and the column it aims for.
    fn vertical(&self, down: bool) -> Option<(usize, Pixels)> {
        let height = self.line_height;
        let at = self.lines.position(self.caret(), height)?;
        let column = self.column.unwrap_or(at.x);
        let y = at.y + height * if down { 1.5 } else { -0.5 };
        let to = if y < px(0.) {
            0
        } else if y > self.lines.height {
            self.text.len()
        } else {
            self.lines.index(point(column, y), height)
        };
        Some((to, column))
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        match self.bounds {
            Some(bounds) if !self.text.is_empty() => {
                let local = position - bounds.origin;
                self.lines
                    .index(local, self.line_height)
                    .min(self.text.len())
            }
            _ => 0,
        }
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        window.prevent_default();
        let at = self.index_at(e.position);
        match e.click_count {
            2 => {
                self.selected = word_at(&self.text, at);
                self.reversed = false;
                cx.notify();
            }
            n if n > 2 => {
                self.selected = self.line(at);
                self.reversed = false;
                cx.notify();
            }
            _ => {
                self.selecting = true;
                if e.modifiers.shift {
                    self.select_to(at, cx);
                } else {
                    self.move_to(at, cx);
                }
            }
        }
    }

    fn drag_to(&mut self, position: Point<Pixels>, held: bool, cx: &mut Context<Self>) {
        if self.selecting && held {
            let at = self.index_at(position);
            if at != self.caret() {
                self.select_to(at, cx);
            }
        } else {
            self.selecting = false;
        }
    }

    fn copy_selection(&self, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            let text = self.text[self.selected.clone()].to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// Deletes the selection, or up to `other` when nothing is selected.
    fn erase(&mut self, other: usize, cx: &mut Context<Self>) {
        let range = if self.selected.is_empty() {
            let caret = self.caret();
            caret.min(other)..caret.max(other)
        } else {
            self.selected.clone()
        };
        self.replace(range, "", cx);
    }

    fn blink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) || !self.selected.is_empty() || cx.reduce_motion() {
            self.blink = None;
            self.caret_hidden = false;
        } else if self.blink.is_none() {
            let timer = cx.background_executor().timer(BLINK);
            self.blink = Some(cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |input, cx| {
                    input.blink = None;
                    input.caret_hidden = !input.caret_hidden;
                    cx.notify();
                });
            }));
        }
    }

    fn byte_range(&self, range: &Range<usize>) -> Range<usize> {
        let offset = |target: usize| {
            let mut units = 0;
            self.text
                .char_indices()
                .find(|(_, c)| {
                    let found = units >= target;
                    units += c.len_utf16();
                    found
                })
                .map_or(self.text.len(), |(i, _)| i)
        };
        offset(range.start)..offset(range.end)
    }

    fn utf16_range(&self, range: &Range<usize>) -> Range<usize> {
        let offset = |at: usize| self.text[..at].encode_utf16().count();
        offset(range.start)..offset(range.end)
    }
}

fn previous(text: &str, at: usize) -> usize {
    text[..at]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(i, _)| i)
}

fn next(text: &str, at: usize) -> usize {
    text[at..]
        .graphemes(true)
        .next()
        .map_or(at, |g| at + g.len())
}

fn previous_word(text: &str, at: usize) -> usize {
    text[..at]
        .split_word_bound_indices()
        .rev()
        .find(|(_, word)| !word.trim().is_empty())
        .map_or(0, |(i, _)| i)
}

/// Start of the following word, like other Windows text fields.
fn next_word(text: &str, at: usize) -> usize {
    text[at..]
        .split_word_bound_indices()
        .skip(1)
        .find(|(_, word)| !word.trim().is_empty())
        .map_or(text.len(), |(i, _)| at + i)
}

fn word_at(text: &str, at: usize) -> Range<usize> {
    text.split_word_bound_indices()
        .map(|(i, word)| i..i + word.len())
        .find(|range| at < range.end)
        .or_else(|| {
            let start = previous_word(text, text.len());
            Some(start..text.len())
        })
        .unwrap_or(at..at)
}

impl EntityInputHandler for Input {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.byte_range(&range);
        actual.replace(self.utf16_range(&range));
        Some(self.text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.utf16_range(&self.selected),
            reversed: self.reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = self.byte_range(&range);
        self.reversed = false;
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.utf16_range(range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        if let Some(binding) = &mut self.binding {
            binding.publish(&self.text, cx);
        }
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|range| self.byte_range(&range))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        self.replace(range, text, cx);
        self.marked = None;
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.marked.is_none() {
            self.record(false);
        }
        let range = range
            .map(|range| self.byte_range(&range))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        self.text.replace_range(range.clone(), text);
        let end = range.start + text.len();
        self.marked = (!text.is_empty()).then_some(range.start..end);
        let start = self.utf16_range(&(0..range.start)).end;
        let length = text.encode_utf16().count();
        self.selected = selected.map_or(end..end, |s| {
            self.byte_range(&(start + s.start.min(length)..start + s.end.min(length)))
        });
        self.reversed = false;
        self.changed(cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.byte_range(&range);
        let height = self.line_height;
        let start = self.lines.position(range.start, height)?;
        let end = self.lines.position(range.end, height).unwrap_or(start);
        Some(Bounds::from_corners(
            bounds.origin + start,
            bounds.origin + point(end.x, end.y + height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        at: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.utf16_range(&(0..self.index_at(at))).end)
    }
}

impl Render for Input {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.blink(window, cx);

        // Where a movement goes, once for moving and once for selecting.
        macro_rules! movement {
            ($el:ident, $($move:ident / $select:ident => $to:expr;)*) => {
                $el$(
                    .on_action(cx.listener(|input, _: &$move, _, cx| {
                        let to: fn(&Input) -> usize = $to;
                        input.move_to(to(input), cx);
                    }))
                    .on_action(cx.listener(|input, _: &$select, _, cx| {
                        let to: fn(&Input) -> usize = $to;
                        input.select_to(to(input), cx);
                    }))
                )*
            };
        }
        let el = div()
            .key_context(if self.multiline {
                "Input multiline"
            } else {
                "Input"
            })
            .track_focus(&self.focus)
            .w_full()
            .cursor(CursorStyle::IBeam)
            .when(self.multiline, |el| el.text_size(px(15.)))
            .line_height(self.line_height)
            .text_color(theme::text())
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down));
        let el = movement! { el,
            WordLeft / SelectWordLeft => |i| previous_word(&i.text, i.caret());
            WordRight / SelectWordRight => |i| next_word(&i.text, i.caret());
            Home / SelectHome => |i| i.line(i.caret()).start;
            End / SelectEnd => |i| i.line(i.caret()).end;
            Start / SelectStart => |_| 0;
            Finish / SelectFinish => |i| i.text.len();
        };
        el.on_action(cx.listener(|input, _: &Left, _, cx| {
            let to = match input.selected.is_empty() {
                true => previous(&input.text, input.caret()),
                false => input.selected.start,
            };
            input.move_to(to, cx);
        }))
        .on_action(cx.listener(|input, _: &Right, _, cx| {
            let to = match input.selected.is_empty() {
                true => next(&input.text, input.caret()),
                false => input.selected.end,
            };
            input.move_to(to, cx);
        }))
        .on_action(cx.listener(|input, _: &SelectLeft, _, cx| {
            input.select_to(previous(&input.text, input.caret()), cx);
        }))
        .on_action(cx.listener(|input, _: &SelectRight, _, cx| {
            input.select_to(next(&input.text, input.caret()), cx);
        }))
        .on_action(cx.listener(|input, _: &Up, _, cx| {
            if let Some((to, column)) = input.vertical(false) {
                input.move_to(to, cx);
                input.column = Some(column);
            }
        }))
        .on_action(cx.listener(|input, _: &Down, _, cx| {
            if let Some((to, column)) = input.vertical(true) {
                input.move_to(to, cx);
                input.column = Some(column);
            }
        }))
        .on_action(cx.listener(|input, _: &SelectUp, _, cx| {
            if let Some((to, column)) = input.vertical(false) {
                input.select_to(to, cx);
                input.column = Some(column);
            }
        }))
        .on_action(cx.listener(|input, _: &SelectDown, _, cx| {
            if let Some((to, column)) = input.vertical(true) {
                input.select_to(to, cx);
                input.column = Some(column);
            }
        }))
        .on_action(cx.listener(|input, _: &SelectAll, _, cx| input.select_everything(cx)))
        // An empty field leaves these keys to the canvas.
        .on_action(cx.listener(|input, _: &Backspace, _, cx| {
            if input.text.is_empty() && input.binding.is_none() {
                return cx.propagate();
            }
            input.erase(previous(&input.text, input.caret()), cx);
        }))
        .on_action(cx.listener(|input, _: &Delete, _, cx| {
            if input.text.is_empty() && input.binding.is_none() {
                return cx.propagate();
            }
            input.erase(next(&input.text, input.caret()), cx);
        }))
        .on_action(cx.listener(|input, _: &BackspaceWord, _, cx| {
            input.erase(previous_word(&input.text, input.caret()), cx);
        }))
        .on_action(cx.listener(|input, _: &DeleteWord, _, cx| {
            input.erase(next_word(&input.text, input.caret()), cx);
        }))
        .on_action(cx.listener(|input, _: &Undo, _, cx| {
            if input.text.is_empty() && input.binding.is_none() {
                return cx.propagate();
            }
            if let Some(step) = input.undo.pop() {
                input.redo.push(input.step());
                input.restore(step, cx);
            }
        }))
        .on_action(
            cx.listener(|input, _: &Redo, _, cx| match input.redo.pop() {
                Some(step) => {
                    input.undo.push(input.step());
                    input.restore(step, cx);
                }
                None if input.text.is_empty() && input.binding.is_none() => cx.propagate(),
                None => {}
            }),
        )
        .on_action(cx.listener(|input, _: &Copy, _, cx| input.copy_selection(cx)))
        .on_action(cx.listener(|input, _: &Cut, _, cx| {
            input.copy_selection(cx);
            input.replace(input.selected.clone(), "", cx);
        }))
        .on_action(cx.listener(|input, _: &Paste, _, cx| {
            if let Some(item) = cx.read_from_clipboard() {
                if input.binding.is_none()
                    && input.multiline
                    && item
                        .entries()
                        .iter()
                        .any(|e| matches!(e, gpui::ClipboardEntry::Image(_)))
                {
                    cx.propagate();
                } else if let Some(text) = item.text() {
                    input.insert(&text, cx);
                }
            }
        }))
        .on_action(cx.listener(|input, _: &Newline, _, cx| input.insert("\n", cx)))
        .on_action(cx.listener(|input, _: &Submit, _, cx| {
            // Enter also confirms what an input method is composing.
            if input.marked.is_some() {
                return;
            }
            if input.multiline && input.binding.is_some() {
                input.insert("\n", cx);
                return;
            }
            if let Some(binding) = &input.binding {
                let display = binding.display();
                if display != input.text {
                    input.text = display;
                }
                input.select_everything(cx);
            } else {
                cx.emit(InputEvent::Submit);
            }
        }))
        .child(
            div()
                .id("text")
                .w_full()
                .max_h(self.line_height * MAX_LINES)
                .when(self.binding.is_some(), |el| el.overflow_hidden())
                .when(self.multiline, |el| {
                    el.overflow_y_scroll().track_scroll(&self.scroll)
                })
                .child(TextElement {
                    input: cx.entity(),
                    selection: theme::accent().opacity(0.2),
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_by_word() {
        let text = "Zeig mir, größer";
        assert_eq!(next_word(text, 0), 5);
        assert_eq!(next_word(text, 5), 8);
        assert_eq!(next_word(text, 10), text.len());
        assert_eq!(previous_word(text, text.len()), 10);
        assert_eq!(previous_word(text, 5), 0);
        assert_eq!(&text[word_at(text, 12)], "größer");
        assert_eq!(&text[word_at(text, text.len())], "größer");
        assert_eq!(word_at("", 0), 0..0);
    }

    #[test]
    fn moves_by_grapheme() {
        let text = "a👩‍💻b";
        assert_eq!(next(text, 1), text.len() - 1);
        assert_eq!(previous(text, text.len() - 1), 1);
        assert_eq!(previous(text, 0), 0);
        assert_eq!(next(text, text.len()), text.len());
    }
}

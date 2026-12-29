//! Shapes, measures and paints the text of an `Input`.

use super::Input;
use crate::theme;
use gpui::{
    App, AvailableSpace, Bounds, DispatchPhase, Element, ElementId, ElementInputHandler, Entity,
    GlobalElementId, Hsla, InspectorElementId, LayoutId, MouseButton, MouseMoveEvent,
    MouseUpEvent, PaintQuad, Pixels, Point, SharedString, Style, TextAlign, TextRun, TextStyle,
    UnderlineStyle, Window, WrappedLine, fill, point, px, relative, size,
};
use std::{ops::Range, rc::Rc};

/// Shaped paragraphs with their byte offset and top edge.
#[derive(Clone, Default)]
pub struct Lines {
    paragraphs: Rc<Vec<(usize, Pixels, WrappedLine)>>,
    pub height: Pixels,
}

impl Lines {
    fn shape(
        text: &str,
        color: Hsla,
        marked: Option<Range<usize>>,
        style: &TextStyle,
        width: Option<Pixels>,
        height: Pixels,
        window: &Window,
    ) -> Self {
        let font_size = style.font_size.to_pixels(window.rem_size());
        let mut paragraphs = vec![];
        let mut top = px(0.);
        let mut start = 0;
        for paragraph in text.split('\n') {
            let end = start + paragraph.len();
            let run = |range: Range<usize>, underlined: bool| TextRun {
                len: range.len(),
                font: style.font(),
                color,
                background_color: None,
                underline: underlined.then_some(UnderlineStyle {
                    color: Some(color),
                    thickness: px(1.),
                    wavy: false,
                }),
                strikethrough: None,
            };
            let mark = marked
                .clone()
                .map(|m| m.start.clamp(start, end)..m.end.clamp(start, end))
                .unwrap_or(start..start);
            let runs: Vec<_> = [
                run(start..mark.start, false),
                run(mark.clone(), true),
                run(mark.end..end, false),
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect();
            let line = window
                .text_system()
                .shape_text(
                    SharedString::from(paragraph.to_owned()),
                    font_size,
                    &runs,
                    width,
                    None,
                )
                .ok()
                .and_then(|lines| lines.into_iter().next())
                .unwrap_or_default();
            let line_height = line.size(height).height.max(height);
            paragraphs.push((start, top, line));
            top += line_height;
            start = end + 1;
        }
        Self {
            paragraphs: Rc::new(paragraphs),
            height: top,
        }
    }

    /// Top left corner of the caret at a byte offset.
    pub fn position(&self, at: usize, height: Pixels) -> Option<Point<Pixels>> {
        let (start, top, line) = self.paragraphs.iter().rev().find(|(s, ..)| *s <= at)?;
        let p = line.position_for_index(at - start, height)?;
        Some(point(p.x, p.y + *top))
    }

    /// Byte offset closest to a point.
    pub fn index(&self, at: Point<Pixels>, height: Pixels) -> usize {
        let y = at.y.max(px(0.)).min(self.height - px(1.));
        self.paragraphs
            .iter()
            .rev()
            .find(|(_, top, _)| *top <= y)
            .map_or(0, |(start, top, line)| {
                let local = point(at.x.max(px(0.)), y - *top);
                let (Ok(i) | Err(i)) = line.closest_index_for_position(local, height);
                start + i
            })
    }

    fn selection(&self, range: &Range<usize>, width: Pixels, height: Pixels, color: Hsla) -> Vec<PaintQuad> {
        let (Some(a), Some(b)) = (
            self.position(range.start, height),
            self.position(range.end, height),
        ) else {
            return vec![];
        };
        if a.y == b.y {
            return vec![fill(Bounds::from_corners(a, point(b.x, b.y + height)), color)];
        }
        vec![
            fill(Bounds::from_corners(a, point(width, a.y + height)), color),
            fill(
                Bounds::from_corners(point(px(0.), a.y + height), point(width, b.y)),
                color,
            ),
            fill(
                Bounds::from_corners(point(px(0.), b.y), point(b.x, b.y + height)),
                color,
            ),
        ]
    }
}

pub struct TextElement {
    pub input: Entity<Input>,
    pub selection: Hsla,
}

pub struct Prepaint {
    lines: Lines,
    origin: Point<Pixels>,
    selection: Vec<PaintQuad>,
    caret: Option<PaintQuad>,
}

impl TextElement {
    /// What to shape: the text, or the placeholder while it is empty.
    fn content(&self, cx: &App) -> (String, Hsla, Option<Range<usize>>) {
        let input = self.input.read(cx);
        if input.text.is_empty() {
            (input.placeholder.to_string(), theme::faint(), None)
        } else {
            (input.text.clone(), theme::text(), input.marked.clone())
        }
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let (text, color, marked) = self.content(cx);
        let text_style = window.text_style();
        let input = self.input.read(cx);
        let embedded = input.binding.is_some();
        let height = input.line_height;
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            if embedded {
                return size(width.unwrap_or_default(), height);
            }
            let lines = Lines::shape(&text, color, marked.clone(), &text_style, width, height, window);
            size(width.unwrap_or_default(), lines.height)
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let (text, color, marked) = self.content(cx);
        let width = bounds.size.width;
        let style = window.text_style();
        let input = self.input.read(cx);
        let height = input.line_height;
        let lines = Lines::shape(&text, color, marked, &style, input.binding.is_none().then_some(width), height, window);
        let caret = input.caret();
        let at = lines.position(caret, height).unwrap_or_default();
        let mut origin = bounds.origin;
        if input.binding.is_some() && input.focus.is_focused(window) {
            origin.x -= (at.x - width + px(2.)).max(px(0.));
        }
        let selection = if input.selected.is_empty() || (input.binding.is_some() && !input.focus.is_focused(window)) {
            vec![]
        } else {
            lines.selection(&input.selected, width, height, self.selection)
        };
        let caret_quad = (input.selected.is_empty() && !input.caret_hidden).then(|| {
            fill(
                Bounds::new(
                    origin + at + point(px(0.), px(2.)),
                    size(px(1.5), height - px(4.)),
                ),
                theme::text(),
            )
        });
        // Bring the caret back into a scrolled field after it moved.
        if input.multiline && caret != input.revealed {
            let scroll = input.scroll.clone();
            let view = scroll.bounds().size.height;
            let y = scroll.offset().y;
            if view > px(0.) {
                if at.y + y < px(0.) {
                    scroll.set_offset(point(px(0.), -at.y));
                } else if at.y + height + y > view {
                    scroll.set_offset(point(px(0.), view - at.y - height));
                }
                if scroll.offset().y != y {
                    window.request_animation_frame();
                }
            }
            self.input.update(cx, |input, _| input.revealed = caret);
        }
        Prepaint {
            lines,
            origin,
            selection,
            caret: caret_quad,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let input = self.input.read(cx);
        let focus = input.focus.clone();
        let height = input.line_height;
        let bounds = Bounds::new(prepaint.origin, bounds.size);
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        for mut quad in prepaint.selection.drain(..) {
            quad.bounds.origin += bounds.origin;
            window.paint_quad(quad);
        }
        for (_, top, line) in prepaint.lines.paragraphs.iter() {
            let origin = bounds.origin + point(px(0.), *top);
            let _ = line.paint(origin, height, TextAlign::Left, None, window, cx);
        }
        if focus.is_focused(window)
            && let Some(caret) = prepaint.caret.take()
        {
            window.paint_quad(caret);
        }
        self.input.update(cx, |input, _| {
            input.lines = prepaint.lines.clone();
            input.bounds = Some(bounds);
        });

        // On the window, so a selection can be dragged beyond the field.
        let input = self.input.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture && input.read(cx).selecting {
                let held = e.pressed_button == Some(MouseButton::Left);
                input.update(cx, |input, cx| input.drag_to(e.position, held, cx));
            }
        });
        let input = self.input.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture && input.read(cx).selecting {
                input.update(cx, |input, _| input.selecting = false);
            }
        });
    }
}

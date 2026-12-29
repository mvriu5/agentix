//! Group outlines and directed links use the same interpolated rectangles as
//! hit testing. No hitboxes of their own, so gaps remain pannable.

use super::{CanvasView, FRAME, Rect};
use agentix_blocks::theme;
use gpui::{App, Bounds, Hsla, PathBuilder, Window, point, px, quad, size, transparent_black};
use std::collections::HashMap;

pub(super) fn paint(view: &CanvasView, window: &mut Window, cx: &App) {
    let board = view.board.read(cx);
    if !board.canvas.blocks.iter().any(|b| b.group.is_some() || !b.connections.is_empty()) {
        return;
    }
    let frames: HashMap<_, _> = view.rects.iter().map(|(id, rect)| (id.as_str(), *rect)).collect();
    let mut groups = HashMap::<&str, (Rect, bool)>::new();
    let active = |id: &String| board.selected.contains(id) || view.hovered.as_ref() == Some(id);
    for block in &board.canvas.blocks {
        if let Some(name) = block.group.as_deref()
            && let Some(&rect) = frames.get(block.id.as_str())
        {
            let (bounds, highlight) = groups.entry(name).or_insert((rect, false));
            *bounds = bounds.union(&rect);
            *highlight |= active(&block.id);
        }
    }
    let zoom = view.camera.zoom;
    let visible = view.camera.visible();
    for (rect, highlight) in groups.values() {
        let frame = rect.grow(FRAME + 4.);
        if !frame.intersects(&visible) {
            continue;
        }
        let bounds = Bounds::new(view.origin(&frame), size(px(frame.w * zoom), px(frame.h * zoom)));
        let border = if *highlight { theme::accent().opacity(0.45) } else { theme::border() };
        window.paint_quad(quad(
            bounds,
            px(14. * zoom),
            transparent_black(),
            px(1.),
            border,
            Default::default(),
        ));
    }
    for block in &board.canvas.blocks {
        let Some(&from) = frames.get(block.id.as_str()) else { continue };
        for id in &block.connections {
            let Some(&to) = frames.get(id.as_str()) else { continue };
            if !from.union(&to).intersects(&visible) {
                continue;
            }
            let color = if active(&block.id) || active(id) { theme::accent() } else { theme::faint() };
            if let Some(link) = route(from.grow(FRAME), to.grow(FRAME)) {
                link.paint(view, color, window);
            }
        }
    }
}

type XY = (f32, f32);

struct Link {
    from: XY,
    to: XY,
    direction: XY,
    gap: f32,
}

/// Unequal cards in a tight row have little room for a curve. Use the
/// midpoint of their shared span, staying clear of the rounded corners.
fn anchors(a: (f32, f32), b: (f32, f32), gap: f32) -> (f32, f32) {
    let start = a.0.max(b.0);
    let end = a.1.min(b.1);
    if gap < 32. && end - start >= 24. {
        let mid = (start + end) / 2.;
        (mid, mid)
    } else {
        ((a.0 + a.1) / 2., (b.0 + b.1) / 2.)
    }
}

/// Prefer the widely separated pair of facing edges. Overlapping blocks
/// have no usable gap, so their link reappears when they are pulled apart.
fn route(a: Rect, b: Rect) -> Option<Link> {
    let horizontal = (b.x - a.right()).max(a.x - b.right());
    let vertical = (b.y - a.bottom()).max(a.y - b.bottom());
    if horizontal.max(vertical) <= 0. {
        return None;
    }
    if horizontal >= vertical {
        let forward = a.x < b.x;
        let (y1, y2) = anchors((a.y, a.bottom()), (b.y, b.bottom()), horizontal);
        Some(Link {
            from: (if forward { a.right() } else { a.x }, y1),
            to: (if forward { b.x } else { b.right() }, y2),
            direction: (if forward { 1. } else { -1. }, 0.),
            gap: horizontal,
        })
    } else {
        let down = a.y < b.y;
        let (x1, x2) = anchors((a.x, a.right()), (b.x, b.right()), vertical);
        Some(Link {
            from: (x1, if down { a.bottom() } else { a.y }),
            to: (x2, if down { b.y } else { b.bottom() }),
            direction: (0., if down { 1. } else { -1. }),
            gap: vertical,
        })
    }
}

impl Link {
    fn paint(&self, view: &CanvasView, color: Hsla, window: &mut Window) {
        let (dx, dy) = self.direction;
        let at = |(x, y): XY, along: f32, across: f32| {
            let (x, y) = view.camera.to_view(
                x + along * dx - across * dy,
                y + along * dy + across * dx,
            );
            view.bounds.origin + point(px(x), px(y))
        };
        let bend = self.gap * 0.5;
        let head = (self.gap * 0.55).min(7.);
        let mut path = PathBuilder::stroke(px((1.5 * view.camera.zoom).clamp(1., 3.)));
        path.move_to(at(self.from, 0., 0.));
        path.cubic_bezier_to(at(self.to, 0., 0.), at(self.from, bend, 0.), at(self.to, -bend, 0.));
        path.move_to(at(self.to, -head, -head * 0.7));
        path.line_to(at(self.to, 0., 0.));
        path.line_to(at(self.to, -head, head * 0.7));
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_follow_edges_and_do_not_cross_overlapping_endpoints() {
        let a = Rect { x: 0., y: 0., w: 120., h: 60. };
        let right = Rect { x: 160., ..a };
        let above = Rect { y: -100., ..a };
        assert!(route(a, a).is_none());
        let link = route(a, right).unwrap();
        assert_eq!((link.from, link.to), ((120., 30.), (160., 30.)));
        let tight = route(a, Rect { x: 128., h: 450., ..a }).unwrap();
        assert_eq!((tight.from, tight.to), ((120., 30.), (128., 30.)));
        assert_eq!(route(right, a).unwrap().direction, (-1., 0.));
        assert_eq!(route(a, above).unwrap().direction, (0., -1.));
        assert_eq!(route(above, a).unwrap().to, (60., 0.));
    }
}

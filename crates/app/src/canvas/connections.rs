//! Group outlines use the same interpolated rectangles as
//! hit testing. No hitboxes of their own, so gaps remain pannable.

use super::{CanvasView, FRAME, Rect};
use agentix_blocks::theme;
use gpui::{App, Bounds, Window, px, quad, size, transparent_black};
use std::collections::HashMap;

pub(super) fn paint(view: &CanvasView, window: &mut Window, cx: &App) {
    let board = view.board.read(cx);
    if !board.canvas.blocks.iter().any(|b| b.group.is_some()) {
        return;
    }
    let frames: HashMap<_, _> = view
        .rects
        .iter()
        .map(|(id, rect)| (id.as_str(), *rect))
        .collect();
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
        let bounds = Bounds::new(
            view.origin(&frame),
            size(px(frame.w * zoom), px(frame.h * zoom)),
        );
        let border = if *highlight {
            theme::accent().opacity(0.45)
        } else {
            theme::border()
        };
        window.paint_quad(quad(
            bounds,
            px(14. * zoom),
            transparent_black(),
            px(1.),
            border,
            Default::default(),
        ));
    }
}

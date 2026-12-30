//! Align a dragged selection as a single unit. Distances are in canvas
//! coordinates, but the magnetic radius and guide strokes stay screen-sized.
use super::{Camera, CanvasView, FRAME, Rect, Window, point, px, theme};
use gpui::{Bounds, fill, size};
use std::collections::HashSet;

const RADIUS: f32 = 6.;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Alignment {
    pub(super) ids: HashSet<String>,
    // At drag start, relative to the pointer. Never accumulate previous snaps.
    offset: Rect,
    vertical: Option<Guide>,
    horizontal: Option<Guide>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Guide {
    delta: f32,
    line: f32,
    from: f32,
    to: f32,
}

/// Work in one axis at a time, transposing the rectangles for horizontal lines.
fn transpose(r: Rect) -> Rect {
    Rect {
        x: r.y,
        y: r.x,
        w: r.h,
        h: r.w,
    }
}

fn consider(best: &mut Option<Guide>, moving: Rect, target: Rect, radius: f32) {
    for (a, b) in [
        (moving.x, target.x),
        (moving.right(), target.right()),
        (moving.x + moving.w / 2., target.x + target.w / 2.),
        (moving.right(), target.x),
        (moving.x, target.right()),
    ] {
        let delta = b - a;
        if delta.abs() > radius {
            continue;
        }
        let from = moving.y.min(target.y);
        let to = moving.bottom().max(target.bottom());
        // Prefer the closest neighbour when several blocks share a line.
        if best.is_none_or(|old| (delta.abs(), to - from) < (old.delta.abs(), old.to - old.from)) {
            *best = Some(Guide {
                delta,
                line: b,
                from,
                to,
            });
        }
    }
}

impl Alignment {
    pub(super) fn new(rects: &[(String, Rect)], ids: &[String], cursor: (f32, f32)) -> Self {
        let ids: HashSet<_> = ids.iter().cloned().collect();
        let mut offset = rects
            .iter()
            .filter(|(id, _)| ids.contains(id))
            .map(|(_, r)| *r)
            .reduce(|a, b| a.union(&b))
            .unwrap_or_default()
            .grow(FRAME);
        offset.x -= cursor.0;
        offset.y -= cursor.1;
        Self {
            ids,
            offset,
            vertical: None,
            horizontal: None,
        }
    }

    pub(super) fn adjust(
        &mut self,
        cursor: (f32, f32),
        rects: &[(String, Rect)],
        camera: &Camera,
        bypass: bool,
    ) -> (f32, f32) {
        self.vertical = None;
        self.horizontal = None;
        if bypass {
            return cursor;
        }
        let mut moving = self.offset;
        moving.x += cursor.0;
        moving.y += cursor.1;
        let radius = RADIUS / camera.zoom;
        let visible = camera.visible();
        for (id, rect) in rects {
            if !visible.intersects(rect) || self.ids.contains(id) {
                continue;
            }
            let target = rect.grow(FRAME);
            consider(&mut self.vertical, moving, target, radius);
            consider(
                &mut self.horizontal,
                transpose(moving),
                transpose(target),
                radius,
            );
        }
        (
            cursor.0 + self.vertical.map_or(0., |g| g.delta),
            cursor.1 + self.horizontal.map_or(0., |g| g.delta),
        )
    }

    pub(super) fn paint(&self, view: &CanvasView, window: &mut Window) {
        let color = theme::accent();
        for (guide, vertical) in [(self.vertical, true), (self.horizontal, false)] {
            let Some(g) = guide else { continue };
            let at = |v| {
                let (x, y) = if vertical { (g.line, v) } else { (v, g.line) };
                let (x, y) = view.camera.to_view(x, y);
                view.bounds.origin + point(px(x), px(y))
            };
            let length = px((g.to - g.from) * view.camera.zoom + 16.);
            let (pad, extent) = if vertical {
                (point(px(0.), px(8.)), size(px(1.), length))
            } else {
                (point(px(8.), px(0.)), size(length, px(1.)))
            };
            let start = window.pixel_snap_point(at(g.from) - pad);
            window.paint_quad(fill(Bounds::new(start, extent), color));
            for end in [at(g.from) - pad, at(g.to) + pad] {
                let corner = window.pixel_snap_point(end) - point(px(2.), px(2.));
                window.paint_quad(fill(Bounds::new(corner, size(px(5.), px(5.))), color));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32) -> Rect {
        Rect { x, y, w, h: 60. }
    }

    #[test]
    fn group_snaps_by_center_without_drift_and_control_releases() {
        let rects = [
            ("a".into(), rect(0., 0., 100.)),
            ("b".into(), rect(150., 0., 100.)),
            ("c".into(), rect(400., 400., 100.)),
        ];
        let mut snap = Alignment::new(&rects, &["a".into(), "b".into()], (10., 10.));
        let camera = Camera::new((1296., 800.));
        let cursor = (332., 110.);
        assert_eq!(snap.adjust(cursor, &rects, &camera, false), (335., 110.));
        assert_eq!(snap.vertical.unwrap().line, 450.);
        assert_eq!(snap.adjust(cursor, &rects, &camera, true), cursor);
        assert!(snap.vertical.is_none());
        assert_eq!(snap.adjust((8., 7.), &rects, &camera, false), (8., 7.));
    }

    #[test]
    fn nearest_visible_edge_wins_with_screen_space_radius() {
        let rects = [
            ("a".into(), rect(0., 0., 100.)),
            ("b".into(), rect(300., 200., 100.)),
            ("c".into(), rect(302., 350., 100.)),
            ("d".into(), rect(304., 3000., 100.)),
        ];
        let mut snap = Alignment::new(&rects, &["a".into()], (0., 0.));
        let mut camera = Camera::new((1296., 800.));
        assert_eq!(
            snap.adjust((304., 196.), &rects, &camera, false),
            (302., 200.)
        );
        camera.zoom_at((0., 0.), 2.);
        assert_eq!(
            snap.adjust((304., 196.), &rects, &camera, false),
            (302., 196.)
        );
        assert!(snap.horizontal.is_none());
    }
}

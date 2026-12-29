use super::*;
use gpui::{PathBuilder, fill, size};
impl CanvasView {
    pub(super) fn normalized(&self, id: &str, pos: Point<Pixels>) -> Option<(f32, f32)> {
        let r = self.rect(id)?;
        let (x, y) = self.canvas_point(pos);
        let pct = |x: f32| (x * 1000.).round().clamp(0., 1000.) / 10.;
        Some((pct((x - r.x) / r.w), pct((y - r.y) / r.h)))
    }
    pub(super) fn visual_start(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        let gesture = match self.hit(e.position, cx) {
            None => Gesture::Marquee,
            Some((id, _)) if e.modifiers.alt => Gesture::Ink(
                id.clone(),
                self.normalized(&id, e.position).into_iter().collect(),
            ),
            Some((id, _)) if e.modifiers.control || e.modifiers.platform => Gesture::Link(id),
            _ => return false,
        };
        self.start = e.position;
        self.last = e.position;
        self.gesture = gesture;
        cx.notify();
        true
    }
    pub(super) fn paint_visual(&self, window: &mut Window, cx: &App) {
        let color = theme::accent();
        if self.gesture == Gesture::Marquee {
            let a = self.start;
            let b = self.last;
            window.paint_quad(fill(
                Bounds::new(
                    point(a.x.min(b.x), a.y.min(b.y)),
                    size((a.x - b.x).abs(), (a.y - b.y).abs()),
                ),
                color.opacity(0.16),
            ));
        }
        let mut path = PathBuilder::stroke(px(2.5));
        let mut drew = false;
        if matches!(self.gesture, Gesture::Link(_)) {
            path.move_to(self.start);
            path.line_to(self.last);
            drew = true;
        }
        let board = self.board.read(cx);
        for (id, r) in &self.rects {
            let Some(b) = board.block(id) else { continue };
            let active = match &self.gesture {
                Gesture::Ink(key, p) if key == id => Some(p),
                _ => None,
            };
            for line in b.marks.iter().chain(active) {
                let at = |&(x, y): &(f32, f32)| {
                    self.origin(r)
                        + point(
                            px(x * r.w * self.camera.zoom / 100.),
                            px(y * r.h * self.camera.zoom / 100.),
                        )
                };
                if let Some((first, rest)) = line.split_first() {
                    path.move_to(at(first));
                    for p in rest {
                        path.line_to(at(p));
                        drew = true;
                    }
                }
            }
        }
        if drew && let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

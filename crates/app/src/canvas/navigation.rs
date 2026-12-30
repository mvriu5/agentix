use super::*;
use crate::ui;

/// Keep animation separate from layout. A dragged block stays exactly under
/// the pointer. Only its outer frame grows, so text doesn't wrap while lifting.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct BlockMotion {
    position: (f32, f32),
    velocity: (f32, f32),
    pub(super) lift: f32,
    lift_velocity: f32,
}

impl BlockMotion {
    pub(super) fn new(r: Rect) -> Self {
        Self {
            position: (r.x, r.y),
            velocity: (0., 0.),
            lift: 0.,
            lift_velocity: 0.,
        }
    }

    pub(super) fn step(&mut self, r: &mut Rect, dt: f32, animate: bool, held: bool) -> bool {
        let lift = if held { 1. } else { 0. };
        if !animate {
            *self = Self {
                lift,
                ..Self::new(*r)
            };
            return false;
        }
        // Exact critically damped spring, preserving velocity when streaming
        // content or another drag changes the target between frames.
        let settle = |p: &mut f32, v: &mut f32, target: f32, rate: f32, epsilon: f32| {
            let d = *p - target;
            // Far from the origin, the next float may be larger than epsilon.
            let epsilon = epsilon.max(target.abs() * f32::EPSILON * 2.);
            if d.abs() < epsilon && v.abs() < rate * epsilon {
                *p = target;
                *v = 0.;
                return false;
            }
            let decay = (-rate * dt).exp();
            let impulse = (*v + rate * d) * dt;
            *p = target + (d + impulse) * decay;
            *v = (*v - rate * impulse) * decay;
            true
        };
        let mut moving = settle(&mut self.lift, &mut self.lift_velocity, lift, 42., 0.002);
        if held {
            self.position = (r.x, r.y);
            self.velocity = (0., 0.);
        } else {
            moving |= settle(&mut self.position.0, &mut self.velocity.0, r.x, 33., 0.15);
            moving |= settle(&mut self.position.1, &mut self.velocity.1, r.y, 33., 0.15);
            (r.x, r.y) = self.position;
        }
        moving
    }
}

#[test]
fn displacement_is_frame_rate_independent_and_drag_has_no_lag() {
    let target = Rect {
        x: 360.,
        y: 120.,
        ..Default::default()
    };
    let mut a = BlockMotion::new(Rect::default());
    let mut b = a;
    for _ in 0..6 {
        let mut r = target;
        a.step(&mut r, 1. / 60., true, false);
    }
    for _ in 0..12 {
        let mut r = target;
        b.step(&mut r, 1. / 120., true, false);
    }
    assert!((a.position.0 - b.position.0).abs() < 0.001);
    assert!(a.position.0 > 0. && a.position.0 < target.x);
    let mut r = target;
    a.step(&mut r, 0.016, true, true);
    assert_eq!(a.position, (target.x, target.y));
    assert!(a.lift > 0. && a.lift < 1.);
    assert!(!a.step(&mut r, 0., false, false));
    assert_eq!(a.lift, 0.);
}

impl CanvasView {
    pub fn focus_blocks(&mut self, selected: bool, cx: &mut Context<Self>) {
        let ids = &self.board.read(cx).selected;
        let area = self
            .rects
            .iter()
            .filter(|(id, _)| !selected || ids.contains(id))
            .map(|(_, r)| *r)
            .reduce(|a, b| a.union(&b));
        if let Some(area) = area {
            self.follow = false;
            self.camera
                .focus(area, self.covered.get(), if selected { 1.6 } else { 1. });
            cx.notify();
        }
    }

    pub fn present(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.follow = false;
        if id.is_some() {
            self.saved.get_or_insert_with(|| self.camera.clone());
            self.hovered = None;
            self.gesture = Gesture::None;
        } else if let Some(mut camera) = self.saved.take() {
            if camera.size != self.camera.size {
                camera.resize(self.camera.size);
            }
            self.camera = camera;
            self.zoomed(cx);
        }
        self.slide = id;
        cx.notify();
    }

    pub(super) fn map(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let bottom = if self.camera.size.0 < 845. {
            self.covered.get().max(120.) - 18.
        } else {
            20.
        };
        let mut panel = div()
            .absolute()
            .bottom(px(bottom))
            .right(px(16.))
            .flex()
            .flex_col()
            .items_end()
            .gap(px(8.));
        if self.map_open {
            let mut viewport = self.camera.visible();
            viewport.h = (viewport.h - self.covered.get() / self.camera.zoom).max(1.);
            let extent = self.rects.iter().fold(viewport, |all, (_, r)| all.union(r));
            let scale = (188. / extent.w).min(118. / extent.h);
            let project = move |r: Rect| {
                div()
                    .absolute()
                    .left(px(100. + (r.x - extent.x - extent.w / 2.) * scale))
                    .top(px(65. + (r.y - extent.y - extent.h / 2.) * scale))
                    .w(px((r.w * scale).max(2.)))
                    .h(px((r.h * scale).max(2.)))
                    .rounded(px(2.))
            };
            let mut map = div().relative().w(px(200.)).h(px(130.)).child(
                project(viewport)
                    .bg(theme::accent().opacity(0.06))
                    .border_1()
                    .border_color(theme::accent()),
            );
            for (i, (id, r)) in self.rects.iter().enumerate() {
                let target = *r;
                map = map.child(
                    project(target)
                        .id(("locate", i))
                        .cursor_pointer()
                        .bg(if self.board.read(cx).selected.contains(id) {
                            theme::accent()
                        } else {
                            theme::muted().opacity(0.48)
                        })
                        .hover(|d| d.bg(theme::accent()))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.follow = false;
                            v.camera.focus(target, v.covered.get(), 1.);
                            cx.notify();
                        })),
                );
            }
            panel = panel.child(ui::popover().child(map));
        }
        panel.child(
            ui::popover().child(
                ui::icon_button("map-toggle", "atlas", "Minikarte ein-/ausblenden")
                    .when(self.map_open, |b| b.bg(theme::subtle()))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.map_open = !v.map_open;
                        cx.notify();
                    })),
            ),
        )
    }
}

use super::*;
use crate::ui;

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

//! Inline tool layout. The GPUI block owns the title and frame. The native
//! child occupies only the exposed portion of the editor inside that frame.
use super::*;
use crate::{browser::Drawer, ui};
use gpui::{AnyElement, FontWeight};
use serde_json::Value;

pub(super) struct EditorFrame {
    id: String,
    full: Bounds<Pixels>,
    exposed: Bounds<Pixels>,
}
impl EditorFrame {
    pub(super) fn new(id: String, full: Bounds<Pixels>) -> Self {
        Self {
            id,
            full,
            exposed: full,
        }
    }
    pub(super) fn exclude(&mut self, front: Bounds<Pixels>) {
        let b = self.exposed;
        if !b.intersects(&front) {
            return;
        }
        let hit = b.intersect(&front);
        // Native child windows are rectangular. Keep the largest unobstructed section.
        let choices = [
            Bounds::from_corners(b.origin, point(hit.left(), b.bottom())),
            Bounds::from_corners(b.origin, point(b.right(), hit.top())),
            Bounds::from_corners(point(hit.right(), b.top()), b.bottom_right()),
            Bounds::from_corners(point(b.left(), hit.bottom()), b.bottom_right()),
        ];
        self.exposed = choices
            .into_iter()
            .max_by_key(|r| (f32::from(r.size.width) * f32::from(r.size.height)) as usize)
            .unwrap();
    }
}
pub(super) const HEADER: f32 = 36.;
pub(super) struct Panel {
    pub height: f32,
    pub focused: bool,
    pub name: String,
    pub actions: Vec<Value>,
    pub owner: Entity<CanvasView>,
}
impl Panel {
    pub fn element(&self, id: &str, z: f32) -> AnyElement {
        let owner = self.owner.clone();
        let key = id.to_string();
        let mut head = div()
            .flex()
            .gap(px(6. * z))
            .items_center()
            .h(px(HEADER * z))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_size(px(14. * z))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.name.clone()),
            );
        for (i, action) in self.actions.iter().enumerate() {
            let a = action.clone();
            let owner = self.owner.clone();
            let key = key.clone();
            head = head.child(
                ui::button(gpui::SharedString::from(format!("tool-{key}-{i}")))
                    .text_size(px(12. * z))
                    .text_color(theme::accent())
                    .child(a["label"].as_str().unwrap_or("").to_string())
                    .on_click(move |_, _, cx| {
                        let board = owner.read(cx).board.clone();
                        board.update(cx, |b, cx| b.action(&key, &a, cx));
                    }),
            );
        }
        if !self.focused {
            let view = owner.clone();
            let id = key.clone();
            head = head.child(
                ui::button(gpui::SharedString::from(format!("focus-tool-{id}")))
                    .p_1()
                    .rounded(px(6. * z))
                    .hover(|b| b.bg(theme::subtle()))
                    .child(ui::icon("expand", 14. * z, theme::muted()))
                    .tooltip(ui::tooltip("Auf Fenstergröße erweitern"))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, w, cx| {
                        w.focus(&view.focus_handle(cx), cx);
                        view.read(cx)
                            .board
                            .clone()
                            .update(cx, |_, cx| cx.emit(BoardEvent::FocusTool(id.clone())));
                    }),
            );
        }
        head = head.child(
            ui::button(gpui::SharedString::from(format!("fold-{id}")))
                .text_size(px(12. * z))
                .px(px(6. * z))
                .rounded(px(6. * z))
                .text_color(theme::muted())
                .hover(|b| b.bg(theme::subtle()))
                .child("Einklappen")
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    owner.update(cx, |v, cx| {
                        v.editors.remove(&key);
                        v.folded.insert(key.clone());
                        v.heights.remove(&key);
                        cx.notify();
                    });
                }),
        );
        div()
            .child(head)
            .child(
                div()
                    .h(px(z * self.height))
                    .w_full()
                    .rounded(px(12. * z))
                    .bg(theme::subtle()),
            )
            .into_any_element()
    }
}
impl CanvasView {
    pub(crate) fn mount(&mut self, id: String, panel: Drawer, cx: &mut Context<Self>) {
        self.heights.remove(&id);
        self.folded.remove(&id);
        self.editors.insert(id, panel);
        cx.notify();
    }
    pub(super) fn panel(
        &self,
        owner: Entity<Self>,
        b: &agentix_core::model::Block,
        view: &Entity<agentix_blocks::BlockView>,
        cx: &App,
    ) -> Option<Panel> {
        if !cfg!(any(windows, target_os = "macos")) {
            return None;
        }
        if self.folded.contains(&b.id) || self.editors.get(&b.id).is_some_and(Drawer::failed) {
            return None;
        }
        let spec = view.read(cx).tool_spec();
        if spec.is_none() && !(b.kind == Kind::Iframe && self.editors.contains_key(&b.id)) {
            return None;
        }
        let spec = spec.unwrap_or(&Value::Null);
        let kind = spec["tool"].as_str().unwrap_or("Web");
        let height = match kind {
            "quiz" | "theme" => 360.,
            "audio" => 420.,
            "spreadsheet" | "gantt" => 560.,
            "whiteboard" | "model" | "globe" | "circuit" => 610.,
            _ => 480.,
        };
        // Older grids were pinned at compact preview heights. Fit the live
        // editor into its row so the next native child cannot cover its controls.
        let mut height: f32 = height;
        if let Some(space) = b.space.filter(|_| b.pin.is_none()) {
            height = height.min((space.bottom - space.top - HEADER - 12.).max(360.));
        }
        if let Some(pin) = b.pin.filter(|_| b.dashboard.is_none()) {
            for next in self
                .board
                .read(cx)
                .canvas
                .blocks
                .iter()
                .filter_map(|block| block.pin)
            {
                let gap = next.y - pin.y;
                if gap >= 350.
                    && next.x < pin.x + pin.w.unwrap_or(360.)
                    && pin.x < next.x + next.w.unwrap_or(360.)
                {
                    height = height.min(gap - HEADER - crate::layout::GAP);
                }
            }
        }
        let title = b.title.clone().unwrap_or_else(|| kind.to_owned());
        let focused = self.slide.as_ref() == Some(&b.id);
        Some(Panel {
            focused,
            height,
            name: title,
            actions: spec["actions"]
                .as_array()
                .into_iter()
                .flatten()
                .take(4)
                .cloned()
                .collect(),
            owner,
        })
    }
    pub(super) fn layout_editors(
        entity: &Entity<Self>,
        frames: Vec<EditorFrame>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let v = entity.read(cx);
        let mut visible = v.bounds;
        let zoom = v.camera.zoom;
        let board = v.board.clone();
        visible.size.height = (visible.size.height
            - if v.slide.is_some() {
                px(60.)
            } else {
                px((v.covered.get() - 24.).max(0.))
            })
        .max(px(0.));
        let mut active = std::collections::HashSet::new();
        let mut positions = vec![];
        let mut pending = vec![];
        if !v.blocked {
            for EditorFrame {
                id,
                full: area,
                exposed,
            } in frames
            {
                // The native child sits above GPUI, so leave the map and its toggle reachable.
                let mut clip = exposed.intersect(&visible);
                if v.slide.is_none() {
                    let narrow = v.camera.size.0 < 845.;
                    let bottom = if narrow {
                        v.covered.get().max(120.) - 18.
                    } else {
                        20.
                    };
                    let map_width = if v.map_open { 236. } else { 64. };
                    let map_height = if v.map_open { 198. } else { 48. };
                    if clip.right() > v.bounds.right() - px(map_width)
                        || (narrow && clip.left() < v.bounds.left() + px(64.))
                    {
                        let top = v.bounds.bottom() - px(bottom + map_height);
                        clip.size.height = clip.size.height.min(top - clip.top());
                    }
                }
                if clip.size.width < px(6.) || clip.size.height < px(6.) {
                    continue;
                }
                if let Some(panel) = v.editors.get(&id) {
                    active.insert(id.clone());
                    positions.push((panel.clone(), area, clip));
                } else {
                    pending.push(id);
                }
            }
        }
        for id in pending {
            let board = board.clone();
            cx.defer(move |cx| board.update(cx, |_, cx| cx.emit(BoardEvent::OpenTool(id))));
        }
        for (id, panel) in &entity.read(cx).editors {
            if !active.contains(id) {
                panel.hide();
            }
        }
        #[cfg(any(windows, target_os = "macos"))]
        for (panel, area, clip) in positions {
            panel.sync_tool(board.read(cx));
            panel.place(area, clip, zoom, window, cx);
        }
    }
}

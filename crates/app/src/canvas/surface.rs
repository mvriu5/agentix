//! Measures, places and paints the blocks that are in view.

use super::{CanvasView, FRAME, GRIP, Measured};
use crate::{
    board::Board,
    layout::{COLUMN, Cell, Rect, arrange},
    ui,
};
use agentix_blocks::theme;
use agentix_core::model::Kind;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Corners, DispatchPhase, Edges, Element,
    ElementId, Entity, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, IntoElement,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollEvent,
    Style, Window, div, point, prelude::*, px, quad, relative, size, transparent_black,
};
use std::time::Instant;

const FADE: f32 = 0.35;
/// Keep shadows and spring overshoot at the edge, but avoid rasterizing hidden rows.
const MARGIN: f32 = 24.;

#[path = "cursors.rs"]
mod cursors;

pub struct Surface(pub Entity<CanvasView>);

/// What is needed to draw one block, copied out of the board.
struct Item {
    panel: Option<super::inline::Panel>,
    id: String,
    /// Fetch heavy content only when the block is measured or visible.
    source: usize,
    revision: u64,
    /// 0 when it appears, 1 once it is fully there.
    age: f32,
    pinned: bool,
    selected: bool,
    cell: Cell,
}

impl Measured {
    fn matches(&self, index: usize, cell: Cell, revision: u64, panel_height: Option<f32>) -> bool {
        self.index == index
            && self.cell == cell
            && self.revision == revision
            && self.panel_height == panel_height
    }
}

struct Painted {
    element: AnyElement,
    lift: f32,
    /// Frame colour, if there is one.
    area: Bounds<Pixels>,
    /// Blocks that were moved may lie on others and need a background to stay readable.
    fill: gpui::Hsla,
    border: gpui::Hsla,
}

pub struct Prepaint {
    hitbox: Hitbox,
    blocks: Vec<Painted>,
    pointers: Vec<AnyElement>,
    toolbar: Option<AnyElement>,
    grip: Option<AnyElement>,
}

fn items(board: &Board, animate: bool, owner: &Entity<CanvasView>, cx: &App) -> Vec<Item> {
    let blocks = board
        .canvas
        .blocks
        .iter()
        .enumerate()
        .filter_map(|(source, block)| {
            let slot = board.slots.get(&block.id)?;
            let age = slot
                .born
                .filter(|_| animate)
                .map_or(1., |born| (born.elapsed().as_secs_f32() / FADE).min(1.));
            let panel = matches!(block.kind, super::Kind::Tool | super::Kind::Iframe)
                .then(|| owner.read(cx).panel(owner.clone(), block, &slot.view, cx))
                .flatten();
            Some(Item {
                panel,
                id: block.id.clone(),
                source,
                revision: slot.revision,
                age: 1. - (1. - age).powi(3),
                pinned: block.pin.is_some(),
                selected: board.selected.contains(&block.id),
                cell: Cell::of(block),
            })
        });
    blocks.collect()
}

fn grip() -> AnyElement {
    div()
        .w(px(GRIP.0))
        .h(px(GRIP.1))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .bg(theme::surface())
        .border_1()
        .border_color(theme::border())
        .child(ui::icon("grip", 14., theme::muted()))
        .into_any_element()
}

/// At overview scale a grid cell or widget control is only a few pixels high.
/// Preserve the measured footprint, but replace dense controls and animated
/// scenes with a legible label until the pointer or selection reaches them.
fn overview_label(kind: Kind, zoom: f32, engaged: bool) -> Option<&'static str> {
    if zoom > 0.43 || engaged {
        return None;
    }
    Some(match kind {
        Kind::Text => "Text",
        Kind::Grid => "Tabelle",
        Kind::Form => "Formular",
        Kind::Comparison => "Vergleich",
        Kind::Kanban => "Kanban",
        Kind::Timeline => "Zeitachse",
        Kind::Calendar => "Kalender",
        Kind::Map => "Karte",
        Kind::Mindmap => "Mindmap",
        Kind::Flowchart => "Ablauf",
        Kind::Scene => "3D-Szene",
        Kind::Simulation => "Simulation",
        Kind::Widget => "Widget",
        Kind::Tool => "Werkzeug",
        _ => return None,
    })
}

fn overview(
    title: Option<String>,
    label: &'static str,
    rect: Rect,
    zoom: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let w = px(rect.w * zoom);
    let h = px(rect.h * zoom);
    let heading = title.unwrap_or_else(|| label.to_owned());
    let mut tile = div()
        .w(w)
        .h(h)
        .overflow_hidden()
        .rounded(px(6.))
        .bg(theme::subtle())
        .border_l_2()
        .border_color(theme::accent())
        .flex()
        .flex_col()
        .justify_center()
        .px(px(7.))
        .text_size(px(11.))
        .line_height(px(15.))
        .text_color(theme::muted())
        .when(h > px(32.) && heading != label, |tile| {
            tile.child(div().truncate().child(label))
        })
        .child(
            div()
                .truncate()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme::text())
                .child(heading),
        )
        .into_any_element();
    tile.layout_as_root(
        size(AvailableSpace::Definite(w), AvailableSpace::Definite(h)),
        window,
        cx,
    );
    tile
}

/// Lays a block out at its width and returns it with its height in canvas pixels.
fn measure(
    owner: &Entity<CanvasView>,
    item: &Item,
    width: f32,
    zoom: f32,
    window: &mut Window,
    cx: &mut App,
) -> (AnyElement, f32) {
    let width = px(width * zoom);
    let board = owner.read(cx).board.read(cx);
    let block = &board.canvas.blocks[item.source];
    let body = match &item.panel {
        Some(p) => p.element(&item.id, zoom),
        None => board.slots[&item.id].view.clone().into_any_element(),
    };
    let mut element = div()
        .w(width)
        .opacity(item.age)
        .children(
            block
                .title
                .clone()
                .filter(|_| item.panel.is_none())
                .map(|title| {
                    div()
                        .pb(px(10. * zoom))
                        .text_size(px(15. * zoom))
                        .line_height(px(20. * zoom))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme::text())
                        .child(title)
                }),
        )
        .child(body)
        .children(block.comments.iter().map(|note| {
            div()
                .mt(px(8. * zoom))
                .border_l_2()
                .border_color(theme::accent())
                .pl(px(8. * zoom))
                .text_size(px(13. * zoom))
                .text_color(theme::muted())
                .child(note.clone())
        }))
        .into_any_element();
    let slot = &board.slots[&item.id];
    if item.panel.is_none() && slot.rendered_scale.replace(zoom) != zoom {
        let view = slot.view.clone();
        view.update(cx, |view, cx| view.set_scale(zoom, cx));
    }
    let space = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
    let height = element.layout_as_root(space, window, cx).height;
    (element, f32::from(height) / zoom)
}

impl Surface {
    fn toolbar(&self, item: &Item, cx: &App) -> AnyElement {
        let board = self.0.read(cx).board.clone();
        let any_pinned = item.pinned;
        let reset = board.clone();
        let note = board.clone();
        let reference = board.clone();
        let erase = board.clone();
        let voice = board.clone();
        let ink = board.clone();
        let ink_id = item.id.clone();
        let id = item.id.clone();
        let key = id.clone();
        let marked = board
            .read(cx)
            .block(&id)
            .is_some_and(|b| !b.marks.is_empty());
        let b = board.read(cx);
        let actions = crate::board::actions::actions(b.canvas.blocks[item.source].kind, b.selected.len() > 1, marked);
        let ready = b.selected.iter().all(|id| b.block(id).is_some_and(|b| !b.streaming));
        div()
            .occlude()
            .flex()
            .gap(px(2.))
            .p(px(3.))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .rounded(px(10.))
            .shadow(ui::shadow())
            .items_center()
            .when(ready, |el| el.children(actions.iter().enumerate().map(|(i, &(label, action))| {
                let board = board.clone();
                ui::button(("object-action", i))
                    .debug_selector(move || format!("object-action-{i}").into())
                    .h(px(26.)).px(px(8.)).rounded(px(7.)).text_size(px(12.))
                    .text_color(theme::accent()).bg(theme::accent().opacity(0.07))
                    .hover(|el| el.bg(theme::accent().opacity(0.15)))
                    .child(label)
                    .on_click(move |_, _, cx| board.update(cx, |b,cx| b.run_action(action,cx)))
            })))
            .when(b.selected.len() == 1 && item.panel.is_none(), |el| el.child(
                ui::icon_button("mark-block", "pencil", "Bereich auf dem Block umkreisen")
                    .debug_selector(|| "mark-block".into())
                    .when(b.ink_target.as_ref() == Some(&id), |el| el.bg(theme::accent().opacity(0.20)))
                    .on_click(move |_, _, cx| ink.update(cx, |b, cx| {
                        b.ink_target = (b.ink_target.as_ref() != Some(&ink_id)).then(|| ink_id.clone());
                        cx.notify();
                    }))
            ))
            .when(cfg!(windows), |el| el.child(
                ui::icon_button("voice-action", "mic", "Zur Auswahl diktieren · erneut klicken zum Beenden")
                    .on_click(move |_, _, cx| voice.update(cx, |_, cx| cx.emit(crate::board::BoardEvent::Voice)))
            ))
            .child(
                ui::icon_button(
                    "reference",
                    "target-block",
                    "Eigene Anweisung · Umschalt+Alt zum Markieren",
                )
                .on_click(move |_, _, cx| {
                    reference.update(cx, |b, cx| {
                        cx.emit(crate::board::BoardEvent::Draft(format!(
                            "[{}] ",
                            b.selected.join(", ")
                        )))
                    })
                }),
            )
            .child(
                ui::icon_button(
                    "comment",
                    "note-block",
                    "Lokalen Kommentar schreiben und mit Enter speichern",
                )
                .on_click(move |_, _, cx| {
                    note.update(cx, |_, cx| {
                        cx.emit(crate::board::BoardEvent::Draft(format!("/note {id} ")))
                    })
                }),
            )
            .when(marked, |el| {
                el.child(
                    ui::icon_button("erase", "reset", "Markierungen löschen").on_click(
                        move |_, _, cx| erase.update(cx, |b, cx| b.mark(&key, vec![], cx)),
                    ),
                )
            })
            .when(any_pinned, |el| {
                let tip = "Position zurücksetzen";
                el.child(
                    ui::icon_button("unpin", "reset", tip).on_click(move |_, _, cx| {
                        reset.update(cx, |board, cx| board.unpin(&board.selected.clone(), cx));
                    }),
                )
            })
            .child(
                ui::icon_button("delete", "trash", "Löschen (Entf)").on_click(move |_, _, cx| {
                    board.update(cx, |board, cx| board.delete(&board.selected.clone(), cx));
                }),
            )
            .into_any_element()
    }
}

impl Element for Surface {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        Some("surface".into())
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
        let style = Style {
            size: size(relative(1.).into(), relative(1.).into()),
            ..Default::default()
        };
        (window.request_layout(style, [], cx), ())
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
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let animate = !cx.reduce_motion();
        self.0.update(cx, |v, cx| {
            let board = v.board.read(cx);
            v.editors.retain(|id, d| {
                board.slots.contains_key(id)
                    && board
                        .block(id)
                        .is_some_and(|b| d.matches_block(b, board.slots[id].revision))
            });
            v.folded.retain(|id| board.slots.contains_key(id));
        });
        let view = self.0.read(cx);
        let board = view.board.read(cx);
        let mut items = items(board, animate, &self.0, cx);
        for item in &mut items {
            if let Some(panel) = item.panel.as_mut().filter(|p| p.focused) {
                item.cell.width = (f32::from(bounds.size.width) - 64.).max(260.);
                panel.height =
                    (f32::from(bounds.size.height) - 134. - super::inline::HEADER).max(240.);
            }
        }
        let agents = board.working();
        let (busy, touched) = (board.busy(), board.touched.clone());
        let zoom = view.camera.zoom;
        let mut moving = items.iter().any(|item| item.age < 1.);

        // Panning changes visibility, not placement. Avoid the obstacle search
        // on every animation frame, even when there are many offscreen rows.
        let mut elements: Vec<Option<AnyElement>> = (0..items.len()).map(|_| None).collect();
        let cached: Option<Vec<Rect>> = if view.repack || view.heights.len() != items.len() {
            None
        } else {
            items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let m = view.heights.get(&item.id)?;
                    m.matches(
                        index,
                        item.cell,
                        item.revision,
                        item.panel.as_ref().map(|p| p.height),
                    )
                    .then_some(m.target)
                })
                .collect()
        };
        let repacked = cached.is_none();
        let mut rects = cached.unwrap_or_else(|| {
            let cells: Vec<_> = items.iter().map(|item| item.cell).collect();
            arrange(&cells, |at, width| {
                let item = &items[at];
                let known = self
                    .0
                    .read(cx)
                    .heights
                    .get(&item.id)
                    .filter(|m| m.panel_height == item.panel.as_ref().map(|p| p.height))
                    .filter(|known| known.revision == item.revision && known.target.w == width);
                if let Some(known) = known {
                    known.target.h
                } else {
                    let (element, height) = measure(&self.0, item, width, zoom, window, cx);
                    elements[at] = Some(element);
                    height
                }
            })
        });

        // Move the view.
        let now = Instant::now();
        self.0.update(cx, |view, cx| {
            view.bounds = bounds;
            let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            if view.camera.size != size {
                view.camera.resize(size);
                let scale = view.camera.zoom;
                let board = view.board.clone();
                cx.defer(move |cx| board.update(cx, |b, cx| b.set_scale(scale, cx)));
            }
            let covered = view.covered.get();
            let block = touched
                .filter(|_| view.follow)
                .and_then(|id| items.iter().position(|item| item.id == id));
            if let Some(id) = &view.slide {
                if let Some(at) = items.iter().position(|item| &item.id == id) {
                    view.camera.focus(rects[at], 78., 1.65);
                }
            } else if std::mem::take(&mut view.fit_layout) {
                if let Some(area) = rects.iter().copied().reduce(|a, b| a.union(&b)) {
                    view.follow = false;
                    view.camera.focus(area, covered, 1.);
                }
            } else if let Some(id) = view.choice.take() {
                if let Some(at) = items.iter().position(|item| item.id == id) {
                    view.camera.reveal(&rects[at], covered);
                }
            } else if let Some(at) = block {
                view.camera.reveal(&rects[at], covered);
            } else if !busy {
                view.follow = false;
            }
            let column = Rect {
                w: COLUMN,
                ..Default::default()
            };
            let content = rects.iter().fold(column, |all, rect| all.union(rect));
            if view.rects.is_empty()
                && view.slide.is_none()
                && !busy
                && let Some(first) = rects.first()
                && !rects.iter().any(|r| r.intersects(&view.camera.visible()))
            {
                view.camera.reveal(first, covered);
                view.camera.step(0., false);
            }
            if view.slide.is_none() {
                view.camera.clamp(&content, covered);
            }
            let seconds = view
                .frame
                .map_or(0.016, |f| (now - f).as_secs_f32().min(0.05));
            if view.camera.zoom_pending() {
                // Advance between frames so block sizes and origins always use
                // the same scale, including while the pointer is moving.
                moving = true;
                let view = cx.entity();
                cx.defer(move |cx| {
                    view.update(cx, |v, cx| {
                        if v.camera.zoom_pending() {
                            v.camera.step_zoom(seconds, animate);
                            v.zoomed(cx);
                        }
                    })
                });
            } else {
                moving |= view.camera.step(seconds, animate);
            }
            if view.camera.zoom != zoom {
                let view = cx.entity();
                cx.defer(move |cx| view.update(cx, |v, cx| v.zoomed(cx)));
            }
            if view.slide.is_none() {
                view.board
                    .read(cx)
                    .viewport
                    .set(Some(view.camera.placement_space(covered)));
            }
            if !repacked && view.board.read(cx).frames.borrow().len() == items.len() {
                return;
            }
            let mut frames = view.board.read(cx).frames.borrow_mut();
            frames.clear();
            frames.extend(items.iter().zip(&rects).map(|(item, rect)| {
                (
                    item.id.clone(),
                    agentix_core::model::Space {
                        left: rect.x,
                        top: rect.y,
                        right: rect.right(),
                        bottom: rect.bottom(),
                    },
                )
            }));
        });

        // Blocks glide to a new place instead of jumping there.
        self.0.update(cx, |view, cx| {
            let seconds = view
                .frame
                .map_or(0.016, |f| (now - f).as_secs_f32().min(0.05));
            if repacked {
                let slots = &view.board.read(cx).slots;
                view.heights.retain(|id, _| slots.contains_key(id));
            }
            for (index, (item, rect)) in items.iter().zip(&mut rects).enumerate() {
                let target = *rect;
                let known = view.heights.get(&item.id);
                let mut motion =
                    known.map_or_else(|| super::navigation::BlockMotion::new(target), |m| m.motion);
                moving |= motion.step(rect, seconds, animate, view.held(&item.id));
                if !repacked && known.is_some_and(|m| m.motion == motion) {
                    continue;
                }
                let measured = Measured {
                    index,
                    cell: item.cell,
                    panel_height: item.panel.as_ref().map(|p| p.height),
                    revision: item.revision,
                    target,
                    motion,
                };
                if let Some(m) = view.heights.get_mut(&item.id) {
                    *m = measured;
                } else {
                    view.heights.insert(item.id.clone(), measured);
                }
            }
        });

        // Cull at the interpolated position. A block crossing the viewport must
        // stay visible even when its destination is already offscreen.
        let visible = self.0.read(cx).camera.visible().grow(MARGIN / zoom);
        let mut repack = false;
        let mut simplified = vec![false; items.len()];
        for (at, item) in items.iter().enumerate() {
            let rect = &mut rects[at];
            let view = self.0.read(cx);
            if !rect.grow(FRAME).intersects(&visible)
                || view.slide.as_ref().is_some_and(|id| id != &item.id)
            {
                elements[at] = None;
                continue;
            }
            let block = &view.board.read(cx).canvas.blocks[item.source];
            if let Some(label) = overview_label(
                block.kind,
                zoom,
                item.selected
                    || block.streaming
                    || (block.kind == Kind::Text && (zoom > 0.35 || rect.h * zoom < 16.))
                    || view.slide.is_some()
                    || view.hovered.as_ref() == Some(&item.id)
                    || view.held(&item.id)
                    || view.editors.contains_key(&item.id),
            ) {
                simplified[at] = true;
                let heading = block.title.clone().or_else(|| {
                    (block.kind == Kind::Text).then(|| {
                        block
                            .body
                            .trim_start()
                            .lines()
                            .next()
                            .unwrap_or_default()
                            .trim_start_matches('#')
                            .trim()
                            .chars()
                            .take(80)
                            .collect::<String>()
                    })
                });
                elements[at] = Some(overview(heading, label, *rect, zoom, window, cx));
            } else if elements[at].is_none() {
                let (element, height) = measure(&self.0, item, rect.w, zoom, window, cx);
                if height != rect.h {
                    repack = true;
                    moving |= (height - rect.h).abs() > 0.5;
                    rect.h = height;
                    self.0.update(cx, |view, _| {
                        view.heights.get_mut(&item.id).unwrap().target.h = height;
                    });
                }
                elements[at] = Some(element);
            }
        }
        self.0.update(cx, |view, _| {
            view.repack = repack;
            view.frame = moving.then_some(now);
        });
        if moving && self.0.read(cx).map_open {
            let v = self.0.clone();
            cx.defer(move |cx| v.update(cx, |_, cx| cx.notify()));
        }
        if moving {
            window.request_animation_frame();
        }

        // Pinned blocks lie on top of the flow, the ones in hand on top of everything.
        let order = self.0.update(cx, |view, _| {
            let temporary = view.slide.is_some()
                || matches!(
                    view.gesture,
                    super::Gesture::Move { .. } | super::Gesture::Resize { .. }
                );
            if repacked || temporary {
                view.paint_order = None;
            }
            if let Some(order) = &view.paint_order {
                for ((_, painted), &index) in view.rects.iter_mut().zip(order.iter()) {
                    *painted = rects[index];
                }
                return order.clone();
            }
            let mut order: Vec<_> = (0..items.len())
                .filter(|&i| view.slide.as_ref().is_none_or(|id| id == &items[i].id))
                .collect();
            order.sort_by_key(|&at| (view.held(&items[at].id), items[at].pinned));
            view.rects = order
                .iter()
                .map(|&at| (items[at].id.clone(), rects[at]))
                .collect();
            let order = std::rc::Rc::<[usize]>::from(order);
            if !temporary {
                view.paint_order = Some(order.clone());
            }
            order
        });

        let mut editor_frames: Vec<super::inline::EditorFrame> = vec![];
        let (blocks, toolbar, grip) =
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                let mut blocks = vec![];
                for &at in order.iter() {
                    let (item, rect) = (&items[at], &rects[at]);
                    let Some(mut element) = elements[at].take() else {
                        continue;
                    };
                    let view = self.0.read(cx);
                    let rise = point(px(0.), px(10. * (1. - item.age)));
                    let origin = window.pixel_snap_point(view.origin(rect) + rise);
                    let color = if view.slide.is_some() {
                        None
                    } else if let Some(agent) = agents
                        .iter()
                        .find(|agent| agent.focus.as_ref() == Some(&item.id))
                    {
                        Some(crate::composer::activity::tint(agent))
                    } else if item.selected || view.board.read(cx).highlighted.contains(&item.id) {
                        Some(theme::accent())
                    } else if view.hovered.as_ref() == Some(&item.id) {
                        Some(theme::border())
                    } else {
                        None
                    };
                    let area = Bounds::new(origin, size(px(rect.w * zoom), px(rect.h * zoom)));
                    let lift = view.heights[&item.id].motion.lift;
                    let moved = item.pinned || lift > 0.;
                    let fill = if moved {
                        theme::surface()
                    } else {
                        transparent_black()
                    };
                    // Overlapping pinned blocks must remain above earlier native children.
                    for frame in &mut editor_frames {
                        frame.exclude(area);
                    }
                    if let Some(p) = item.panel.as_ref().filter(|_| !simplified[at]) {
                        let start = origin + point(px(0.), px(super::inline::HEADER * zoom));
                        let region =
                            Bounds::new(start, size(px(rect.w * zoom), px(p.height * zoom)));
                        editor_frames
                            .push(super::inline::EditorFrame::new(item.id.clone(), region));
                    }
                    element.prepaint_at(origin, window, cx);
                    blocks.push(Painted {
                        element,
                        lift,
                        area: area.dilate(px(FRAME * zoom + 4. * lift)),
                        fill,
                        border: color.unwrap_or(transparent_black()),
                    });
                }

                // One toolbar for the whole selection, at the block chosen last.
                let last = self.0.read(cx).board.read(cx).selected.last().cloned();
                let at = items
                    .iter()
                    .position(|item| Some(&item.id) == last.as_ref());
                let resting = self.0.read(cx).slide.is_none()
                    && self.0.read(cx).gesture == super::Gesture::None;
                let in_view = |at: &usize| rects[*at].grow(FRAME).intersects(&visible);
                let toolbar = at.filter(|at| resting && in_view(at)).map(|at| {
                    let mut toolbar = self.toolbar(&items[at], cx);
                    let space = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
                    let area = toolbar.layout_as_root(space, window, cx);
                    let frame = rects[at].grow(FRAME);
                    let view = self.0.read(cx);
                    let corner = view.origin(&Rect {
                        x: frame.right(),
                        ..frame
                    });
                    let x = (corner.x - area.width).min(bounds.right() - area.width - px(8.));
                    let y = (corner.y - area.height - px(6.)).max(bounds.top() + px(4.));
                    toolbar.prepaint_at(point(x.max(bounds.left() + px(8.)), y), window, cx);
                    toolbar
                });
                let view = self.0.read(cx);
                let hovered = view
                    .rects
                    .iter()
                    .find(|(id, _)| Some(id) == view.hovered.as_ref());
                let place = hovered.map(|(_, rect)| view.origin(&view.grip(rect)));
                let grip = place.filter(|_| resting).map(|place| {
                    let mut grip = grip();
                    let space = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
                    grip.prepaint_as_root(place, space, window, cx);
                    grip
                });
                (blocks, toolbar, grip)
            });
        CanvasView::layout_editors(&self.0, editor_frames, window, cx);
        let pointers = cursors::prepare(&self.0, &agents, bounds, now, window, cx);
        Prepaint {
            pointers,
            hitbox,
            blocks,
            toolbar,
            grip,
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
        // Listeners registered later hear events first, so blocks can keep them.
        if self.0.read(cx).slide.is_none() {
            self.listen(&prepaint.hitbox, window);
        }
        if let Some(cursor) = self.0.read(cx).cursor() {
            if self.0.read(cx).gesture == super::Gesture::None {
                window.set_cursor_style(cursor, &prepaint.hitbox);
            } else {
                window.set_window_cursor_style(cursor);
            }
        }
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if self.0.read(cx).slide.is_none() {
                super::connections::paint(self.0.read(cx), window, cx);
            }
            for block in &mut prepaint.blocks {
                if block.lift > 0. {
                    let lift = block.lift;
                    let shadow = gpui::BoxShadow::new(
                        px(0.),
                        px(8. * lift),
                        gpui::hsla(0.61, 0.4, 0.09, 0.18 * lift),
                    )
                    .blur_radius(px(24. * lift));
                    window.paint_drop_shadows(block.area, Corners::all(px(10.)), &[shadow]);
                }
                if block.fill.a > 0. || block.border.a > 0. {
                    window.paint_quad(quad(
                        block.area,
                        Corners::all(px(10.)),
                        block.fill,
                        Edges::all(px(1.)),
                        block.border,
                        Default::default(),
                    ));
                }
                block.element.paint(window, cx);
            }
            self.0.read(cx).paint_visual(window, cx);
            for pointer in &mut prepaint.pointers {
                pointer.paint(window, cx);
            }
            for element in prepaint.grip.iter_mut().chain(&mut prepaint.toolbar) {
                element.paint(window, cx);
            }
        });
    }
}

impl Surface {
    fn listen(&self, hitbox: &Hitbox, window: &mut Window) {
        let (view, area) = (self.0.clone(), hitbox.clone());
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture
                && area.is_hovered(window)
                && e.button == MouseButton::Left
                && (e.modifiers.shift || view.read(cx).board.read(cx).ink_target.is_some())
                && view.update(cx, |v, cx| v.visual_start(e, cx))
            {
                cx.stop_propagation();
                return;
            }
            if phase == DispatchPhase::Bubble && area.is_hovered(window) {
                view.update(cx, |view, cx| view.mouse_down(e, window, cx));
            }
        });
        let (view, area) = (self.0.clone(), hitbox.clone());
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                let over = area.is_hovered(window);
                view.update(cx, |view, cx| view.mouse_move(e, over, cx));
            }
        });
        let view = self.0.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
            let ours = matches!(e.button, MouseButton::Left | MouseButton::Middle);
            if phase == DispatchPhase::Capture && ours {
                view.update(cx, |view, cx| view.mouse_up(e.position, cx));
            }
        });
        let (view, area) = (self.0.clone(), hitbox.clone());
        window.on_mouse_event(move |e: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && area.should_handle_scroll(window) {
                view.update(cx, |view, cx| view.scroll(e, cx));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentix_core::model::{Block, Pin};

    #[test]
    fn dense_overviews_restore_detail_on_interaction_or_zoom() {
        for kind in [Kind::Grid, Kind::Scene, Kind::Tool, Kind::Widget] {
            assert!(overview_label(kind, 0.35, false).is_some());
            assert!(overview_label(kind, 0.35, true).is_none());
            assert!(overview_label(kind, 0.5, false).is_none());
        }
        assert!(overview_label(Kind::Image, 0.25, false).is_none());
    }

    #[test]
    fn packed_layout_depends_on_order_content_and_geometry_but_not_animation() {
        let mut block = Block::default();
        let cell = Cell::of(&block);
        let cached = Measured {
            cell,
            index: 1,
            revision: 3,
            panel_height: None,
            target: Rect::default(),
            motion: super::super::navigation::BlockMotion::new(Rect::default()),
        };
        assert!(cached.matches(1, cell, 3, None));
        assert!(!cached.matches(0, cell, 3, None));
        assert!(!cached.matches(1, cell, 4, None));
        assert!(!cached.matches(1, cell, 3, Some(360.)));
        block.pin = Some(Pin {
            x: 25.,
            y: 0.,
            w: None,
        });
        assert!(!cached.matches(1, Cell::of(&block), 3, None));
    }
}

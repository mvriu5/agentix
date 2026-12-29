//! Measures, places and paints the blocks that are in view.

use super::{CanvasView, FRAME, GRIP, Measured};
use crate::{
    board::Board,
    layout::{COLUMN, Cell, Rect, arrange},
    ui,
};
use agentix_blocks::{BlockView, theme};
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Corners, DispatchPhase, Edges, Element,
    ElementId, Entity, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, IntoElement,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollEvent,
    SharedString, Style, Window, div, point, prelude::*, px, quad, relative, size,
    transparent_black,
};
use std::time::Instant;

const FADE: f32 = 0.35;
/// Blocks just outside of the view are drawn too, so scrolling never shows a gap.
const MARGIN: f32 = 80.;

pub struct Surface(pub Entity<CanvasView>);

/// What is needed to draw one block, copied out of the board.
struct Item {
    panel: Option<super::inline::Panel>,
    id: String,
    title: Option<SharedString>,
    comments: Vec<String>,
    view: Entity<BlockView>,
    revision: u64,
    /// 0 when it appears, 1 once it is fully there.
    age: f32,
    pinned: bool,
    selected: bool,
    cell: Cell,
}

struct Painted {
    element: AnyElement,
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
    let blocks = board.canvas.blocks.iter().filter_map(|block| {
        let slot = board.slots.get(&block.id)?;
        let age = slot
            .born
            .filter(|_| animate)
            .map_or(1., |born| (born.elapsed().as_secs_f32() / FADE).min(1.));
        let panel = owner.read(cx).panel(owner.clone(), block, &slot.view, cx);
        Some(Item {
            panel,
            id: block.id.clone(),
            comments: block.comments.clone(),
            title: block.title.clone().map(SharedString::from),
            view: slot.view.clone(),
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

/// Lays a block out at its width and returns it with its height in canvas pixels.
fn measure(
    item: &Item,
    width: f32,
    zoom: f32,
    window: &mut Window,
    cx: &mut App,
) -> (AnyElement, f32) {
    let width = px(width * zoom);
    let mut element = div()
        .w(width)
        .opacity(item.age)
        .children(
            item.title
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
        .child(match &item.panel {
            Some(p) => p.element(&item.id, zoom),
            None => item.view.clone().into_any_element(),
        })
        .children(item.comments.iter().map(|note| {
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
        let id = item.id.clone();
        let key = id.clone();
        let marked = board
            .read(cx)
            .block(&id)
            .is_some_and(|b| !b.marks.is_empty());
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
            .child(
                ui::icon_button(
                    "reference",
                    "target-block",
                    "Im Chat bearbeiten · Umschalt+Alt zeichnen · Umschalt+Strg verbinden",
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
        let linked = board
            .canvas
            .blocks
            .iter()
            .any(|b| !b.connections.is_empty());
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
        let cells: Vec<_> = items.iter().map(|item| item.cell).collect();
        let mut moving = items.iter().any(|item| item.age < 1.);

        // Heights: known ones are enough to find out what is in view.
        let mut elements: Vec<Option<AnyElement>> = (0..items.len()).map(|_| None).collect();
        let mut rects = arrange(&cells, |at, width| {
            let item = &items[at];
            let known = self
                .0
                .read(cx)
                .heights
                .get(&item.id)
                .filter(|m| m.panel_height == item.panel.as_ref().map(|p| p.height))
                .filter(|known| known.revision == item.revision && known.width == width);
            if let Some(known) = known {
                known.height
            } else {
                let (element, height) = measure(item, width, zoom, window, cx);
                elements[at] = Some(element);
                height
            }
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
            moving |= view.camera.step(seconds, animate);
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

        // Draw what is in view. Its real height can differ a little at another zoom.
        let visible = self.0.read(cx).camera.visible().grow(MARGIN / zoom);
        for (at, item) in items.iter().enumerate() {
            if elements[at].is_none() && rects[at].grow(FRAME).intersects(&visible) {
                let rect = &mut rects[at];
                let (element, height) = measure(item, rect.w, zoom, window, cx);
                // Repack on the next frame with the corrected height.
                moving |= (height - rect.h).abs() > 0.5;
                rect.h = height;
                elements[at] = Some(element);
            }
        }

        // Blocks glide to a new place instead of jumping there.
        self.0.update(cx, |view, _| {
            let seconds = view
                .frame
                .map_or(0.016, |f| (now - f).as_secs_f32().min(0.05));
            let t = 1. - (-seconds * 18.).exp();
            let mut shown = std::mem::take(&mut view.shown);
            view.heights.clear();
            for (item, rect) in items.iter().zip(&mut rects) {
                if let Some(&(x, y)) = shown.get(&item.id)
                    && animate
                    && !view.held(&item.id)
                    && ((x - rect.x).abs() > 0.5 || (y - rect.y).abs() > 0.5)
                {
                    rect.x = x + (rect.x - x) * t;
                    rect.y = y + (rect.y - y) * t;
                    moving = true;
                }
                view.shown.insert(item.id.clone(), (rect.x, rect.y));
                let measured = Measured {
                    panel_height: item.panel.as_ref().map(|p| p.height),
                    revision: item.revision,
                    width: rect.w,
                    height: rect.h,
                };
                view.heights.insert(item.id.clone(), measured);
            }
            shown.clear();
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
        let view = self.0.read(cx);
        let mut order: Vec<_> = (0..items.len())
            .filter(|&i| view.slide.as_ref().is_none_or(|id| id == &items[i].id))
            .collect();
        order.sort_by_key(|&at| (view.held(&items[at].id), items[at].pinned));
        let painted: Vec<_> = order
            .iter()
            .map(|&at| (items[at].id.clone(), rects[at]))
            .collect();
        self.0.update(cx, |view, _| view.rects = painted);

        let mut editor_frames: Vec<super::inline::EditorFrame> = vec![];
        let (blocks, toolbar, grip) =
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                let mut blocks = vec![];
                for &at in &order {
                    let (item, rect) = (&items[at], &rects[at]);
                    let Some(mut element) = elements[at].take() else {
                        continue;
                    };
                    if !rect.grow(FRAME).intersects(&visible) {
                        continue;
                    }
                    let view = self.0.read(cx);
                    let rise = point(px(0.), px(10. * (1. - item.age)));
                    let origin = window.pixel_snap_point(view.origin(rect) + rise);
                    let color = if view.slide.is_some() {
                        None
                    } else if let Some((lane, _, _)) =
                        agents.iter().find(|(_, id, _)| id == &item.id)
                    {
                        Some(if *lane == 0 {
                            theme::accent()
                        } else {
                            theme::good()
                        })
                    } else if item.selected || view.board.read(cx).highlighted.contains(&item.id) {
                        Some(theme::accent())
                    } else if view.hovered.as_ref() == Some(&item.id) {
                        Some(theme::border())
                    } else {
                        None
                    };
                    let area = Bounds::new(origin, size(px(rect.w * zoom), px(rect.h * zoom)));
                    let moved = items[at].pinned || self.0.read(cx).held(&items[at].id);
                    let fill = if moved || linked {
                        theme::surface()
                    } else {
                        transparent_black()
                    };
                    // Overlapping pinned blocks must remain above earlier native children.
                    for frame in &mut editor_frames {
                        frame.exclude(area);
                    }
                    if let Some(p) = &item.panel {
                        let start = origin + point(px(0.), px(super::inline::HEADER * zoom));
                        let region =
                            Bounds::new(start, size(px(rect.w * zoom), px(p.height * zoom)));
                        editor_frames
                            .push(super::inline::EditorFrame::new(item.id.clone(), region));
                    }
                    element.prepaint_at(origin, window, cx);
                    blocks.push(Painted {
                        element,
                        area: area.dilate(px(FRAME * zoom)),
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
        let mut pointers = vec![];
        for lane in 0..2 {
            let agent = agents.iter().find(|(i, _, _)| *i == lane);
            let Some((_, id, status)) = agent else {
                self.0.update(cx, |v, _| v.cursors[lane] = None);
                continue;
            };
            let view = self.0.read(cx);
            let Some(rect) = view.rect(id) else { continue };
            if view.slide.is_some() || !rect.intersects(&visible) {
                continue;
            }
            let origin = view.origin(&rect);
            let x = (origin.x + px(rect.w * zoom - 165.))
                .min(bounds.right() - px(180.))
                .max(bounds.left());
            let y = (origin.y - px(19.)).max(bounds.top() + px(6.));
            let target = point(x, y);
            let at = self.0.update(cx, |v, _| {
                let mut pos = target;
                if animate && let Some((old, last)) = v.cursors[lane] {
                    let t = 1. - (-14. * now.duration_since(last).as_secs_f32()).exp();
                    pos = old + (target - old) * t;
                }
                v.cursors[lane] = Some((pos, now));
                pos
            });
            let tint = if lane == 0 {
                theme::accent()
            } else {
                theme::good()
            };
            let wave = if animate {
                window.request_animation_frame();
                (now.duration_since(self.0.read(cx).agent_start)
                    .as_secs_f32()
                    * 3.)
                    .sin()
            } else {
                0.
            };
            let mut cursor = div()
                .flex()
                .gap(px(2.))
                .items_start()
                .child(ui::icon("agent-pointer", 19., tint))
                .child(
                    div()
                        .mt(px(8.))
                        .max_w(px(152.))
                        .rounded(px(9.))
                        .px(px(9.))
                        .py(px(4.))
                        .bg(tint)
                        .text_color(gpui::white())
                        .text_size(px(11.))
                        .truncate()
                        .child(status.clone()),
                )
                .into_any_element();
            cursor.prepaint_as_root(
                at + point(px(3. * wave), px(wave * 2.)),
                size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
                window,
                cx,
            );
            pointers.push(cursor);
        }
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
                window.paint_quad(quad(
                    block.area,
                    Corners::all(px(10.)),
                    block.fill,
                    Edges::all(px(1.)),
                    block.border,
                    Default::default(),
                ));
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
                && e.modifiers.shift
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

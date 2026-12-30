//! Noninteractive agent tags sit in the gap between blocks. Anchor the pointer
//! to the block edge, avoiding the selection toolbar and the composer.
use super::CanvasView;
use crate::{board::WorkingAgent, composer::activity, ui};
use agentix_blocks::theme;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Entity, FontWeight, Pixels, Window, div, point,
    prelude::*, px, size,
};
use std::time::Instant;

const HEIGHT: f32 = 24.;

pub(super) fn prepare(
    view: &Entity<CanvasView>,
    agents: &[WorkingAgent],
    bounds: Bounds<Pixels>,
    now: Instant,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let mut pointers = Vec::new();
    let mut occupied: Vec<Bounds<Pixels>> = Vec::new();
    for lane in 0..crate::board::MAX_AGENTS {
        let v = view.read(cx);
        let active = agents.iter().find(|a| a.lane == lane);
        let target = active.and_then(|agent| {
            let id = agent.focus.as_ref()?;
            let rect = v.rect(id)?;
            let zoom = v.camera.zoom;
            let block = Bounds::new(v.origin(&rect), size(px(rect.w * zoom), px(rect.h * zoom)));
            if v.slide.is_some() || !bounds.intersects(&block) || v.held(id) {
                return None;
            }
            let ceiling = bounds.top() + px(2.);
            let floor = bounds.bottom() - px(v.covered.get());
            let height = px(HEIGHT + 2.);
            let above = block.top() - height;
            let below = block.bottom() + px(2.);
            let selected = v.board.read(cx).selected.last() == Some(id);
            let under = (above < ceiling || selected) && below + height <= floor;
            let y = if under { below } else { above };
            if y < ceiling || y + height > floor {
                // A large block fills the viewport. Keep the colored frame
                // and composer status instead of covering the user's text.
                return None;
            }
            let width = px(248.).min(bounds.size.width - px(12.));
            let x = (block.left() + px(5.))
                .min(bounds.right() - width - px(6.))
                .max(bounds.left() + px(6.));
            let mut slot = Bounds::new(point(x, y), size(width, px(HEIGHT)));
            for other in &occupied {
                if !other.intersects(&slot) {
                    continue;
                }
                slot.origin.x = other.right() + px(4.);
                if slot.right() > bounds.right() || slot.left() >= block.right() {
                    return None;
                }
            }
            (!occupied.iter().any(|r| r.intersects(&slot))).then_some((agent, slot, under))
        });
        // Keep all streams visible while waiting for the first block or
        // when there is no room at its edge. Stack on narrow canvases.
        let target = target.or_else(|| {
            let agent = active.filter(|a| a.parallel && v.slide.is_none())?;
            let width = px(248.).min(bounds.size.width - px(12.));
            if width < px(120.) {
                return None;
            }
            let stacked = bounds.size.width < px(520.);
            let x = if lane % 2 == 0 || stacked {
                bounds.left() + px(6.)
            } else {
                bounds.right() - width - px(6.)
            };
            let row = if stacked { lane } else { lane / 2 };
            let y = bounds.top() + px(6. + row as f32 * 30.);
            let mut slot = Bounds::new(point(x, y), size(width, px(HEIGHT)));
            while let Some(other) = occupied.iter().find(|r| r.intersects(&slot)) {
                slot.origin.y = other.bottom() + px(4.);
            }
            (slot.bottom() <= bounds.bottom() - px(v.covered.get())).then_some((agent, slot, true))
        });
        let Some((agent, slot, under)) = target else {
            if v.cursors[lane].is_some() {
                view.update(cx, |v, _| v.cursors[lane] = None);
            }
            continue;
        };
        occupied.push(slot);
        let animate = !cx.reduce_motion();
        let mut at = slot.origin;
        if animate && let Some((old, last)) = v.cursors[lane] {
            let t = 1. - (-20. * now.duration_since(last).as_secs_f32()).exp();
            let next = old + (at - old) * t;
            if (at.x - next.x).abs() + (at.y - next.y).abs() > px(0.5) {
                at = next;
                window.request_animation_frame();
            }
        }
        let phase = if animate {
            (now.duration_since(v.agent_start).as_secs_f32() * 5.).sin()
        } else {
            0.
        };
        view.update(cx, |v, _| v.cursors[lane] = Some((at, now)));
        let tint = activity::tint(agent);
        let name = if agent.parallel {
            format!("{} {}", agent.provider.name(), lane + 1)
        } else {
            agent.provider.name().to_owned()
        };
        let arrow = if under {
            "agent-pointer"
        } else {
            "agent-pointer-down"
        };
        let mut cursor = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .h(px(HEIGHT))
            .child(
                div()
                    .relative()
                    .top(px(phase * 1.5))
                    .child(ui::icon(arrow, 19., tint)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .max_w(slot.size.width - px(22.))
                    .h(px(HEIGHT))
                    .px(px(8.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(tint.opacity(0.45))
                    .bg(theme::surface())
                    .shadow(ui::shadow())
                    .text_color(theme::text())
                    .text_size(px(11.))
                    .child(ui::provider_icon(agent.provider, 13.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                    .child(div().w(px(1.)).h(px(11.)).bg(theme::border()))
                    .child(div().min_w_0().truncate().child(activity::caption(agent)))
                    .child(
                        div()
                            .size(px(5.))
                            .rounded_full()
                            .bg(tint.opacity(0.76 + 0.24 * phase)),
                    ),
            )
            .into_any_element();
        cursor.prepaint_as_root(
            window.pixel_snap_point(at),
            size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
            window,
            cx,
        );
        pointers.push(cursor);
    }
    pointers
}

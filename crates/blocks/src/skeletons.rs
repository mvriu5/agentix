//! Reserve the new block's place while its opening tag is the only reliable data.
//! Coordinates are in unzoomed canvas pixels, so the shimmer never affects layout.

use crate::{Kind, chart::pen::Pen, theme};
use gpui::{AnyElement, canvas, prelude::*, px};
use std::{sync::LazyLock, time::Instant};

fn height(kind: Kind) -> f32 {
    match kind {
        Kind::Text => 24.,
        Kind::Stats => 84.,
        Kind::Live | Kind::Iframe | Kind::Tool => 116.,
        Kind::Variants => 136.,
        Kind::Form | Kind::Widget => 210.,
        Kind::Timeline => 192.,
        Kind::Grid | Kind::Comparison | Kind::Kanban | Kind::Image | Kind::Svg => 240.,
        Kind::Mindmap | Kind::Flowchart => 260.,
        Kind::Chart => 320.,
        Kind::Simulation => 280.,
        Kind::Map => 286.,
        Kind::Calendar | Kind::Scene => 340.,
    }
}

pub(super) fn skeleton(kind: Kind, scale: f32) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            static START: LazyLock<Instant> = LazyLock::new(Instant::now);
            let width = f32::from(bounds.size.width) / scale;
            if width <= 0. {
                return;
            }
            let animate = !cx.reduce_motion();
            let phase = if animate {
                window.request_animation_frame();
                START.elapsed().as_secs_f32() * 3.6
            } else {
                0.
            };
            let mut pen = Pen {
                origin: bounds.origin,
                s: scale,
                window,
                cx,
            };
            layout(kind, width, |x, y, w, h| {
                // Offset neighbouring marks to send a soft wave across the block.
                let offset = (x + w / 2.) / width + 0.35 * y / height(kind);
                let pulse = if animate {
                    (phase - offset * 4.).cos()
                } else {
                    0.
                };
                let color = theme::faint().opacity(0.20 + 0.07 * pulse);
                let radius = 6_f32.min(w * 0.5).min(h * 0.5) * scale;
                pen.rounded(
                    (x * scale, y * scale),
                    (w * scale, h * scale),
                    [radius; 4],
                    color,
                );
            });
        },
    )
    .w_full()
    .h(px(height(kind) * scale))
    .into_any_element()
}

fn layout(kind: Kind, w: f32, mut mark: impl FnMut(f32, f32, f32, f32)) {
    match kind {
        Kind::Text => mark(0., 6., w * 0.66, 12.),
        Kind::Stats => {
            let count = (w / 156.).floor().clamp(1., 4.) as usize;
            let cell = w / count as f32;
            for i in 0..count {
                let x = cell * i as f32;
                mark(x, 6., cell * 0.55, 9.);
                mark(x, 24., cell * 0.72, 26.);
                mark(x, 61., cell * 0.32, 10.);
            }
        }
        Kind::Live | Kind::Iframe | Kind::Tool => {
            mark(0., 6., w * 0.65, 10.);
            mark(0., 32., w * 0.45, 24.);
            mark(0., 78., w * 0.22, 30.);
            mark(w * 0.25, 78., w * 0.30, 30.);
        }
        Kind::Chart => {
            for (i, h) in [92., 120., 110., 182., 165., 212., 194., 254.]
                .into_iter()
                .enumerate()
            {
                let x = (i as f32 + 0.16) * w / 8.;
                mark(x, 288. - h, w * 0.085, h);
                mark(x, 302., w * 0.06, 8.);
            }
        }
        Kind::Comparison | Kind::Grid | Kind::Calendar => {
            let (cols, rows) = if kind == Kind::Calendar {
                (7, 6)
            } else {
                (4, 5)
            };
            let step = (height(kind) - 48.) / rows as f32;
            mark(0., 0., w, 32.);
            for row in 0..rows {
                for col in 0..cols {
                    let cell = w / cols as f32;
                    let fraction = if (row + col) % 3 == 0 { 0.46 } else { 0.7 };
                    mark(
                        (col as f32 + 0.1) * cell,
                        54. + row as f32 * step,
                        cell * fraction,
                        11.,
                    );
                }
            }
        }
        Kind::Variants | Kind::Kanban => {
            let cols = if kind == Kind::Kanban { 3 } else { 2 };
            let cell = w / cols as f32;
            for col in 0..cols {
                let x = (col as f32 + 0.03) * cell;
                mark(x, 8., cell * 0.56, 12.);
                mark(x, 36., cell * 0.94, 60.);
                if kind == Kind::Kanban {
                    mark(x, 106., cell * 0.94, 60.);
                    if col == 0 {
                        mark(x, 176., cell * 0.94, 60.);
                    }
                } else {
                    mark(x, 112., cell * 0.4, 12.);
                }
            }
        }
        Kind::Form | Kind::Widget | Kind::Timeline => {
            for i in 0..3 {
                let y = i as f32 * 67.;
                if kind == Kind::Timeline {
                    mark(0., y + 6., 12., 12.);
                    mark(26., y + 6., (w - 26.) * 0.56, 12.);
                    mark(26., y + 29., (w - 26.) * 0.83, 9.);
                } else {
                    mark(0., y + 4., w * 0.29, 10.);
                    mark(0., y + 21., w, 33.);
                }
            }
        }
        Kind::Mindmap | Kind::Flowchart => {
            mark(0., 109., w * 0.33, 42.);
            mark(w * 0.33, 129., w * 0.12, 2.);
            mark(w * 0.45, 43., 2., 174.);
            for y in [22., 109., 196.] {
                mark(w * 0.45, y + 20., w * 0.12, 2.);
                mark(w * 0.57, y, w * 0.43, 42.);
            }
        }
        Kind::Image | Kind::Svg | Kind::Scene | Kind::Simulation | Kind::Map => {
            let bottom = height(kind);
            mark(0., 0., w, bottom - 40.);
            mark(0., bottom - 27., w * 0.23, 16.);
            mark(w * 0.27, bottom - 27., w * 0.12, 16.);
            mark(w * 0.9, bottom - 27., w * 0.1, 16.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BlockView, Content};
    use agentix_core::model::Block;
    use gpui::{TestAppContext, div};

    #[gpui::test]
    fn placeholder_uses_the_block_width_and_canvas_zoom(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let cx = cx.add_empty_window();
        for zoom in [0.5, 1., 2.] {
            let room = gpui::size(px(420.), px(900.));
            cx.draw(gpui::point(px(0.), px(0.)), room, |_, _| {
                div().w(px(420.)).child(
                    div()
                        .w_full()
                        .debug_selector(|| "loading".into())
                        .child(skeleton(Kind::Chart, zoom)),
                )
            });
            let actual = cx.debug_bounds("loading").unwrap().size;
            assert_eq!(actual, gpui::size(px(420.), px(320. * zoom)));
        }
    }

    #[gpui::test]
    fn incomplete_new_blocks_reserve_space_until_ready(cx: &mut TestAppContext) {
        for kind in [
            Kind::Chart,
            Kind::Grid,
            Kind::Variants,
            Kind::Scene,
            Kind::Iframe,
        ] {
            let mut block = Block {
                kind,
                streaming: true,
                body: "{".into(),
                ..Default::default()
            };
            let view = cx.new(|cx| BlockView::new(&block, Default::default(), cx));
            view.update(cx, |v, cx| {
                assert!(matches!(v.content, Content::Empty));
                assert!(v.problem.is_none());
                block.body = r#"{"x":["A"],"series":[{"name":"S","data":[1]}]}"#.into();
                v.set_block(&block, cx);
                assert!(!matches!(v.content, Content::Empty));
                block.body = "{".into();
                v.set_block(&block, cx);
                assert!(
                    !matches!(v.content, Content::Empty),
                    "retain previous content"
                );
                block.streaming = false;
                v.set_block(&block, cx);
                assert!(
                    v.problem.is_some(),
                    "invalid finished data must show an error"
                );
            });
        }
    }

    #[test]
    fn silhouettes_fit_at_narrow_and_wide_sizes() {
        for kind in [
            Kind::Text,
            Kind::Stats,
            Kind::Live,
            Kind::Chart,
            Kind::Grid,
            Kind::Calendar,
            Kind::Variants,
            Kind::Kanban,
            Kind::Form,
            Kind::Timeline,
            Kind::Flowchart,
            Kind::Scene,
            Kind::Map,
            Kind::Image,
            Kind::Simulation,
            Kind::Iframe,
        ] {
            for width in [120., 584., 1200.] {
                layout(kind, width, |x, y, w, h| {
                    assert!(x >= 0. && y >= 0. && w > 0. && h > 0.);
                    assert!(x + w <= width + 0.01 && y + h <= height(kind), "{kind:?}");
                });
            }
        }
    }
}

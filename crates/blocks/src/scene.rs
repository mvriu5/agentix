//! Native perspective scene and playback controls shared with simulations.
mod geometry;
mod raster;

use crate::{
    BlockView,
    chart::pen::{Pen, Xy},
    theme,
};
use gpui::{
    AnyElement, Context, CursorStyle, DispatchPhase, HitboxBehavior, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, canvas, div, prelude::*, px,
};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc, time::Instant};

const MAX_OBJECTS: usize = 48;

#[derive(Default)]
pub(crate) struct Playback {
    cache: Rc<RefCell<Option<geometry::Cached>>>,
    elapsed: f32,
    last: Option<Instant>,
    drag: Option<(Point<Pixels>, Xy)>,
}

impl Playback {
    pub(super) fn clock(&mut self, playing: bool, window: &mut Window) -> f32 {
        if playing {
            let now = Instant::now();
            if let Some(last) = self.last.replace(now) {
                // Don't fast-forward when scrolled off screen.
                self.elapsed += now.duration_since(last).as_secs_f32().min(0.1);
            }
            window.request_animation_frame();
        } else {
            self.last = None;
        }
        self.elapsed
    }
}

pub(super) fn number(value: &Value, default: f32, min: f32, max: f32) -> f32 {
    value
        .as_f64()
        .map(|n| n as f32)
        .unwrap_or(default)
        .clamp(min, max)
}

pub(super) fn button(
    key: &'static str,
    label: &'static str,
    scale: f32,
    cx: &mut Context<BlockView>,
    action: impl Fn(&mut BlockView, &mut Context<BlockView>) + 'static,
) -> AnyElement {
    div()
        .id(key)
        .cursor_pointer()
        .px(px(10. * scale))
        .py(px(4. * scale))
        .rounded(px(7. * scale))
        .text_size(px(13. * scale))
        .line_height(px(19. * scale))
        .text_color(theme::accent())
        .bg(theme::subtle())
        .hover(|el| el.bg(theme::accent().opacity(0.1)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |view, _, _, cx| action(view, cx)))
        .child(label)
        .into_any_element()
}

pub(super) fn transport(playing: bool, scale: f32, cx: &mut Context<BlockView>) -> AnyElement {
    div()
        .flex()
        .gap(px(5. * scale))
        .child(button(
            "play",
            if playing { "Pause" } else { "Start" },
            scale,
            cx,
            move |view, cx| {
                view.edit("/playing", json!(!playing), cx);
            },
        ))
        .child(button("reset", "Anfang", scale, cx, |view, cx| {
            view.playback.elapsed = 0.;
            view.playback.last = None;
            cx.notify();
        }))
        .into_any_element()
}

fn finish_drag(view: &mut BlockView, cx: &mut Context<BlockView>) {
    if let Some((_, (yaw, pitch))) = view.playback.drag.take() {
        view.edit("/camera", json!({"yaw":yaw,"pitch":pitch}), cx);
        cx.notify();
    }
}

pub(super) fn render(
    json: &Value,
    playback: &mut Playback,
    scale: f32,
    window: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let Some(list) = json["objects"].as_array().filter(|v| !v.is_empty()) else {
        return crate::note("Die Szene benötigt mindestens ein Objekt.", scale);
    };
    let playing = json["playing"].as_bool().unwrap_or(false);
    let time = playback.clock(playing, window);
    let fixed = (
        number(&json["camera"]["yaw"], 25., -360., 360.),
        number(&json["camera"]["pitch"], 18., -89., 89.),
    );
    let spinning = !list
        .iter()
        .take(MAX_OBJECTS)
        .any(|o| o["orbit"].as_f64().unwrap_or(0.) > 0. || o["spin"].as_f64().unwrap_or(0.) != 0.);
    let mut angles = playback.drag.map(|(_, a)| a).unwrap_or(fixed);
    if spinning {
        angles.0 += (time * 12.) % 360.;
    }
    let zoom = number(&json["zoom"], 1., 0.4, 3.);
    let objects: Vec<_> = list
        .iter()
        .take(MAX_OBJECTS)
        .enumerate()
        .map(|(i, o)| geometry::Object::parse(o, time, i == 0))
        .collect();
    let ortho = json["orthographic"].as_bool().unwrap_or(false);
    let wire = json["wireframe"].as_bool().unwrap_or(false);
    let scene = geometry::Scene {
        objects,
        angles,
        zoom,
        ortho,
        wire,
    };
    let cache = playback.cache.clone();
    let dragging = playback.drag.is_some();
    let view = cx.entity();
    let plot = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            window.set_cursor_style(
                if dragging {
                    CursorStyle::ClosedHand
                } else {
                    CursorStyle::OpenHand
                },
                &hitbox,
            );
            let targets = scene.targets(bounds.size.width.into(), bounds.size.height.into());
            window.on_mouse_event({
                let view = view.clone();
                move |e: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && e.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        cx.stop_propagation();
                        window.prevent_default();
                        view.update(cx, |v, cx| {
                            if e.click_count >= 2 {
                                let p = e.position - bounds.origin;
                                if let Some((_, label)) = targets
                                    .iter()
                                    .filter_map(|((x, y), radius, label)| {
                                        let delta = (f32::from(p.x) - x).hypot(f32::from(p.y) - y);
                                        (delta <= *radius).then_some((delta, label))
                                    })
                                    .min_by(|a, b| a.0.total_cmp(&b.0))
                                {
                                    cx.emit(crate::BlockEvent::Reference(label.clone()));
                                    return;
                                }
                            }
                            v.playback.drag = Some((e.position, fixed));
                            if playing {
                                v.edit("/playing", json!(false), cx);
                            }
                            cx.notify();
                        });
                    }
                }
            });
            if dragging {
                window.on_mouse_event({
                    let view = view.clone();
                    move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        cx.stop_propagation();
                        view.update(cx, |v, cx| {
                            if e.pressed_button != Some(MouseButton::Left) {
                                finish_drag(v, cx);
                                return;
                            }
                            if let Some((p, (yaw, pitch))) = &mut v.playback.drag {
                                let delta = e.position - *p;
                                *yaw = (*yaw + f32::from(delta.x) * 0.5 / scale) % 360.;
                                *pitch =
                                    (*pitch + f32::from(delta.y) * 0.5 / scale).clamp(-89., 89.);
                                *p = e.position;
                                cx.notify();
                            }
                        });
                    }
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                        cx.stop_propagation();
                        view.update(cx, finish_drag);
                    }
                });
            }
            let mut pen = Pen {
                origin: bounds.origin,
                s: scale,
                window,
                cx,
            };
            scene.paint(
                &mut pen,
                bounds.size.width.into(),
                bounds.size.height.into(),
                &mut cache.borrow_mut(),
            );
        },
    )
    .w_full()
    .h(px(number(&json["height"], 300., 150., 620.) * scale));
    let controls = div()
        .flex()
        .flex_wrap()
        .gap(px(8. * scale))
        .items_center()
        .child(transport(playing, scale, cx))
        .child(button("out", "−", scale, cx, move |view, cx| {
            view.edit("/zoom", json!((zoom / 1.2).max(0.4)), cx)
        }))
        .child(button("in", "+", scale, cx, move |view, cx| {
            view.edit("/zoom", json!((zoom * 1.2).min(3.)), cx)
        }))
        .child(button("fit", "Einpassen", scale, cx, |v, cx| {
            v.edit("/zoom", json!(1.), cx)
        }))
        .child(button(
            "view",
            match fixed {
                (0., 0.) => "Von oben",
                (0., 89.) => "Schräg",
                _ => "Frontal",
            },
            scale,
            cx,
            move |v, cx| {
                let (yaw, pitch) = match fixed {
                    (0., 0.) => (0, 89),
                    (0., 89.) => (25, 18),
                    _ => (0, 0),
                };
                if spinning {
                    v.playback.elapsed = 0.;
                    v.playback.last = None;
                    if playing {
                        v.edit("/playing", json!(false), cx);
                    }
                }
                v.edit("/camera", json!({"yaw":yaw,"pitch":pitch}), cx);
                cx.notify();
            },
        ))
        .child(button(
            "projection",
            if ortho { "Perspektive" } else { "Parallel" },
            scale,
            cx,
            move |v, cx| v.edit("/orthographic", json!(!ortho), cx),
        ))
        .child(button(
            "mesh",
            if wire { "Glatt" } else { "Gitternetz" },
            scale,
            cx,
            move |v, cx| v.edit("/wireframe", json!(!wire), cx),
        ))
        .child(crate::note("Ziehen zum Drehen", scale));
    div()
        .flex()
        .flex_col()
        .w_full()
        .gap(px(12. * scale))
        .child(div().overflow_hidden().w_full().child(plot))
        .child(controls)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentix_core::model::{Block, Kind};
    use gpui::{Modifiers, TestAppContext, point, size};

    #[gpui::test]
    fn drag_commits_perspective_and_play_can_start(cx: &mut TestAppContext) {
        let block = Block {
            kind: Kind::Scene,
            body: json!({"objects":[{"shape":"cube"}]}).to_string(),
            ..Default::default()
        };
        let (view, cx) = cx.add_window_view(|_, cx| BlockView::new(&block, Default::default(), cx));
        cx.simulate_resize(size(px(600.), px(450.)));
        cx.run_until_parked();
        let from = point(px(150.), px(140.));
        let to = point(px(200.), px(170.));
        cx.simulate_mouse_move(from, None, Modifiers::none());
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        cx.simulate_click(point(px(22.), px(324.)), Modifiers::none());
        let edited = view.read_with(cx, |v, _| serde_json::from_str::<Value>(&v.raw).unwrap());
        assert_eq!(edited["camera"]["yaw"], 50.);
        assert_eq!(edited["camera"]["pitch"], 33.);
        assert_eq!(edited["playing"], true);
    }
}

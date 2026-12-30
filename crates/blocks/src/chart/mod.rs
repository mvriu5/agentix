//! Charts: `spec` reads the JSON, `frame` turns it into numbers at one moment,
//! `paint` draws them. This file holds the state in between: animation, hover, sliders.

mod frame;
mod paint;
pub mod pen;
mod spec;

use crate::{
    BlockEvent, BlockView, Content,
    number::{amount, decimals, fixed, value},
    theme,
};
use frame::Frame;
use gpui::{
    AnyElement, Context, CursorStyle, DispatchPhase, Entity, FontWeight, HitboxBehavior,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, SharedString, Window, canvas, div,
    prelude::*, px, rgb,
};
use paint::Scene;
use pen::{Pen, tabular};
use serde_json::Value;
pub use spec::Chart;
use spec::{Kind, Param};
use std::{
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant},
};

/// While something is dragged across a chart, it shows no tooltip.
static BUTTON_DOWN: AtomicBool = AtomicBool::new(false);

const GROW: Duration = Duration::from_millis(350);

pub struct ChartView {
    chart: Rc<Chart>,
    /// Current slider positions, in the order of `chart.params`.
    values: Vec<f64>,
    target: Frame,
    ticks: crate::number::Ticks,
    from: Option<Frame>,
    opening: bool,
    /// Set by the first paint, so that a chart grows when it is seen, not when it was read.
    started: Option<Instant>,
    sliding: Option<usize>,
}

impl ChartView {
    /// Continues from what `before` currently shows.
    pub fn new(chart: Chart, before: Option<&ChartView>) -> Self {
        let values: Vec<f64> = chart.params.iter().map(|p| p.value).collect();
        let (target, ticks) = Frame::of(&chart, &values, None);
        let shown = before.map(|b| (b.chart.clone(), b.frame()));
        let opening = before.is_none_or(|b| b.chart.kind != chart.kind);
        let from = target.start(&chart, shown.as_ref().map(|(c, f)| (&**c, f)));
        Self {
            chart: Rc::new(chart),
            values,
            target,
            ticks,
            from: Some(from),
            opening,
            started: None,
            sliding: None,
        }
    }

    fn frame(&self) -> Frame {
        let Some(from) = &self.from else {
            return self.target.clone();
        };
        let elapsed = self.started.map_or(Duration::ZERO, |s| s.elapsed());
        let t = (elapsed.as_secs_f64() / GROW.as_secs_f64()).min(1.);
        Frame::mix(from, &self.target, 1. - (1. - t).powi(3))
    }

    fn slide(&mut self, index: usize, share: f32) {
        let Some(param) = self.chart.params.get(index) else {
            return;
        };
        let raw = param.min + f64::from(share.clamp(0., 1.)) * (param.max - param.min);
        let value = snap(param, raw);
        if self.values[index] == value {
            return;
        }
        self.values[index] = value;
        let keep = Some(self.target.y);
        (self.target, self.ticks) = Frame::of(&self.chart, &self.values, keep);
        self.from = None;
    }

    pub fn render(&mut self, scale: f32, window: &mut Window, cx: &mut Context<BlockView>) -> AnyElement {
        if self.from.is_some() {
            let started = *self.started.get_or_insert_with(Instant::now);
            if started.elapsed() >= GROW {
                self.from = None;
            } else {
                window.request_animation_frame();
            }
        }
        let chart = &self.chart;
        let s = move |v: f32| px(v * scale);
        let plot = self.plot(scale, cx);
        if chart.kind.round() {
            let size = chart.height.unwrap_or(260.).min(480.);
            return div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(s(40.))
                .gap_y(s(16.))
                .child(div().flex_none().w(s(size)).h(s(size)).max_w_full().child(plot))
                .child(slice_table(chart, scale))
                .into_any_element();
        }
        let small = move |text: String| {
            div()
                .text_size(s(12.))
                .line_height(s(16.))
                .text_color(theme::muted())
                .child(text)
        };
        let long_unit = match paint::short_unit(chart) {
            "" if !chart.unit.is_empty() => format!("in {}", chart.unit),
            _ => String::new(),
        };
        // The value axis of horizontal bars is the lower one.
        let value_title = [chart.y_title.as_str(), &long_unit].join(" ").trim().to_owned();
        let (above, below) = if chart.horizontal && !chart.labelled() {
            (chart.x_title.clone(), value_title)
        } else {
            (value_title, chart.x_title.clone())
        };
        div()
            .flex()
            .flex_col()
            .w_full()
            .when(chart.series.len() > 1, |el| el.child(legend(chart, scale)))
            .when(!above.is_empty(), |el| el.child(small(above).mb(s(8.))))
            .child(div().w_full().h(s(paint::height(chart))).child(plot))
            .when(!below.is_empty(), |el| {
                el.child(small(below).mt(s(4.)).w_full().text_center())
            })
            .when(!chart.params.is_empty(), |el| el.child(self.sliders(scale, cx)))
            .into_any_element()
    }

    fn plot(&self, scale: f32, cx: &mut Context<BlockView>) -> impl IntoElement + use<> {
        let scene = Scene {
            chart: self.chart.clone(),
            frame: self.frame(),
            rest: self.target.clone(),
            ticks: self.ticks,
            params: self.values.clone(),
            opening: self.opening && self.from.is_some(),
        };
        let view = cx.entity_id();
        let entity = cx.entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                let hovered = hitbox.is_hovered(window) && !BUTTON_DOWN.load(Relaxed);
                let mouse = hovered.then(|| {
                    let at = window.mouse_position() - bounds.origin;
                    (f32::from(at.x), f32::from(at.y))
                });
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    BUTTON_DOWN.store(event.pressed_button.is_some(), Relaxed);
                    // `hovered` is what this frame shows, so leaving repaints once more.
                    if phase == DispatchPhase::Bubble
                        && (hovered || hitbox.is_hovered(window))
                        && event.pressed_button.is_none()
                    {
                        cx.notify(view);
                    }
                });
                let mut pen = Pen { origin: bounds.origin, s: scale, window, cx };
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                if let Some(label) = paint::paint(&scene, w, h, mouse, &mut pen) {
                    window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble
                            && e.button == MouseButton::Left
                            && bounds.contains(&e.position)
                        {
                            entity.update(cx, |v, cx| {
                                v.edit("/selected", label.clone().into(), cx);
                                if e.click_count >= 2 {
                                    cx.emit(BlockEvent::Reference(label.to_string()));
                                }
                            });
                        }
                    });
                }
            },
        )
        .size_full()
    }

    fn sliders(&self, scale: f32, cx: &mut Context<BlockView>) -> impl IntoElement + use<> {
        let s = move |v: f32| px(v * scale);
        let rows = self.chart.params.iter().zip(&self.values).enumerate().map(|(i, (param, now))| {
            let share = ((now - param.min) / (param.max - param.min)) as f32;
            let active = self.sliding == Some(i);
            div()
                .flex_1()
                .min_w(s(220.))
                .max_w(s(420.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(s(12.))
                        .text_size(s(13.))
                        .line_height(s(18.))
                        .child(div().min_w_0().truncate().text_color(theme::muted()).child(param.label.clone()))
                        .child(
                            div()
                                .flex_none()
                                .font_features(tabular())
                                .font_weight(FontWeight::MEDIUM)
                                .child(slider_value(param, *now)),
                        ),
                )
                .child(slider(i, share, active, scale, cx.entity()))
        });
        div()
            .flex()
            .flex_wrap()
            .gap_x(s(32.))
            .gap_y(s(8.))
            .pt(s(16.))
            .children(rows.collect::<Vec<_>>())
    }
}

/// The closest step, without the digits floating point adds.
fn snap(param: &Param, raw: f64) -> f64 {
    let steps = ((raw - param.min) / param.step).round();
    let value = (param.min + steps * param.step).clamp(param.min, param.max);
    let round = 10f64.powi(decimals(param.step).max(decimals(param.min)) as i32);
    (value * round).round() / round
}

fn slider_value(param: &Param, now: f64) -> String {
    let digits = decimals(param.step).max(decimals(param.min));
    if digits > 6 { value(now) } else { fixed(now, digits) }
}

fn slider(index: usize, share: f32, active: bool, scale: f32, view: Entity<BlockView>) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
            let radius = 8. * scale;
            let (left, width) = (
                f32::from(bounds.left()) + radius,
                (f32::from(bounds.size.width) - 2. * radius).max(1.),
            );
            let share_at = move |x: gpui::Pixels| (f32::from(x) - left) / width;

            window.on_mouse_event({
                let (view, hitbox) = (view.clone(), hitbox.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        // The app would start dragging the block or move the focus.
                        cx.stop_propagation();
                        window.prevent_default();
                        BUTTON_DOWN.store(true, Relaxed);
                        view.update(cx, |view, cx| view.slide(index, share_at(event.position.x), cx));
                    }
                }
            });
            if active {
                // In the capture phase, so that nothing else under the mouse reacts.
                window.on_mouse_event({
                    let view = view.clone();
                    move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        cx.stop_propagation();
                        view.update(cx, |view, cx| match event.pressed_button {
                            Some(MouseButton::Left) => view.slide(index, share_at(event.position.x), cx),
                            // The button was released outside of the window.
                            _ => view.slid(cx),
                        });
                    }
                });
                window.on_mouse_event({
                    let view = view.clone();
                    move |event: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                            cx.stop_propagation();
                            BUTTON_DOWN.store(false, Relaxed);
                            view.update(cx, |view, cx| view.slid(cx));
                        }
                    }
                });
            }

            let height = f32::from(bounds.size.height);
            let mut pen = Pen { origin: bounds.origin, s: scale, window, cx };
            let (cy, track) = (height / 2., 4. * scale);
            let x = radius + share.clamp(0., 1.) * width;
            let end = [track / 2.; 4];
            pen.rounded((radius, cy - track / 2.), (width, track), end, theme::border());
            pen.rounded((radius, cy - track / 2.), (x - radius, track), end, theme::accent());
            if active {
                pen.dot((x, cy), radius * 1.5, 0., theme::accent().opacity(0.12));
            }
            pen.dot((x, cy), radius * 0.875, 0., theme::accent());
            pen.dot((x, cy), radius * 0.875 - 2. * scale, 0., theme::surface());
        },
    )
    .w_full()
    .h(px(24. * scale))
}

impl BlockView {
    fn slide(&mut self, index: usize, share: f32, cx: &mut Context<Self>) {
        if let Content::Chart(view) = &mut self.content {
            if view.sliding != Some(index) && self.raw.contains("\"$") {
                let Some(param) = view.chart.params.get(index) else { return };
                let Ok(raw) = serde_json::from_str::<Value>(crate::unfenced(&self.raw)) else {
                    return;
                };
                let spec = &raw["params"][&param.name];
                if crate::bound(&raw["params"]) || crate::bound(spec) || crate::bound(&spec["value"]) {
                    BUTTON_DOWN.store(false, Relaxed);
                    return;
                }
            }
            let Some(&before) = view.values.get(index) else { return };
            view.sliding = Some(index);
            view.slide(index, share);
            cx.notify();
            if before != view.values[index] {
                self.publish_param(index, cx);
            }
        }
    }

    fn slid(&mut self, cx: &mut Context<Self>) {
        BUTTON_DOWN.store(false, Relaxed);
        if let Content::Chart(view) = &mut self.content {
            view.sliding = None;
            cx.notify();
        }
    }

    /// Dependent blocks update during a drag, not just on mouse-up.
    fn publish_param(&mut self, index: usize, cx: &mut Context<Self>) {
        let Content::Chart(view) = &mut self.content else {
            return;
        };
        let name = &view.chart.params[index].name;
        if let Some(body) = with_param(&self.raw, name, view.values[index])
            && body != self.raw
        {
            // Keep formulas in the persisted version of a linked chart.
            if let Some(resolved) = with_param(&self.body, name, view.values[index]) {
                self.body = resolved;
            }
            self.raw = body.clone();
            cx.emit(BlockEvent::Edited(body));
        }
    }
}

fn with_param(body: &str, name: &str, value: f64) -> Option<String> {
    let mut json: Value = serde_json::from_str(crate::unfenced(body)).ok()?;
    let param = json.get_mut("params")?.get_mut(name)?;
    let number = if value.fract() == 0. && value.abs() < 1e15 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    };
    match param {
        Value::Object(param) => drop(param.insert("value".into(), number)),
        plain => *plain = number,
    }
    Some(json.to_string())
}

fn legend(chart: &Chart, scale: f32) -> impl IntoElement + use<> {
    let s = move |v: f32| px(v * scale);
    let items: Vec<_> = chart
        .series
        .iter()
        .map(|one| {
            let key = div().flex_none().bg(rgb(one.color.resolve()));
            let key = match one.kind {
                Kind::Line => key.w(s(14.)).h(s(3.)).rounded(s(1.5)),
                Kind::Scatter => key.size(s(9.)).rounded(s(4.5)),
                _ => key.size(s(10.)).rounded(s(3.)),
            };
            div()
                .flex()
                .items_center()
                .min_w_0()
                .gap(s(7.))
                .child(key)
                .child(div().min_w_0().truncate().child(SharedString::from(one.name.clone())))
        })
        .collect();
    div()
        .flex()
        .flex_wrap()
        .gap_x(s(18.))
        .gap_y(s(4.))
        .mb(s(12.))
        .text_size(s(13.))
        .line_height(s(18.))
        .text_color(theme::muted())
        .children(items)
}

/// Names, values and shares next to a pie, so nothing depends on telling colours apart.
fn slice_table(chart: &Chart, scale: f32) -> impl IntoElement + use<> {
    let s = move |v: f32| px(v * scale);
    let names = chart.cats.iter().flatten();
    let values = chart.series[0].points.iter().filter_map(|p| p.1);
    let rows: Vec<_> = names
        .zip(values)
        .zip(&chart.slices)
        .map(|((name, value), color)| {
            let share = paint::share(chart, value);
            div()
                .flex()
                .items_center()
                .gap(s(10.))
                .py(s(5.))
                .child(div().flex_none().size(s(10.)).rounded(s(3.)).bg(rgb(color.resolve())))
                .child(div().flex_1().min_w_0().truncate().child(SharedString::from(name.clone())))
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::MEDIUM)
                        .child(amount(value, &chart.unit)),
                )
                .when(!share.is_empty(), |el| {
                    el.child(div().flex_none().w(s(56.)).text_right().text_color(theme::muted()).child(share))
                })
        })
        .collect();
    div()
        .flex_1()
        .min_w(s(200.))
        .max_w(s(380.))
        .text_size(s(14.))
        .line_height(s(20.))
        .font_features(tabular())
        .children(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slider_only_changes_its_value() {
        let body = r#"{"params":{"a":{"value":1,"min":0,"max":5},"b":2},"series":[{"formula":"a*x"}]}"#;
        let json = |s: &str| serde_json::from_str::<Value>(s).unwrap();
        let mut expected = json(body);
        expected["params"]["a"]["value"] = 1.5.into();
        assert_eq!(json(&with_param(body, "a", 1.5).unwrap()), expected);
        let changed = json(&with_param(body, "b", 3.).unwrap());
        assert_eq!(changed["params"]["b"], 3);
        assert!(with_param(body, "c", 1.).is_none());
    }

    #[test]
    fn sliders_snap_to_clean_steps() {
        let source = r#"{"params":{"a":{"value":1,"min":0.05,"max":1,"step":0.1}},"series":[{"formula":"a*x"}]}"#;
        let chart = Chart::parse(&serde_json::from_str(source).unwrap(), source).unwrap();
        assert_eq!(snap(&chart.params[0], 0.349), 0.35);
        assert_eq!(snap(&chart.params[0], 7.), 1.);
    }
}

//! A small declarative UI interpreter. A button can only write one scalar in
//! this widget's state. Layout, arithmetic and drawing have finite budgets.

mod drawing;

use crate::{
    BlockEvent, BlockView, chart::pen::Pen, escape_pointer, expr::Expr, note, number, theme,
};
use gpui::{
    AnyElement, Context, FontWeight, MouseButton, Window, canvas, div, prelude::*, px, relative,
};
use serde_json::Value;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Clock {
    seconds: f32,
    last: Option<Instant>,
}

impl Clock {
    fn advance(&mut self, now: Instant, duration: f32) {
        self.seconds = self.seconds.min(duration);
        if let Some(last) = self.last {
            // A scrolled-away widget is not painted. Don't advance its time
            // for the whole interval when it becomes visible again.
            let dt = now.duration_since(last).as_secs_f32();
            if dt < 0.25 {
                self.seconds = (self.seconds + dt).min(duration);
            }
            self.last = (self.seconds < duration).then_some(now);
        }
    }
}

const MAX_NODES: usize = 96;
const MAX_DEPTH: usize = 8;
const MAX_FIELDS: usize = 64;
const MAX_TEXT: usize = 512;

fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.chars().take(MAX_TEXT).collect(),
        Value::Number(n) => number::value(n.as_f64().unwrap_or_default()),
        Value::Bool(true) => "Ja".into(),
        Value::Bool(false) => "Nein".into(),
        _ => String::new(),
    }
}

fn formula(source: &str, state: &Value) -> Option<f64> {
    let (keys, values): (Vec<_>, Vec<_>) = state
        .as_object()
        .into_iter()
        .flatten()
        .take(MAX_FIELDS)
        .filter_map(|(name, value)| {
            let n = value
                .as_f64()
                .or_else(|| value.as_bool().map(u8::from).map(f64::from))?;
            Some((name.as_str(), n))
        })
        .unzip();
    let result = Expr::parse(source, &keys).ok()?.eval(f64::NAN, &values);
    result.is_finite().then_some(result)
}

fn output(spec: &Value, state: &Value) -> Option<Value> {
    if let Some(expr) = spec["expr"].as_str() {
        return formula(expr, state).map(Value::from);
    }
    let value = spec
        .get("value")
        .or_else(|| state.get(spec["bind"].as_str()?))?;
    match value {
        Value::String(s) if s.len() > MAX_TEXT => None,
        Value::String(_) | Value::Number(_) | Value::Bool(_) => Some(value.clone()),
        _ => None,
    }
}

/// Calculator input stays a string until "=" produces a numeric value that
/// another block can consume. A digit then starts the next calculation.
fn keypress(current: &Value, key: &str) -> Value {
    let mut entry = match current {
        Value::Number(n) => n.to_string(),
        Value::String(s) if s.len() <= MAX_TEXT && s != "Fehler" => s.clone(),
        _ => String::new(),
    };
    match key {
        "C" => entry.clear(),
        "⌫" => {
            entry.pop();
        }
        "=" if !entry.is_empty() => {
            return formula(&entry, &Value::Null)
                .map(Value::from)
                .unwrap_or_else(|| Value::from("Fehler"));
        }
        "=" => {}
        _ => {
            if current.is_number() && key.chars().all(|c| c.is_ascii_digit() || c == '.') {
                entry.clear();
            }
            if entry.len() + key.len() <= MAX_TEXT {
                entry.push_str(key);
            }
        }
    }
    Value::String(entry)
}

/// A finite number of controls and primitives can be built each frame.
struct Builder<'a> {
    scale: f32,
    state: &'a Value,
    seconds: f32,
    running: bool,
    remaining: usize,
    controls: usize,
}

impl Builder<'_> {
    fn button(
        &mut self,
        label: String,
        primary: bool,
        bind: &str,
        next: Option<Value>,
        cx: &mut Context<BlockView>,
    ) -> AnyElement {
        let s = |n: f32| px(self.scale * n);
        self.controls += 1;
        let button = div()
            .id(("widget-button", self.controls))
            .flex()
            .w_full()
            .min_w_0()
            .items_center()
            .justify_center()
            .rounded(s(7.))
            .px(s(6.))
            .h(s(34.))
            .text_size(s(13.))
            .font_weight(FontWeight::MEDIUM)
            .bg(if primary {
                theme::accent()
            } else {
                theme::subtle()
            })
            .text_color(if primary {
                theme::surface()
            } else {
                theme::text()
            })
            .child(div().truncate().child(label));
        let Some(next) = next.filter(|_| !bind.is_empty() && bind.len() <= 64) else {
            return button.opacity(0.5).into_any_element();
        };
        let target = format!("/state/{}", escape_pointer(bind));
        button
            .cursor_pointer()
            .hover(move |el| {
                if primary {
                    el.opacity(0.85)
                } else {
                    el.bg(theme::border())
                }
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |view, _, _, cx| view.edit(&target, next.clone(), cx)))
            .into_any_element()
    }

    fn keypad(&mut self, bind: &str, cx: &mut Context<BlockView>) -> AnyElement {
        let scale = self.scale;
        let current = &self.state[bind];
        let display = match current {
            Value::String(s) if !s.is_empty() => s.chars().take(MAX_TEXT).collect(),
            Value::Number(n) => n.to_string(),
            _ => "0".into(),
        };
        let mut keys = div().flex().flex_col().gap(px(5. * scale)).child(
            div()
                .text_right()
                .truncate()
                .font_family(theme::MONO)
                .text_size(px(23. * scale))
                .line_height(px(38. * scale))
                .child(display),
        );
        for row in [
            ["C", "(", ")", "⌫"],
            ["7", "8", "9", "÷"],
            ["4", "5", "6", "×"],
            ["1", "2", "3", "−"],
            ["0", ".", "=", "+"],
        ] {
            let mut line = div().flex().gap(px(5. * scale));
            for key in row {
                let value = keypress(current, key);
                let button = self.button(key.into(), key == "=", bind, Some(value), cx);
                line = line.child(div().flex_1().min_w_0().child(button));
            }
            keys = keys.child(line);
        }
        keys.into_any_element()
    }

    fn node(
        &mut self,
        node: &Value,
        depth: usize,
        cx: &mut Context<BlockView>,
    ) -> Result<AnyElement, &'static str> {
        let scale = self.scale;
        let s = |n: f32| px(n * scale);
        let kind = node["type"].as_str().unwrap_or("column");
        let cost = if kind == "keypad" { 21 } else { 1 };
        if self.remaining < cost || depth > MAX_DEPTH {
            return Err("Dieses Widget ist zu komplex.");
        }
        self.remaining -= cost;
        let bind = node["bind"].as_str().unwrap_or("");
        let label = text(&node["label"]);
        Ok(match kind {
            "row" | "column" | "card" => {
                let row = kind == "row";
                let mut group = div()
                    .flex()
                    .w_full()
                    .gap(s(10.))
                    .when(row, |el| el.flex_wrap().items_center())
                    .when(!row, |el| el.flex_col())
                    .when(kind == "card", |el| {
                        el.rounded(s(9.))
                            .p(s(12.))
                            .border_1()
                            .border_color(theme::border())
                    });
                let children = node["children"]
                    .as_array()
                    .ok_or("Das Layout enthält keine Elemente.")?;
                for child in children {
                    let element = self.node(child, depth + 1, cx)?;
                    group = if row {
                        group.child(div().flex_1().min_w(s(72.)).child(element))
                    } else {
                        group.child(element)
                    };
                }
                group.into_any_element()
            }
            "text" | "metric" => {
                let value = output(node, self.state)
                    .map(|v| text(&v))
                    .unwrap_or_else(|| "—".into());
                let content = format!(
                    "{}{}{}",
                    text(&node["prefix"]),
                    value,
                    text(&node["suffix"])
                );
                div()
                    .when(!label.is_empty(), |el| el.child(note(&label, scale)))
                    .child(
                        div()
                            .when(kind == "metric", |el| {
                                el.text_size(s(26.))
                                    .line_height(s(34.))
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .child(content),
                    )
                    .into_any_element()
            }
            "button" => self.button(
                label,
                node["primary"] == true,
                bind,
                output(node, self.state),
                cx,
            ),
            "toggle" => {
                let checked = self.state[bind].as_bool().unwrap_or(false);
                let mark = if checked { "✓" } else { "○" };
                self.button(
                    format!("{mark}  {label}"),
                    checked,
                    bind,
                    Some(Value::Bool(!checked)),
                    cx,
                )
            }
            "keypad" => self.keypad(if bind.is_empty() { "result" } else { bind }, cx),
            "progress" => {
                let amount = output(node, self.state)
                    .and_then(|v| v.as_f64())
                    .unwrap_or_default();
                let max = node["max"].as_f64().filter(|v| *v > 0.).unwrap_or(100.);
                let fraction = (amount / max).clamp(0., 1.) as f32;
                div()
                    .when(!label.is_empty(), |el| el.child(note(&label, scale)))
                    .child(
                        div()
                            .w_full()
                            .h(s(6.))
                            .bg(theme::subtle())
                            .rounded(s(3.))
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(fraction))
                                    .rounded(s(3.))
                                    .bg(theme::accent()),
                            ),
                    )
                    .into_any_element()
            }
            "divider" => div().h(s(1.)).bg(theme::border()).into_any_element(),
            "canvas" => {
                let shapes = node["shapes"]
                    .as_array()
                    .ok_or("Das Bild benötigt Formen.")?;
                if shapes.len() > self.remaining {
                    return Err("Zu viele Formen im Widget.");
                }
                self.remaining -= shapes.len();
                drawing::render(shapes, self.state, scale, self.seconds, self.running)?
            }
            "sparkline" => {
                let data = node.get("values").unwrap_or(&self.state[bind]);
                let values = data
                    .as_array()
                    .ok_or("Die Kurve benötigt eine Liste von Zahlen.")?;
                sparkline(values, scale)
            }
            _ => return Err("Dieses Widget-Element wird nicht unterstützt."),
        })
    }
}

fn sparkline(series: &[Value], scale: f32) -> AnyElement {
    let values: Vec<_> = series
        .iter()
        .take(256)
        .filter_map(Value::as_f64)
        .map(|v| v.clamp(-1e100, 1e100))
        .collect();
    let min = values.iter().copied().fold(f64::INFINITY, f64::min);
    let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let mut pen = Pen {
                origin: bounds.origin,
                s: scale,
                window,
                cx,
            };
            let w = (f32::from(bounds.size.width) - 6. * scale).max(0.);
            let h = f32::from(bounds.size.height) - 6. * scale;
            let points: Vec<_> = values
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let share = if max > min {
                        (max - *v) / (max - min)
                    } else {
                        0.5
                    };
                    let x = w * i as f32 / (values.len() - 1).max(1) as f32;
                    (3. * scale + x, 3. * scale + h * share as f32)
                })
                .collect();
            if points.len() > 1 {
                pen.line(&points, 2. * scale, theme::accent());
            }
            if let Some(&end) = points.last() {
                pen.dot(end, 3. * scale, 0., theme::accent());
            }
        },
    )
    .w_full()
    .h(px(66. * scale))
    .into_any_element()
}

pub(super) fn render(
    json: &Value,
    raw: &str,
    show_source: bool,
    clock: &mut Clock,
    scale: f32,
    _: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let s = |n: f32| px(n * scale);
    let duration = json["duration"].as_f64().unwrap_or_default().clamp(0., 60.) as f32;
    if show_source || duration == 0. {
        clock.last = None;
    }
    clock.advance(Instant::now(), duration);
    let running = clock.last.is_some();
    let controls = div()
        .flex()
        .gap(s(6.))
        .when(!show_source && duration > 0., |bar| {
            let label = if running { "Pause" } else { "Start" };
            bar.child(crate::scene::button(
                "widget-play",
                label,
                scale,
                cx,
                move |view, cx| {
                    let clock = &mut view.widget_clock;
                    if clock.seconds >= duration {
                        clock.seconds = 0.;
                    }
                    clock.last = (!running).then(Instant::now);
                    cx.notify();
                },
            ))
            .child(crate::scene::button(
                "widget-reset",
                "Anfang",
                scale,
                cx,
                |view, cx| {
                    view.widget_clock = Clock::default();
                    cx.notify();
                },
            ))
        });
    let switch = div()
        .id("widget-source")
        .cursor_pointer()
        .text_color(theme::muted())
        .text_size(s(12.))
        .line_height(s(20.))
        .px(s(7.))
        .rounded(s(6.))
        .hover(|el| el.bg(theme::subtle()).text_color(theme::text()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|view, _, _, cx| {
            view.widget_source = !view.widget_source;
            cx.emit(BlockEvent::Resized);
            cx.notify();
        }))
        .child(if show_source {
            "Vorschau"
        } else {
            "‹/› Quelltext"
        });
    let content = if show_source {
        let source = if raw.len() > 16_384 {
            format!("{}\n…", raw.chars().take(4096).collect::<String>())
        } else {
            serde_json::from_str::<Value>(raw)
                .ok()
                .and_then(|v| serde_json::to_string_pretty(&v).ok())
                .unwrap_or_else(|| raw.to_owned())
        };
        div()
            .font_family(theme::MONO)
            .text_size(s(12.))
            .line_height(s(18.))
            .overflow_hidden()
            .child(source)
            .into_any_element()
    } else {
        let mut builder = Builder {
            scale,
            state: &json["state"],
            seconds: clock.seconds,
            running,
            remaining: MAX_NODES,
            controls: 0,
        };
        builder
            .node(&json["ui"], 0, cx)
            .unwrap_or_else(|msg| note(msg, scale))
    };
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(s(8.))
        .border_1()
        .border_color(theme::border())
        .rounded(s(10.))
        .p(s(14.))
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(controls)
                .child(switch),
        )
        .child(content)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn clock_bounds_runtime_and_ignores_time_offscreen() {
        use std::time::Duration;
        let start = Instant::now();
        let mut clock = Clock {
            seconds: 0.,
            last: Some(start),
        };
        clock.advance(start + Duration::from_secs(3), 0.05);
        assert_eq!(clock.seconds, 0.);
        clock.advance(start + Duration::from_millis(3100), 0.05);
        assert_eq!(clock.seconds, 0.05);
        assert!(clock.last.is_none());
    }

    #[gpui::test]
    fn animation_is_user_started_and_can_be_paused(cx: &mut gpui::TestAppContext) {
        use agentix_core::model::{Block, Kind};
        use gpui::{Modifiers, point, size};
        let block = Block {
            kind: Kind::Widget,
            body: json!({
                "duration":5,
                "ui":{"type":"canvas","shapes":[{"type":"dot","x":"10+t*12","y":50}]}
            })
            .to_string(),
            ..Default::default()
        };
        let (view, cx) = cx.add_window_view(|_, cx| BlockView::new(&block, Default::default(), cx));
        cx.simulate_resize(size(px(400.), px(300.)));
        cx.run_until_parked();
        let play = point(px(34.), px(24.));
        assert!(view.read_with(cx, |v, _| v.widget_clock.last.is_none()));
        cx.simulate_click(play, Modifiers::none());
        assert!(view.read_with(cx, |v, _| v.widget_clock.last.is_some()));
        cx.simulate_click(play, Modifiers::none());
        assert!(view.read_with(cx, |v, _| v.widget_clock.last.is_none()));
    }

    #[gpui::test]
    fn preview_writes_only_the_bound_field_and_source_is_view_local(cx: &mut gpui::TestAppContext) {
        use agentix_core::model::{Block, Kind};
        use gpui::{Modifiers, point, size};
        let block = Block {
            kind: Kind::Widget,
            body: json!({
                "state":{"qty":2},
                "ui":{"type":"button","label":"+ 1","expr":"qty+1","bind":"qty"}
            })
            .to_string(),
            ..Default::default()
        };
        let (view, cx) = cx.add_window_view(|_, cx| BlockView::new(&block, Default::default(), cx));
        cx.simulate_resize(size(px(400.), px(300.)));
        cx.run_until_parked();
        cx.simulate_click(point(px(200.), px(59.)), Modifiers::none());
        let source = view.read_with(cx, |v, _| v.raw.clone());
        let data = serde_json::from_str::<Value>(&source).unwrap();
        assert_eq!(data["state"]["qty"], 3.);
        assert_eq!(data["ui"]["expr"], "qty+1");
        cx.simulate_click(point(px(360.), px(23.)), Modifiers::none());
        view.read_with(cx, |v, _| {
            assert!(v.widget_source);
            assert_eq!(v.raw, source);
        });
    }

    #[test]
    fn state_can_drive_math_and_boolean_inputs() {
        let state = json!({"price":4, "qty":3, "extra":true});
        assert_eq!(formula("price*qty+extra", &state), Some(13.));
        assert_eq!(output(&json!({"bind":"qty"}), &state), Some(json!(3)));
        assert_eq!(
            output(&json!({"expr":"qty+1","bind":"qty"}), &state),
            Some(json!(4.))
        );
    }

    #[test]
    fn invalid_or_nonfinite_operations_cannot_write_state() {
        for source in ["1/0", "sqrt(-2)", "read('a')", "unknown", "x+2"] {
            assert!(formula(source, &Value::Null).is_none());
        }
        assert!(output(&json!({"value":{"$unknown":true}}), &Value::Null).is_none());
    }

    #[test]
    fn calculator_edits_and_reuses_numeric_results() {
        let input = |current: Value, keys: &str| {
            keys.chars()
                .fold(current, |v, c| keypress(&v, &c.to_string()))
        };
        let result = input(Value::Null, "(3+4)×5⌫2=");
        assert_eq!(result, json!(14.));
        assert_eq!(input(result.clone(), "÷2="), json!(7.));
        assert_eq!(input(result, "5="), json!(5.));
        assert_eq!(input(Value::Null, "9÷0="), "Fehler");
        assert_eq!(input(Value::Null, "9÷0=2+2="), json!(4.));
    }
}

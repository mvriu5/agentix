//! Native controls and reusable editable cells. Widget state lives in values.
pub mod editor;

use crate::{BlockView, chart::pen::Pen, escape_pointer, theme};
use gpui::{
    AnyElement, Context, CursorStyle, DispatchPhase, Div, Focusable, HitboxBehavior, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Stateful, WeakEntity, Window, canvas, div,
    prelude::*, px,
};
use serde_json::Value;

struct Binding {
    view: WeakEntity<BlockView>,
    pointer: String,
    value: Value,
    limits: Option<(f64, f64)>,
}

fn display(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Number(n) if n.is_f64() => n.as_f64().unwrap_or_default().to_string(),
        _ => value.to_string(),
    }
}

fn parse(text: &str, limits: Option<(f64, f64)>) -> Option<Value> {
    let Some((lo, hi)) = limits else {
        return Some(Value::String(text.to_owned()));
    };
    let number: f64 = text.trim().replace(',', ".").parse().ok()?;
    (number.is_finite() && (lo..=hi).contains(&number)).then(|| Value::from(number))
}

impl Binding {
    fn display(&self) -> String {
        display(&self.value)
    }

    fn publish(&mut self, text: &str, cx: &mut Context<editor::Input>) {
        let Some(value) = parse(text, self.limits) else {
            return;
        };
        if value == self.value {
            return;
        }
        self.value = value.clone();
        let _ = self
            .view
            .update(cx, |view, cx| view.edit(&self.pointer, value, cx));
    }
}

/// Numeric cells retain incomplete input locally until it parses.
pub(crate) fn input(
    pointer: String,
    value: &Value,
    placeholder: &str,
    scale: f32,
    window: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let limits = value.is_number().then_some((f64::MIN, f64::MAX));
    let binding = Binding {
        view: cx.weak_entity(),
        pointer,
        value: value.clone(),
        limits,
    };
    field_input(binding, placeholder, scale, window, cx)
}

/// Grid cells can have a declared numeric type even before their first value.
pub(crate) fn number_input(
    pointer: String,
    value: &Value,
    placeholder: &str,
    scale: f32,
    window: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let binding = Binding {
        view: cx.weak_entity(),
        pointer,
        value: value.clone(),
        limits: Some((f64::MIN, f64::MAX)),
    };
    field_input(binding, placeholder, scale, window, cx)
}

fn field_input(
    binding: Binding,
    placeholder: &str,
    scale: f32,
    window: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let document = binding.pointer == "/text";
    let key = format!("editor-{:?}-{}", cx.entity_id(), binding.pointer);
    let field = window.use_keyed_state(key, cx, |window, cx| {
        let input = editor::Input::new("", document, cx);
        cx.on_blur(&input.focus_handle(cx), window, |_, _, cx| cx.notify())
            .detach();
        input
    });
    field.update(cx, |input, _| {
        input.configure(binding, placeholder, scale, window)
    });
    let focus = field.read(cx).focus_handle(cx);
    div()
        .w_full()
        .min_w_0()
        .h(px(if document { 165. * scale } else { 32. * scale }))
        .flex()
        .items_center()
        .rounded(px(7. * scale))
        .px(px(8. * scale))
        .text_size(px(13. * scale))
        .cursor_text()
        .border_1()
        .border_color(if focus.is_focused(window) {
            theme::accent()
        } else {
            theme::border()
        })
        .bg(theme::surface())
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.focus(&focus, cx);
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(field)
        .into_any_element()
}

fn button(id: String, scale: f32) -> Stateful<Div> {
    div()
        .id(id)
        .tab_index(0)
        .cursor_pointer()
        .flex()
        .items_center()
        .min_w_0()
        .min_h(px(32. * scale))
        .px(px(10. * scale))
        .rounded(px(7. * scale))
        .border_1()
        .border_color(theme::border())
        .focus_visible(|el| el.border_color(theme::accent()))
        .hover(|el| el.bg(theme::subtle()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

fn toggle(
    pointer: String,
    label: String,
    checked: bool,
    scale: f32,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    button(pointer.clone(), scale)
        .justify_between()
        .px_0()
        .border_0()
        .gap(px(8. * scale))
        .child(div().truncate().child(label))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .p(px(2. * scale))
                .w(px(32. * scale))
                .h(px(18. * scale))
                .rounded(px(9. * scale))
                .bg(if checked {
                    theme::accent()
                } else {
                    theme::faint()
                })
                .when(checked, |el| el.justify_end())
                .child(
                    div()
                        .size(px(14. * scale))
                        .rounded(px(7. * scale))
                        .bg(theme::surface()),
                ),
        )
        .on_click(cx.listener(move |view, _, _, cx| view.edit(&pointer, Value::Bool(!checked), cx)))
        .into_any_element()
}

fn choice(option: &Value) -> (String, &Value) {
    let value = option.get("value").unwrap_or(option);
    let label = option["label"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| display(value));
    (label, value)
}

fn dropdown(
    pointer: String,
    spec: &Value,
    value: &Value,
    scale: f32,
    window: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let Some(options) = spec["options"].as_array().filter(|o| !o.is_empty()) else {
        return crate::note("Keine Optionen verfügbar.", scale);
    };
    let open = window.use_keyed_state(
        format!("menu-{:?}-{pointer}", cx.entity_id()),
        cx,
        |_, _| false,
    );
    let expanded = *open.read(cx);
    let selected = options
        .iter()
        .map(choice)
        .find(|(_, v)| *v == value)
        .map(|(label, _)| label)
        .unwrap_or_else(|| {
            spec["placeholder"]
                .as_str()
                .unwrap_or("Auswählen…")
                .to_owned()
        });
    let trigger = button(pointer.clone(), scale)
        .justify_between()
        .child(div().truncate().child(selected))
        .child(
            div()
                .text_color(theme::muted())
                .child(if expanded { "⌃" } else { "⌄" }),
        )
        .on_click(cx.listener({
            let open = open.clone();
            move |_, _, _, cx| {
                open.update(cx, |is_open, cx| {
                    *is_open = !*is_open;
                    cx.notify();
                });
                cx.emit(crate::BlockEvent::Resized);
            }
        }));
    let mut list = div()
        .flex()
        .flex_col()
        .w_full()
        .gap(px(4. * scale))
        .child(trigger);
    if expanded {
        let rows = options
            .iter()
            .take(256)
            .enumerate()
            .map(|(i, option)| {
                let (label, item) = choice(option);
                let item = item.clone();
                let pointer = pointer.clone();
                let open = open.clone();
                button(format!("{pointer}-{i}"), scale)
                    .border_0()
                    .when(item == *value, |el| {
                        el.bg(theme::subtle()).text_color(theme::accent())
                    })
                    .child(div().truncate().child(label))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        open.update(cx, |is_open, cx| {
                            *is_open = false;
                            cx.notify();
                        });
                        view.edit(&pointer, item.clone(), cx);
                        cx.emit(crate::BlockEvent::Resized);
                    }))
            })
            .collect::<Vec<_>>();
        list = list.child(
            div()
                .id(format!("options-{pointer}"))
                .flex()
                .flex_col()
                .w_full()
                .border_1()
                .border_color(theme::border())
                .rounded(px(8. * scale))
                .p(px(4. * scale))
                .max_h(px(180. * scale))
                .overflow_y_scroll()
                .children(rows),
        );
    }
    list.on_mouse_down_out(cx.listener(move |_, _, _, cx| {
        if *open.read(cx) {
            open.update(cx, |is_open, cx| {
                *is_open = false;
                cx.notify();
            });
            cx.emit(crate::BlockEvent::Resized);
        }
    }))
    .into_any_element()
}

#[derive(Clone, Copy)]
struct Range {
    min: f64,
    max: f64,
    step: f64,
}

impl Range {
    fn from_spec(spec: &Value) -> Self {
        let min = spec["min"].as_f64().unwrap_or(0.);
        let max = spec["max"].as_f64().unwrap_or(100.);
        let step = spec["step"]
            .as_f64()
            .filter(|step| *step > 0.)
            .unwrap_or(1.);
        Self {
            min: min.min(max),
            max: max.max(min),
            step,
        }
    }

    fn at(self, fraction: f64) -> f64 {
        let span = self.max - self.min;
        if !span.is_finite() || fraction <= 0. {
            return self.min;
        }
        if fraction >= 1. {
            return self.max;
        }
        let value = self.min + (fraction * span / self.step).round() * self.step;
        // Avoid exposing binary rounding artifacts in decimal controls.
        let value = if value.abs() < 1e6 && self.step >= 1e-9 {
            (value * 1e9).round() / 1e9
        } else {
            value
        };
        value.clamp(self.min, self.max)
    }
}

fn slider(
    pointer: String,
    range: Range,
    value: f64,
    scale: f32,
    window: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let held = window.use_keyed_state(
        format!("slide-{:?}-{pointer}", cx.entity_id()),
        cx,
        |_, _| false,
    );
    let view = cx.entity();
    let progress = if range.max > range.min && (range.max - range.min).is_finite() {
        ((value - range.min) / (range.max - range.min)).clamp(0., 1.) as f32
    } else {
        0.
    };
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
            let radius = 8. * scale;
            let left = f32::from(bounds.left()) + radius;
            let width = (f32::from(bounds.size.width) - 2. * radius).max(1.);
            let edit = move |x: gpui::Pixels, cx: &mut gpui::App| {
                let fraction = (f32::from(x) - left) / width;
                let value = Value::from(range.at(fraction as f64));
                view.update(cx, |view, cx| view.edit(&pointer, value, cx));
            };
            window.on_mouse_event({
                let held = held.clone();
                let edit = edit.clone();
                move |e: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && e.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        cx.stop_propagation();
                        window.prevent_default();
                        held.update(cx, |held, cx| {
                            *held = true;
                            cx.notify()
                        });
                        edit(e.position.x, cx);
                    }
                }
            });
            let active = *held.read(cx);
            window.on_mouse_event({
                let held = held.clone();
                let edit = edit.clone();
                move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && *held.read(cx) {
                        cx.stop_propagation();
                        if e.pressed_button == Some(MouseButton::Left) {
                            edit(e.position.x, cx);
                        } else {
                            held.update(cx, |held, cx| {
                                *held = false;
                                cx.notify()
                            });
                        }
                    }
                }
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture
                    && e.button == MouseButton::Left
                    && *held.read(cx)
                {
                    cx.stop_propagation();
                    held.update(cx, |held, cx| {
                        *held = false;
                        cx.notify()
                    });
                    edit(e.position.x, cx);
                }
            });
            let mut pen = Pen {
                origin: bounds.origin,
                s: scale,
                window,
                cx,
            };
            let y = 12. * scale;
            let x = radius + width * progress;
            pen.rounded(
                (radius, y - 2. * scale),
                (width, 4. * scale),
                [2. * scale; 4],
                theme::border(),
            );
            pen.rounded(
                (radius, y - 2. * scale),
                (width * progress, 4. * scale),
                [2. * scale; 4],
                theme::accent(),
            );
            if active {
                pen.dot((x, y), 11. * scale, 0., theme::accent().opacity(0.12));
            }
            pen.dot((x, y), 7. * scale, 0., theme::accent());
            pen.dot((x, y), 5. * scale, 0., theme::surface());
        },
    )
    .w_full()
    .h(px(24. * scale))
    .into_any_element()
}

pub(super) fn render(
    json: &Value,
    scale: f32,
    window: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let mut list = div()
        .flex()
        .flex_col()
        .w_full()
        .gap(px(14. * scale))
        .text_size(px(13. * scale))
        .line_height(px(19. * scale));
    let Some(fields) = json["fields"].as_array() else {
        return crate::note("Formularfelder fehlen.", scale);
    };
    let mut ids = std::collections::HashSet::new();
    for spec in fields.iter().take(128) {
        let Some(id) = spec["id"].as_str() else {
            continue;
        };
        if !ids.insert(id) || id.is_empty() {
            continue;
        }
        let pointer = format!("/values/{}", escape_pointer(id));
        let value = json["values"].get(id).unwrap_or(&spec["value"]);
        let label = spec["label"].as_str().unwrap_or(id).to_owned();
        let placeholder = spec["placeholder"].as_str().unwrap_or("");
        let mut heading = div()
            .text_color(theme::muted())
            .flex()
            .justify_between()
            .gap(px(6. * scale))
            .child(div().truncate().child(label.clone()));
        let field = match spec["type"].as_str().unwrap_or("text") {
            "number" => {
                let min = spec["min"].as_f64().unwrap_or(f64::MIN);
                let max = spec["max"].as_f64().unwrap_or(f64::MAX);
                let binding = Binding {
                    view: cx.weak_entity(),
                    pointer,
                    value: value.clone(),
                    limits: Some((min.min(max), min.max(max))),
                };
                field_input(binding, placeholder, scale, window, cx)
            }
            "slider" | "range" => {
                let range = Range::from_spec(spec);
                let current = value
                    .as_f64()
                    .unwrap_or(range.min)
                    .clamp(range.min, range.max);
                let unit = spec["unit"].as_str().unwrap_or("");
                heading = heading.child(
                    div()
                        .text_color(theme::text())
                        .child(format!("{current}{unit}")),
                );
                slider(pointer, range, current, scale, window, cx)
            }
            "select" | "dropdown" => dropdown(pointer, spec, value, scale, window, cx),
            "toggle" | "checkbox" => {
                list = list.child(toggle(
                    pointer,
                    label,
                    value.as_bool().unwrap_or(false),
                    scale,
                    cx,
                ));
                continue;
            }
            "button" => {
                let updates = if let Some(set) = spec["set"].as_object() {
                    set.clone()
                } else {
                    let target = spec["target"].as_str().unwrap_or(id);
                    serde_json::Map::from_iter([(
                        target.to_owned(),
                        spec.get("value").cloned().unwrap_or(Value::Bool(true)),
                    )])
                };
                list = list.child(
                    button(pointer, scale)
                        .justify_center()
                        .text_color(theme::accent())
                        .child(div().truncate().child(label))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            // Apply the whole preset in one update. Read raw state
                            // to preserve formulas outside the affected fields.
                            let Ok(raw) = serde_json::from_str::<Value>(crate::unfenced(&view.raw))
                            else {
                                return;
                            };
                            let mut values = raw["values"].as_object().cloned().unwrap_or_default();
                            values.extend(updates.clone());
                            view.edit("/values", Value::Object(values), cx);
                        })),
                );
                continue;
            }
            _ => input(pointer, value, placeholder, scale, window, cx),
        };
        list = list.child(
            div()
                .flex()
                .flex_col()
                .gap(px(5. * scale))
                .child(heading)
                .child(field),
        );
    }
    list.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentix_core::model::{Block, Kind};
    use gpui::{Modifiers, TestAppContext, VisualTestContext, point, size};
    use serde_json::json;

    #[test]
    fn decimal_inputs_keep_incomplete_edits_local() {
        let limits = Some((-1., 5.));
        assert_eq!(parse("1,75", limits), Some(json!(1.75)));
        assert_eq!(parse("-1", limits), Some(json!(-1.)));
        for invalid in ["", "-", ".", "NaN", "inf", "6", "5.1"] {
            assert!(parse(invalid, limits).is_none());
        }
        assert_eq!(parse("001", None), Some(json!("001")));
    }

    #[test]
    fn slider_snaps_to_steps_and_clamps_both_edges() {
        let range = Range::from_spec(&json!({"min":-0.1,"max":0.95,"step":0.1}));
        assert_eq!(range.at(-1.), -0.1);
        assert_eq!(range.at(0.39), 0.3);
        assert_eq!(range.at(1.1), 0.95);
        assert_eq!(Range::from_spec(&json!({"min":4,"max":4})).at(0.5), 4.);
    }

    fn open(
        cx: &mut TestAppContext,
        spec: Value,
    ) -> (gpui::Entity<BlockView>, &mut VisualTestContext) {
        cx.update(|cx| {
            editor::bind_keys(cx);
            cx.set_reduce_motion(true);
        });
        let block = Block {
            kind: Kind::Form,
            body: spec.to_string(),
            ..Default::default()
        };
        let (view, cx) = cx.add_window_view(|_, cx: &mut Context<BlockView>| {
            cx.subscribe(&cx.entity(), {
                let mut copy = block.clone();
                move |view, _, event, cx| {
                    if let crate::BlockEvent::Edited(body) = event {
                        copy.body = body.clone();
                        view.set_block(&copy, cx);
                    }
                }
            })
            .detach();
            BlockView::new(&block, Default::default(), cx)
        });
        cx.simulate_resize(size(px(400.), px(500.)));
        cx.run_until_parked();
        (view, cx)
    }

    #[gpui::test]
    fn typing_and_preset_buttons_update_the_raw_document(cx: &mut TestAppContext) {
        let (view, cx) = open(
            cx,
            json!({"fields":[
            {"id":"title","type":"text"},
            {"id":"clear","type":"button","set":{"title":"","enabled":true}}
        ],"values":{"title":"First","enabled":false}}),
        );
        cx.simulate_click(point(px(35.), px(40.)), Modifiers::none());
        cx.simulate_keystrokes("ctrl-a a b");
        let values = |cx: &VisualTestContext| {
            view.read_with(cx, |v, _| {
                serde_json::from_str::<Value>(&v.raw).unwrap()["values"].clone()
            })
        };
        assert_eq!(values(cx)["title"], "ab");
        cx.simulate_click(point(px(40.), px(87.)), Modifiers::none());
        assert_eq!(values(cx), json!({"title":"","enabled":true}));
    }

    #[gpui::test]
    fn numeric_typing_preserves_partial_decimals_and_enforces_bounds(cx: &mut TestAppContext) {
        let (view, cx) = open(
            cx,
            json!({"fields":[
            {"id":"rate","type":"number","min":0,"max":10}
        ],"values":{"rate":2}}),
        );
        cx.simulate_click(point(px(35.), px(40.)), Modifiers::none());
        cx.simulate_keystrokes("ctrl-a 1");
        cx.simulate_input(",");
        cx.simulate_input("5");
        let rate = |cx: &VisualTestContext| {
            view.read_with(cx, |v, _| {
                serde_json::from_str::<Value>(&v.raw).unwrap()["values"]["rate"].clone()
            })
        };
        assert_eq!(rate(cx), json!(1.5));
        cx.simulate_keystrokes("ctrl-a");
        cx.simulate_input("11");
        // The first digit was valid. Adding the second must not publish 11.
        assert_eq!(rate(cx), json!(1.0));
    }

    #[gpui::test]
    fn dropdown_toggle_and_slider_are_pointer_operable(cx: &mut TestAppContext) {
        let (view, cx) = open(
            cx,
            json!({"fields":[
            {"id":"a","type":"toggle"},
            {"id":"b","type":"slider"},
            {"id":"c","type":"select","options":["alpha",{"label":"Beta","value":2}]}
        ],"values":{"a":false,"b":0,"c":"alpha"}}),
        );
        cx.simulate_click(point(px(40.), px(15.)), Modifiers::none());
        let start = point(px(100.), px(82.));
        let end = point(px(200.), px(82.));
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        cx.simulate_click(point(px(30.), px(149.)), Modifiers::none());
        cx.simulate_click(point(px(30.), px(224.)), Modifiers::none());
        let body = view.read_with(cx, |view, _| {
            serde_json::from_str::<Value>(&view.raw).unwrap()
        });
        assert_eq!(body["values"], json!({"a":true,"b":50.,"c":2}));
    }
}

//! A row of key figures.

use crate::theme;
use gpui::{AnyElement, FontWeight, SharedString, div, prelude::*, px};
use serde_json::Value;

struct Stat {
    label: SharedString,
    value: SharedString,
    change: SharedString,
    arrow: &'static str,
    good: Option<bool>,
}

pub struct Stats(Vec<Stat>);

impl Stats {
    pub fn parse(json: &Value) -> Result<Self, String> {
        let items = json.get("items").unwrap_or(json);
        let items = match items {
            Value::Array(items) => items.as_slice(),
            one => std::slice::from_ref(one),
        };
        let stats: Vec<Stat> = items
            .iter()
            .filter_map(|item| {
                let text = |key: &str| match item.get(key) {
                    Some(Value::String(text)) => text.trim().to_owned(),
                    Some(Value::Number(n)) => crate::number::value(n.as_f64().unwrap_or(0.)),
                    _ => String::new(),
                };
                let value = text("value");
                (!value.is_empty()).then(|| Stat {
                    label: text("label").into(),
                    value: value.into(),
                    change: text("change").into(),
                    arrow: match text("trend").to_lowercase().as_str() {
                        "up" => "↑",
                        "down" => "↓",
                        "flat" => "→",
                        _ => "",
                    },
                    good: item.get("good").and_then(Value::as_bool),
                })
            })
            .take(12)
            .collect();
        if stats.is_empty() {
            return Err("Die Kennzahlen sind leer.".into());
        }
        Ok(Self(stats))
    }

    pub fn render(&self, scale: f32) -> AnyElement {
        let s = move |v: f32| px(v * scale);
        // Wide enough that a figure stays on one line, and the same for all to form columns.
        let longest = self.0.iter().map(|stat| stat.value.chars().count()).max().unwrap_or(0);
        let least = (longest.min(16) as f32 * 16.5).max(130.);
        div()
            .flex()
            .flex_wrap()
            .gap_x(s(40.))
            .gap_y(s(24.))
            .children(self.0.iter().map(|stat| {
                let color = match stat.good {
                    Some(true) => theme::good(),
                    Some(false) => theme::bad(),
                    None => theme::muted(),
                };
                div()
                    .flex_1()
                    .min_w(s(least))
                    .child(
                        div()
                            .text_size(s(13.))
                            .line_height(s(18.))
                            .text_color(theme::muted())
                            .child(stat.label.clone()),
                    )
                    .child(
                        div()
                            .mt(s(4.))
                            .text_size(s(28.))
                            .line_height(s(36.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(stat.value.clone()),
                    )
                    .when(!stat.change.is_empty(), |el| {
                        el.child(
                            div()
                                .mt(s(2.))
                                .flex()
                                .gap(s(4.))
                                .text_size(s(13.))
                                .line_height(s(18.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(color)
                                .when(!stat.arrow.is_empty(), |el| el.child(stat.arrow))
                                .child(div().min_w_0().child(stat.change.clone())),
                        )
                    })
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_loose_items() {
        let stats = Stats::parse(&json!({"items":[{"label":"A","value":1234.5},{"label":"no value"}]})).unwrap();
        assert_eq!((stats.0.len(), stats.0[0].value.as_ref()), (1, "1.234,5"));
        assert_eq!(Stats::parse(&json!([{"value":"1"}])).unwrap().0.len(), 1);
        assert!(Stats::parse(&json!({"items":[]})).is_err());
        assert!(Stats::parse(&json!(3)).is_err());
    }
}

//! Side-by-side options with a persisted selection and a differences-only view.

use crate::{BlockView, grid::display, note, theme};
use gpui::{AnyElement, Context, FontWeight, MouseButton, Window, div, prelude::*, px};
use serde_json::{Value, json};

fn differs(row: &Value, options: usize) -> bool {
    let values = &row["values"];
    (1..options).any(|i| values[i] != values[0])
}

pub(super) fn render(
    json: &Value,
    scale: f32,
    _: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let (Some(options), Some(rows)) = (json["options"].as_array(), json["rows"].as_array()) else {
        return note("Optionen und Kriterien fehlen.", scale);
    };
    if !(2..=12).contains(&options.len()) || rows.is_empty() || rows.len() > 100 {
        return note("Wähle 2–12 Optionen und 1–100 Kriterien für den Vergleich.", scale);
    }
    let selected = json["selected"].as_u64().map(|n| n as usize);
    let filtered = json["differencesOnly"] == true;
    let s = |n: f32| px(scale * n);
    let cell = || div().flex_1().min_w_0().px(s(12.)).py(s(10.));
    let mut heading = div()
        .flex()
        .bg(theme::subtle())
        .child(cell().text_color(theme::muted()).child("Kriterium"));
    for (i, option) in options.iter().enumerate() {
        let current = selected == Some(i);
        let label = option.as_str().or_else(|| option["label"].as_str()).unwrap_or("—");
        heading = heading.child(
            cell()
                .id(("choice", i))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.edit("/selected", if current { Value::Null } else { json!(i) }, cx);
                }))
                .hover(|el| el.text_color(theme::accent()))
                .when(current, |el| el.text_color(theme::accent()))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{}  {label}", if current { "✓" } else { "○" })),
                )
                .when_some(option["subtitle"].as_str(), |el, text| {
                    el.child(
                        div()
                            .mt(s(3.))
                            .text_size(s(12.))
                            .text_color(theme::muted())
                            .child(text.to_owned()),
                    )
                }),
        );
    }
    let mut table = div().w_full().min_w(s(144. * (options.len() + 1) as f32)).child(heading);
    let mut count = 0;
    for row in rows {
        if filtered && !differs(row, options.len()) {
            continue;
        }
        count += 1;
        let mut line = div()
            .flex()
            .border_t_1()
            .border_color(theme::border())
            .child(cell().text_color(theme::muted()).child(display(&row["label"])));
        for i in 0..options.len() {
            line = line.child(
                cell()
                    .when(selected == Some(i), |el| el.bg(theme::accent().opacity(0.045)))
                    .child(display(&row["values"][i])),
            );
        }
        table = table.child(line);
    }
    if count == 0 {
        table = table.child(div().p(s(12.)).child(note("Keine Unterschiede.", scale)));
    }
    let toggle = div()
        .id("differences")
        .cursor_pointer()
        .text_color(if filtered { theme::accent() } else { theme::muted() })
        .hover(|el| el.text_color(theme::accent()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(
            cx.listener(move |view, _, _, cx| view.edit("/differencesOnly", json!(!filtered), cx)),
        )
        .child(if filtered { "✓  Nur Unterschiede" } else { "○  Nur Unterschiede" });
    div()
        .w_full()
        .text_size(s(13.))
        .line_height(s(20.))
        .child(div().mb(s(10.)).flex().child(toggle))
        .child(
            div()
                .id("comparison-scroll")
                .w_full()
                .border_1()
                .border_color(theme::border())
                .rounded(s(8.))
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .child(table),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differences_use_the_displayed_options_including_missing_values() {
        assert!(!differs(&json!({"values":[true,true,false]}), 2));
        assert!(differs(&json!({"values":[true,true,false]}), 3));
        assert!(differs(&json!({"values":["A"]}), 2));
        assert!(!differs(&json!({"values":[null,null]}), 2));
    }
}

//! A vertical sequence of milestones, in the order given by the user.
use crate::{BlockView, note, theme};
use gpui::{AnyElement, Context, FontWeight, MouseButton, Window, div, prelude::*, px};
use serde_json::Value;

fn expanded(json: &Value) -> Option<usize> {
    let index = usize::try_from(json["expanded"].as_u64()?).ok()?;
    let item = json["items"].get(index)?;
    (!item["detail"].as_str()?.trim().is_empty()).then_some(index)
}

pub(super) fn render(
    json: &Value,
    scale: f32,
    _: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let Some(items) = json["items"].as_array().filter(|items| !items.is_empty()) else {
        return note("Die Zeitleiste ist leer.", scale);
    };
    if items.len() > 256 {
        return note(
            "Bitte teile die Zeitleiste in kürzere Abschnitte auf.",
            scale,
        );
    }
    let open = expanded(json);
    let s = move |n: f32| px(n * scale);
    let mut list = div().w_full().flex().flex_col();
    for (index, item) in items.iter().enumerate() {
        let detail = item["detail"].as_str().unwrap_or("").trim();
        let done = item["done"].as_bool().unwrap_or(false);
        let date = item["date"].as_str().unwrap_or("");
        let active = open == Some(index);
        let dot = div()
            .id(("milestone", index))
            .size(s(20.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .cursor_pointer()
            .border_color(if done || active {
                theme::accent()
            } else {
                theme::border()
            })
            .bg(if done {
                theme::accent()
            } else {
                theme::surface()
            })
            .hover(|el| el.border_color(theme::accent()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |view, _, _, cx| {
                view.edit(&format!("/items/{index}/done"), Value::Bool(!done), cx);
            }))
            .when(done, |el| {
                el.text_size(s(12.))
                    .line_height(s(16.))
                    .text_color(theme::surface())
                    .child("✓")
            })
            .when(!done, |el| {
                el.child(div().size(s(6.)).rounded_full().bg(if active {
                    theme::accent()
                } else {
                    theme::faint()
                }))
            });
        let stem = div()
            .flex()
            .flex_col()
            .items_center()
            .pt(s(5.))
            .child(dot)
            .when(index + 1 < items.len(), |el| {
                el.child(div().flex_1().my(s(3.)).w(s(1.)).bg(theme::border()))
            });
        let header = div()
            .id(("event", index))
            .flex()
            .items_center()
            .gap(s(8.))
            .py(s(3.))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .when(!date.is_empty(), |el| el.child(note(date, scale)))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(s(15.))
                            .line_height(s(22.))
                            .child(item["title"].as_str().unwrap_or("Meilenstein").to_owned()),
                    ),
            )
            .when(!detail.is_empty(), |el| {
                el.cursor_pointer()
                    .hover(|el| el.text_color(theme::accent()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let value = if active {
                            Value::Null
                        } else {
                            Value::from(index)
                        };
                        view.edit("/expanded", value, cx);
                    }))
                    .child(
                        div()
                            .text_size(s(16.))
                            .text_color(theme::muted())
                            .child(if active { "−" } else { "+" }),
                    )
            });
        let info = div()
            .flex_1()
            .min_w_0()
            .when(index + 1 < items.len(), |el| el.pb(s(15.)))
            .child(header)
            .when(active, |el| {
                el.child(div().mt(s(4.)).child(note(detail, scale)))
            });
        list = list.child(div().flex().gap(s(12.)).child(stem).child(info));
    }
    list.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentix_core::model::{Block, Kind};
    use gpui::{Modifiers, TestAppContext, point, size};
    use serde_json::json;

    #[gpui::test]
    fn milestone_and_title_have_independent_actions(cx: &mut TestAppContext) {
        let block = Block {
            kind: Kind::Timeline,
            body: json!({"items":[{"title":"Build","detail":"Release"}]}).to_string(),
            ..Default::default()
        };
        let (view, cx) = cx.add_window_view(|_, cx| BlockView::new(&block, Default::default(), cx));
        cx.simulate_resize(size(px(400.), px(400.)));
        cx.run_until_parked();
        cx.simulate_click(point(px(10.), px(16.)), Modifiers::none());
        cx.simulate_click(point(px(52.), px(16.)), Modifiers::none());
        let edited = view.read_with(cx, |v, _| serde_json::from_str::<Value>(&v.raw).unwrap());
        assert_eq!(edited["items"][0]["done"], true);
        assert_eq!(edited["expanded"], 0);
    }

    #[test]
    fn only_existing_details_expand() {
        let mut data = json!({"items":[{"detail":"one"},{"detail":"  "}]});
        for (index, expected) in [(0, Some(0)), (1, None), (3, None)] {
            data["expanded"] = Value::from(index);
            assert_eq!(expanded(&data), expected);
        }
        data["expanded"] = Value::Null;
        assert_eq!(expanded(&data), None);
    }
}

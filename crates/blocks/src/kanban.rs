//! Cards keep their array index when moving between columns, so bindings stay valid.
use crate::{BlockView, note, theme};
use gpui::{AnyElement, Context, EntityId, FontWeight, MouseButton, Window, div, prelude::*, px};
use serde_json::Value;

#[derive(Clone)]
struct CardDrag {
    board: EntityId,
    index: usize,
    column: usize,
    title: String,
    scale: f32,
}

impl Render for CardDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let scale = self.scale;
        div()
            .w(px(180. * scale))
            .p(px(10. * scale))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::accent())
            .rounded(px(8. * scale))
            .font_family(theme::FONT)
            .text_size(px(14. * scale))
            .text_color(theme::text())
            .truncate()
            .child(self.title.clone())
    }
}

fn column_of(card: &Value, columns: usize) -> usize {
    card["column"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|&n| n < columns)
        .unwrap_or(0)
}

fn move_card(view: &mut BlockView, index: usize, column: usize, cx: &mut Context<BlockView>) {
    view.edit(&format!("/cards/{index}/column"), Value::from(column), cx);
}

pub(super) fn render(
    json: &Value,
    scale: f32,
    _: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let (Some(columns), Some(cards)) = (json["columns"].as_array(), json["cards"].as_array())
    else {
        return note("Spalten und Karten fehlen.", scale);
    };
    if !(1..=12).contains(&columns.len()) || cards.len() > 256 {
        return note(
            "Das Board braucht 1 bis 12 Spalten und höchstens 256 Karten.",
            scale,
        );
    }
    let board = cx.entity_id();
    let s = move |n: f32| px(n * scale);
    let mut lanes = div().flex().flex_wrap().gap(s(10.)).w_full();
    for (column, label) in columns.iter().enumerate() {
        let members: Vec<_> = cards
            .iter()
            .enumerate()
            .filter(|(_, c)| column_of(c, columns.len()) == column)
            .collect();
        let mut lane = div()
            .id(("lane", column))
            .flex()
            .flex_col()
            .flex_1()
            .min_w(s(166.))
            .gap(s(8.))
            .p(s(8.))
            .bg(theme::subtle())
            .rounded(s(10.))
            .border_1()
            .border_color(theme::subtle())
            .drag_over::<CardDrag>(move |style, source, _, _| {
                if source.board == board && source.column != column {
                    style.border_color(theme::accent())
                } else {
                    style
                }
            })
            .can_drop(move |data, _, _| {
                data.downcast_ref::<CardDrag>()
                    .is_some_and(|source| source.board == board && source.column != column)
            })
            .on_drop(cx.listener(move |view, drag: &CardDrag, _, cx| {
                if drag.board == board && drag.column != column {
                    move_card(view, drag.index, column, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(s(4.))
                    .gap(s(8.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(s(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label.as_str().unwrap_or("Spalte").to_owned()),
                    )
                    .child(
                        div()
                            .text_size(s(12.))
                            .text_color(theme::muted())
                            .child(members.len().to_string()),
                    ),
            )
            .when(members.is_empty(), |lane| {
                lane.child(
                    div()
                        .py(s(16.))
                        .text_center()
                        .child(note("Keine Karten", scale)),
                )
            });
        for (index, card) in members {
            let title = card["title"].as_str().unwrap_or("Ohne Titel").to_owned();
            let detail = card["detail"].as_str().unwrap_or("");
            let meta = ["owner", "due"]
                .iter()
                .filter_map(|key| card[*key].as_str())
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let mut actions = div().flex().items_center().gap(s(3.)).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(s(12.))
                    .text_color(theme::muted())
                    .child(meta),
            );
            for (dest, arrow, id) in [
                (column.checked_sub(1), "←", "previous"),
                (Some(column + 1), "→", "next"),
            ] {
                if let Some(target) = dest.filter(|&n| n < columns.len()) {
                    actions =
                        actions.child(
                            div()
                                .id((id, index))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(s(24.))
                                .rounded(s(5.))
                                .text_color(theme::muted())
                                .hover(|el| el.bg(theme::subtle()).text_color(theme::accent()))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    move_card(view, index, target, cx)
                                }))
                                .child(arrow),
                        );
                }
            }
            let drag = CardDrag {
                board,
                index,
                column,
                title: title.clone(),
                scale,
            };
            lane = lane.child(
                div()
                    .id(("card", index))
                    .cursor_move()
                    .bg(theme::surface())
                    .p(s(10.))
                    .rounded(s(8.))
                    .border_1()
                    .border_color(theme::border())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_drag(drag, |card, _, _, cx| cx.new(|_| card.clone()))
                    .child(
                        div()
                            .text_size(s(14.))
                            .line_height(s(20.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(title),
                    )
                    .when(!detail.is_empty(), |el| {
                        el.child(div().mt(s(4.)).child(note(detail, scale)))
                    })
                    .child(actions.mt(s(6.))),
            );
        }
        lanes = lanes.child(lane);
    }
    lanes.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentix_core::model::{Block, Kind};
    use gpui::{Modifiers, TestAppContext, point, size};
    use serde_json::json;

    #[gpui::test]
    fn dropping_a_card_changes_only_its_column(cx: &mut TestAppContext) {
        let mut data = json!({"columns":["Open","Done"],"cards":[{"title":"Test","column":0}]});
        let block = Block {
            kind: Kind::Kanban,
            body: data.to_string(),
            ..Default::default()
        };
        let (view, cx) = cx.add_window_view(|_, cx| BlockView::new(&block, Default::default(), cx));
        cx.simulate_resize(size(px(600.), px(400.)));
        cx.run_until_parked();
        let from = point(px(50.), px(58.));
        let to = point(px(420.), px(58.));
        cx.simulate_mouse_move(from, None, Modifiers::none());
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        data["cards"][0]["column"] = Value::from(1);
        assert_eq!(
            view.read_with(cx, |v, _| serde_json::from_str::<Value>(&v.raw).unwrap()),
            data
        );
    }

    #[test]
    fn moves_keep_card_indices_and_missing_lanes_do_not_hide_tasks() {
        let mut cards = json!([{"column":2},{"column":0},{}]);
        assert_eq!(column_of(&cards[0], 3), 2);
        assert_eq!(column_of(&cards[0], 2), 0);
        assert_eq!(column_of(&cards[2], 3), 0);
        cards[1]["column"] = Value::from(1);
        assert_eq!(column_of(&cards[1], 3), 1);
    }
}

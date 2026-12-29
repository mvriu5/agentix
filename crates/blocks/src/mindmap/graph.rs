//! Shared graph primitives. Node positions use a horizontal grid and vertical
//! canvas pixels. The same geometry drives GPUI's buttons and painted links.

use crate::{BlockView, chart::pen::Pen, theme};
use gpui::{AnyElement, Context, FontWeight, MouseButton, canvas, div, prelude::*, px, relative};
use serde_json::Value;

pub(crate) const HEIGHT: f32 = 44.;

pub(crate) struct Node<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub raw: &'a Value,
}

pub(crate) fn nodes(json: &Value) -> Result<Vec<Node<'_>>, &'static str> {
    let rows = json["nodes"].as_array().ok_or("Das Diagramm braucht Knoten.")?;
    if rows.is_empty() || rows.len() > 128 {
        return Err("Bitte 1 bis 128 Knoten angeben.");
    }
    let mut ids = std::collections::HashSet::new();
    rows.iter()
        .map(|raw| {
            let id = raw["id"].as_str().unwrap_or("").trim();
            if id.is_empty() || !ids.insert(id) {
                return Err("Jeder Knoten braucht eine eindeutige ID.");
            }
            let label = raw["label"].as_str().unwrap_or(id);
            Ok(Node { id, label, raw })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Position {
    /// Horizontal centre in grid units.
    pub col: f32,
    /// Vertical centre in unscaled canvas pixels.
    pub y: f32,
}

#[derive(Clone)]
pub(crate) struct Diagram {
    pub columns: usize,
    pub height: f32,
    pub spots: Vec<Option<Position>>,
}

// Each side has a gutter for lateral connections.
pub(crate) const HALF: f32 = 0.39;

impl Diagram {
    pub fn render(
        &self,
        nodes: &[Node<'_>],
        json: &Value,
        scale: f32,
        cx: &mut Context<BlockView>,
        branches: &[Option<bool>],
        paint: impl FnOnce(&mut Pen<'_>, f32) + 'static,
    ) -> AnyElement {
        let s = move |v| px(v * scale);
        let columns = self.columns as f32;
        let selected = json["selected"].as_str();
        let collapsed = std::rc::Rc::new(
            nodes
                .iter()
                .zip(branches)
                .filter(|(_, closed)| **closed == Some(true))
                .map(|(n, _)| Value::from(n.id))
                .collect::<Vec<_>>(),
        );
        let mut stage = div()
            .relative()
            .w_full()
            .min_w(s(172. * columns))
            .max_w(s(288. * columns))
            .mx(gpui::auto())
            .h(s(self.height))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let mut pen = Pen { origin: bounds.origin, s: scale, window, cx };
                        paint(&mut pen, f32::from(bounds.size.width) / columns);
                    },
                )
                .size_full(),
            );
        for (i, node) in nodes.iter().enumerate() {
            let Some(spot) = self.spots[i] else { continue };
            let id = node.id.to_owned();
            let active = Some(node.id) == selected;
            let terminal = node.raw["shape"] == "terminal";
            let decision = node.raw["shape"] == "decision";
            let card = div()
                .absolute()
                .left(relative((spot.col - HALF) / columns))
                .top(s(spot.y - HEIGHT / 2.))
                .w(relative(2. * HALF / columns))
                .h(s(HEIGHT))
                .flex()
                .items_center()
                .overflow_hidden()
                .rounded(s(if terminal { HEIGHT / 2. } else { 9. }))
                .bg(if active { theme::subtle() } else { theme::surface() })
                .border_1()
                .border_color(if active { theme::accent() } else { theme::border() })
                .text_size(s(13.))
                .line_height(s(18.))
                .font_weight(FontWeight::MEDIUM)
                .child(
                    div()
                        .id(("diagram-node", i))
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(s(6.))
                        .px(s(9.))
                        .cursor_pointer()
                        .hover(|el| el.bg(theme::subtle()))
                        .when(active, |el| el.text_color(theme::accent()))
                        .when(decision, |el| el.child(div().text_color(theme::accent()).child("◇")))
                        .child(div().min_w_0().truncate().child(node.label.to_owned()))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let next = if active { Value::Null } else { Value::String(id.clone()) };
                            view.edit("/selected", next, cx);
                        })),
                );
            let card = if let Some(&Some(closed)) = branches.get(i) {
                let id = node.id.to_owned();
                let collapsed = collapsed.clone();
                card.child(
                    div()
                        .id(("branch", i))
                        .flex_none()
                        .h_full()
                        .w(s(30.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_l_1()
                        .border_color(theme::border())
                        .text_color(theme::accent())
                        .text_size(s(16.))
                        .cursor_pointer()
                        .hover(|el| el.bg(theme::subtle()))
                        .child(if closed { "+" } else { "−" })
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let mut next = (*collapsed).clone();
                            if closed {
                                next.retain(|v| v != &id);
                            } else {
                                next.push(Value::String(id.clone()));
                            }
                            view.edit("/collapsed", Value::Array(next), cx);
                        })),
                )
            } else {
                card
            };
            stage = stage.child(card);
        }
        let mut panel = div().w_full().child(
            div().id("diagram").w_full().overflow_x_scroll().restrict_scroll_to_axis().child(stage),
        );
        if let Some((_, node)) = nodes
            .iter()
            .enumerate()
            .find(|(i, node)| self.spots[*i].is_some() && Some(node.id) == selected)
        {
            let detail = node.raw["detail"].as_str().unwrap_or("");
            panel = panel.child(
                div()
                    .mt(s(10.))
                    .pl(s(12.))
                    .border_l_2()
                    .border_color(theme::accent())
                    .text_size(s(13.))
                    .line_height(s(19.))
                    .child(div().font_weight(FontWeight::MEDIUM).child(node.label.to_owned()))
                    .when(!detail.is_empty(), |el| {
                        el.child(div().text_color(theme::muted()).child(detail.to_owned()))
                    }),
            );
        }
        panel.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentix_core::model::{Block, Kind};
    use gpui::{Modifiers, TestAppContext, point, size};
    use serde_json::json;

    #[gpui::test]
    fn node_buttons_select_and_fold_independently(cx: &mut TestAppContext) {
        let block = Block {
            kind: Kind::Mindmap,
            body: json!({"nodes":[{"id":"a"},{"id":"b","parent":"a"}]}).to_string(),
            ..Default::default()
        };
        let (view, cx) = cx.add_window_view(|_, cx| BlockView::new(&block, Default::default(), cx));
        cx.simulate_resize(size(px(576.), px(400.)));
        cx.run_until_parked();
        cx.simulate_click(point(px(144.), px(32.)), Modifiers::none());
        cx.simulate_click(point(px(242.), px(32.)), Modifiers::none());
        let saved = view.read_with(cx, |view, _| serde_json::from_str::<Value>(&view.raw).unwrap());
        assert_eq!(saved["selected"], "a");
        assert_eq!(saved["collapsed"], json!(["a"]));
        assert_eq!(saved["nodes"].as_array().unwrap().len(), 2);
    }
}

//! Editable cells keep their original row indices when the view is sorted or filtered.

use crate::{BlockView, escape_pointer, form, note, number, theme};
use gpui::{AnyElement, Context, FontWeight, MouseButton, Window, div, prelude::*, px};
use serde_json::{Value, json};
use std::cmp::Ordering;

const PAGE_SIZE: usize = 8;
const MAX_COLUMNS: usize = 24;

struct Column<'a> {
    id: &'a str,
    label: &'a str,
    kind: &'a str,
    editable: bool,
}

fn columns(json: &Value) -> Vec<Column<'_>> {
    let mut columns = vec![];
    let Some(list) = json["columns"].as_array() else { return columns };
    for spec in list {
        let Some(id) = spec.as_str().or_else(|| spec["id"].as_str()) else { continue };
        if id.is_empty() || columns.iter().any(|column: &Column| column.id == id) {
            continue;
        }
        columns.push(Column {
            id,
            label: spec["label"].as_str().unwrap_or(id),
            kind: spec["type"].as_str().unwrap_or(""),
            editable: spec["editable"] != false && json["editable"] != false,
        });
    }
    columns
}

pub(super) fn display(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(n) => number::value(n.as_f64().unwrap_or_default()),
        Value::Bool(true) => "Ja".into(),
        Value::Bool(false) => "Nein".into(),
        _ => "—".into(),
    }
}

fn order(json: &Value, cols: &[Column], rows: &[Value]) -> Vec<usize> {
    let query = json["filter"].as_str().unwrap_or("").trim().to_lowercase();
    let mut indices: Vec<_> = (0..rows.len())
        .filter(|&i| {
            query.is_empty()
                || cols.iter().any(|c| {
                    let value = &rows[i][c.id];
                    display(value).to_lowercase().contains(&query)
                        || value.is_number() && value.to_string().contains(&query)
                })
        })
        .collect();
    let sort = &json["sort"];
    if let Some(col) = cols.iter().find(|c| Some(c.id) == sort["by"].as_str()) {
        indices.sort_by(|&a, &b| {
            let (a, b) = (&rows[a][col.id], &rows[b][col.id]);
            // Missing values stay at the bottom in either direction.
            if a.is_null() || b.is_null() {
                return a.is_null().cmp(&b.is_null());
            }
            let key = |value: &Value| {
                if col.kind == "number" { number::lenient(value) } else { value.as_f64() }
            };
            let cmp = match (key(a), key(b)) {
                (Some(a), Some(b)) => a.total_cmp(&b),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                _ => display(a).to_lowercase().cmp(&display(b).to_lowercase()),
            };
            if sort["desc"] == true { cmp.reverse() } else { cmp }
        });
    }
    indices
}

// Never overwrite a computed value or a referenced row with its current display value.
fn editable(raw: &Value, row: usize, column: &Column) -> bool {
    let source = &raw["rows"][row];
    column.editable
        && source.is_object()
        && source.get("$ref").is_none()
        && source.get("$expr").is_none()
        && !source[column.id].is_object()
        && !source[column.id].is_array()
}

pub(super) fn render(
    json: &Value,
    raw: &str,
    scale: f32,
    window: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    if json["columns"].as_array().is_some_and(|cols| cols.len() > MAX_COLUMNS) {
        return note("Wähle höchstens 24 Spalten für die Tabelle.", scale);
    }
    let cols = columns(json);
    let Some(rows) = json["rows"].as_array().filter(|_| !cols.is_empty()) else {
        return note("Spalten und Zeilen fehlen.", scale);
    };
    let source: Value = serde_json::from_str(crate::unfenced(raw)).unwrap_or_default();
    let indices = order(json, &cols, rows);
    let last = indices.len().saturating_sub(1) / PAGE_SIZE;
    let page = (json["page"].as_u64().unwrap_or(0) as usize).min(last);
    let start = page * PAGE_SIZE;
    let end = (start + PAGE_SIZE).min(indices.len());
    let s = |n: f32| px(scale * n);
    let mut grid = div().w_full().text_size(s(13.)).line_height(s(19.));
    let mut tools = div().flex().gap(s(8.)).items_center().mb(s(10.));
    tools = tools.child(div().flex_1().min_w_0().max_w(s(280.)).child(form::input(
        "/filter".into(),
        &json["filter"],
        "Zeilen filtern",
        scale,
        window,
        cx,
    )));
    let range = if indices.is_empty() {
        "0 Treffer".to_owned()
    } else {
        format!("{}–{} von {}", start + 1, end, indices.len())
    };
    tools = tools
        .child(div().flex_1())
        .child(div().flex_none().text_color(theme::muted()).child(range));
    if last > 0 {
        for (id, label, target) in
            [("prev", "‹", page.saturating_sub(1)), ("next", "›", (page + 1).min(last))]
        {
            tools = tools.child(
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(s(28.))
                    .rounded(s(6.))
                    .text_size(s(19.))
                    .when(target == page, |el| el.text_color(theme::faint()))
                    .when(target != page, |el| {
                        el.cursor_pointer()
                            .bg(theme::subtle())
                            .hover(|el| el.text_color(theme::accent()))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.edit("/page", json!(target), cx)
                            }))
                    })
                    .child(label),
            );
        }
    }
    grid = grid.child(tools);
    let mut header = div().flex().bg(theme::subtle()).text_color(theme::muted());
    for (index, col) in cols.iter().enumerate() {
        let id = col.id.to_owned();
        let active = json["sort"]["by"] == col.id;
        let desc = json["sort"]["desc"] == true;
        header = header.child(
            div()
                .id(("sort", index))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .px(s(12.))
                .py(s(9.))
                .gap(s(5.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(|el| el.text_color(theme::text()))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |view, _, _, cx| {
                    let sort =
                        if active && desc { Value::Null } else { json!({"by":id,"desc":active}) };
                    view.edit("/sort", sort, cx);
                }))
                .child(div().min_w_0().truncate().child(col.label.to_owned()))
                .when(active, |el| {
                    el.text_color(theme::accent()).child(if desc { "↓" } else { "↑" })
                }),
        );
    }
    let mut table = div().w_full().min_w(s(128. * cols.len() as f32)).child(header);
    for &index in &indices[start..end] {
        let mut row = div().flex().items_center().border_t_1().border_color(theme::border());
        for (at, col) in cols.iter().enumerate() {
            let value = &rows[index][col.id];
            let pointer = format!("/rows/{index}/{}", escape_pointer(col.id));
            let content = if !editable(&source, index, col) {
                div().px(s(8.)).truncate().child(display(value)).into_any_element()
            } else if col.kind == "boolean" || value.is_boolean() {
                let checked = value == true;
                div()
                    .id(("check", index * MAX_COLUMNS + at))
                    .cursor_pointer()
                    .px(s(8.))
                    .text_color(if checked { theme::accent() } else { theme::muted() })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(
                        cx.listener(move |view, _, _, cx| view.edit(&pointer, json!(!checked), cx)),
                    )
                    .child(if checked { "✓  Ja" } else { "○  Nein" })
                    .into_any_element()
            } else if col.kind == "number" {
                form::number_input(pointer, value, "—", scale, window, cx)
            } else {
                form::input(pointer, value, "—", scale, window, cx)
            };
            row = row.child(div().flex_1().min_w_0().px(s(4.)).py(s(5.)).child(content));
        }
        table = table.child(row);
    }
    grid.child(
        div()
            .id("grid-scroll")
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
    use agentix_core::model::{Block, Kind};
    use gpui::{Modifiers, point, size};

    #[gpui::test]
    fn editing_a_sorted_row_changes_its_source_cell(cx: &mut gpui::TestAppContext) {
        let body = json!({
            "columns":["name","active"],
            "sort":{"by":"name"},
            "rows":[{"name":"B","active":false},{"name":"A","active":false}]
        });
        let block = Block { kind: Kind::Grid, body: body.to_string(), ..Default::default() };
        let (view, cx) = cx.add_window_view(|_, cx| BlockView::new(&block, Default::default(), cx));
        cx.simulate_resize(size(px(400.), px(300.)));
        cx.run_until_parked();
        cx.simulate_click(point(px(242.), px(101.)), Modifiers::none());
        let edited = view.read_with(cx, |v, _| serde_json::from_str::<Value>(&v.raw).unwrap());
        assert_eq!(edited["rows"][0]["active"], false);
        assert_eq!(edited["rows"][1]["active"], true);
    }

    #[gpui::test]
    fn narrow_grid_and_comparison_keep_the_canvas_width(cx: &mut gpui::TestAppContext) {
        let cx = cx.add_empty_window();
        for (kind, body) in [
            (
                Kind::Grid,
                json!({
                    "columns":["name",{"id":"qty","type":"number"},"active","value"],
                    "rows":[{"name":"A","active":true,"value":10},{"name":"B","qty":2}]
                }),
            ),
            (
                Kind::Comparison,
                json!({
                    "options":["Basic","Plus","Pro"],"rows":[{"label":"Price","values":[5,8,12]}]
                }),
            ),
        ] {
            let block = Block { kind, body: body.to_string(), ..Default::default() };
            let view = cx.new(|cx| BlockView::new(&block, Default::default(), cx));
            cx.draw(point(px(0.), px(0.)), size(px(300.), px(900.)), |_, _| {
                div().w(px(300.)).debug_selector(|| "sheet".into()).child(view)
            });
            let bounds = cx.debug_bounds("sheet").unwrap();
            assert_eq!(bounds.size.width, px(300.));
            assert!(bounds.size.height > px(60.));
        }
    }

    #[test]
    fn sorts_numbers_without_changing_original_indices_and_filters_case_insensitively() {
        let mut grid = json!({
            "columns":["name","amount"], "sort":{"by":"amount"},
            "rows":[{"name":"Öl","amount":12},{"name":"Brot","amount":2},{"name":"Öle"}]
        });
        let indices = |grid: &Value| order(grid, &columns(grid), grid["rows"].as_array().unwrap());
        assert_eq!(indices(&grid), [1, 0, 2]);
        grid["sort"]["desc"] = json!(true);
        assert_eq!(indices(&grid), [0, 1, 2]);
        grid["filter"] = json!("öl");
        assert_eq!(indices(&grid), [0, 2]);
    }

    #[test]
    fn calculations_and_bound_rows_cannot_be_edited() {
        let grid = json!({"columns":["price","total"],"rows":[
            {"price":2,"total":{"$expr":"2*2"}},{"$ref":"items.rows.0"}
        ]});
        let cols = columns(&grid);
        assert!(editable(&grid, 0, &cols[0]));
        assert!(!editable(&grid, 0, &cols[1]));
        assert!(!editable(&grid, 1, &cols[0]));
    }
}

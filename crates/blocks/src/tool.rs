use crate::{BlockEvent, BlockView, theme};
use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb};
use serde_json::Value;

fn label(v: &Value) -> String {
    v.as_str().unwrap_or("").chars().take(240).collect()
}
pub(super) fn render(
    data: &Value,
    s: f32,
    window: &mut gpui::Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let p = |v: f32| px(v * s);
    let kind = data["tool"].as_str().unwrap_or("app");
    let (name, open) = match kind {
        "spreadsheet" => ("Spreadsheet", "Tabelle bearbeiten"),
        "gantt" => ("Gantt", "Zeitplan öffnen"),
        "comparison" => ("Vorher / Nachher", "Vergleichen"),
        "globe" => ("Globus", "Erkunden"),
        "circuit" => ("Schaltung", "Simulieren"),
        "whiteboard" => ("Whiteboard", "Zeichnen"),
        "design" => ("Design", "Vorschau"),
        "gallery" => ("Galerie", "Galerie öffnen"),
        "document" => ("Dokument", "Bearbeiten"),
        "nodes" => ("Workflow", "Nodes bearbeiten"),
        "data" => ("Daten", "Analysieren"),
        "audio" => ("Audio", "Abspielen"),
        "video" => ("Video", "Abspielen"),
        "quiz" => ("Quiz", "Lernen"),
        "floorplan" => ("Grundriss", "Einrichten"),
        "theme" => ("Farben & Typografie", "Gestalten"),
        "math" => ("Mathematik", "Graph öffnen"),
        "pdf" => ("PDF", "Lesen"),
        "json" => ("JSON", "Erkunden"),
        "model" => ("3D-Modell", "Drehen"),
        _ => ("Mini-App", "Öffnen"),
    };
    let mut panel = div()
        .flex()
        .flex_col()
        .w_full()
        .gap(p(12.))
        .rounded(p(14.))
        .border_1()
        .border_color(theme::border())
        .p(p(16.))
        .text_size(p(14.));
    let mut row = div().flex().gap(p(8.)).items_center().flex_wrap();
    let button = |i: usize, title: String| {
        div()
            .id(("tool-control", i))
            .cursor_pointer()
            .rounded(p(8.))
            .px(p(11.))
            .py(p(7.))
            .bg(theme::subtle())
            .hover(|b| b.bg(theme::border()))
            .child(title)
    };
    panel = panel.child(
        div()
            .flex()
            .justify_between()
            .items_center()
            .child(
                div()
                    .text_size(p(12.))
                    .text_color(theme::muted())
                    .child(name),
            )
            .child(
                button(200, open.to_owned() + "  ↓")
                    .text_color(theme::accent())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(BlockEvent::OpenTool))),
            ),
    );
    if kind == "document" && data["text"].as_str().is_some_and(|s| s.len() < 50000) {
        panel = panel.child(crate::form::input(
            "/text".into(),
            &data["text"],
            "Markdown …",
            s,
            window,
            cx,
        ));
    } else {
        for key in ["summary", "description", "text"] {
            if let Some(text) = data[key].as_str().filter(|v| !v.is_empty()) {
                panel = panel.child(div().child(text.chars().take(320).collect::<String>()));
                break;
            }
        }
    }
    if let Some(input) = data.get("input") {
        panel = panel.child(
            div()
                .text_size(p(12.))
                .text_color(theme::muted())
                .truncate()
                .child(format!(
                    "↳ {}",
                    input.to_string().chars().take(180).collect::<String>()
                )),
        );
    }
    if kind == "design" || kind == "app" {
        let mut preview = div()
            .flex()
            .flex_col()
            .gap(p(10.))
            .bg(theme::subtle())
            .rounded(p(10.))
            .p(p(14.));
        if let Some(hex) = data["state"]["accent"]
            .as_str()
            .and_then(|v| u32::from_str_radix(v.trim_start_matches('#'), 16).ok())
        {
            preview = preview.child(div().h(p(4.)).rounded(p(2.)).bg(rgb(hex)));
        }
        if kind == "design" {
            let html = data["html"].as_str().unwrap_or_default();
            let text = html
                .split("</style>")
                .last()
                .unwrap_or("")
                .split('<')
                .filter_map(|s| s.split_once('>'))
                .map(|(_, s)| s.trim())
                .filter(|s| !s.is_empty())
                .take(6);
            for (i, t) in text.enumerate() {
                preview = preview.child(
                    div()
                        .text_size(p(if i == 0 { 20. } else { 13. }))
                        .child(t.chars().take(130).collect::<String>()),
                );
            }
        } else if let Some(state) = data["state"].as_object() {
            for (k, v) in state.iter().take(6) {
                preview = preview.child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(p(8.))
                        .child(k.clone())
                        .child(
                            div()
                                .truncate()
                                .child(v.to_string().chars().take(80).collect::<String>()),
                        ),
                );
            }
        }
        panel = panel.child(preview);
    }
    let state = &data["state"];
    match kind {
        "spreadsheet" => {
            let cells = state.get("cells").unwrap_or(&data["cells"]);
            for r in 1..=4 {
                let mut line = div().flex().gap(p(4.));
                for c in ['A', 'B', 'C', 'D'] {
                    let key = format!("{c}{r}");
                    let v = state["results"].get(&key).unwrap_or(&cells[&key]);
                    line = line.child(
                        div()
                            .flex_1()
                            .bg(theme::subtle())
                            .rounded(p(5.))
                            .p(p(6.))
                            .truncate()
                            .child(if v.is_null() {
                                String::new()
                            } else {
                                v.as_str()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| v.to_string())
                            }),
                    );
                }
                panel = panel.child(line);
            }
        }
        "gantt" | "globe" => {
            let key = if kind == "gantt" { "tasks" } else { "markers" };
            for t in state
                .get(key)
                .unwrap_or(&data[key])
                .as_array()
                .into_iter()
                .flatten()
                .take(6)
            {
                row = row.child(
                    div()
                        .bg(theme::subtle())
                        .rounded(p(7.))
                        .p(p(8.))
                        .child(format!("{} {}", label(&t["label"]), label(&t["start"]))),
                );
            }
        }
        "whiteboard" => {
            panel = panel.child(format!(
                "{} Striche · Stift, Formen und Pfeile",
                state
                    .get("strokes")
                    .unwrap_or(&data["strokes"])
                    .as_array()
                    .map_or(0, Vec::len)
            ));
        }
        "circuit" => {
            panel = panel.child("Gleichstrom · Spannung, Strom und Leistung");
        }
        "comparison" => {
            panel = panel.child(format!(
                "Vorher   {} %   ↔   Nachher",
                state["split"].as_u64().unwrap_or(50)
            ));
        }
        _ => {}
    }
    if kind == "theme" {
        for (i, c) in data["state"]["colors"]
            .as_array()
            .or_else(|| data["colors"].as_array())
            .into_iter()
            .flatten()
            .take(12)
            .enumerate()
        {
            let color = label(c);
            if let Ok(code) = u32::from_str_radix(color.trim_start_matches('#'), 16) {
                let active = data["selected"] == color;
                row = row.child(
                    div()
                        .id(("swatch", i))
                        .flex_1()
                        .min_w(p(48.))
                        .cursor_pointer()
                        .child(div().rounded(p(8.)).h(p(62.)).bg(rgb(code)))
                        .child(
                            div()
                                .text_size(p(11.))
                                .text_color(if active {
                                    theme::accent()
                                } else {
                                    theme::muted()
                                })
                                .child(color.clone()),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.edit("/selected", color.clone().into(), cx)
                        })),
                );
            }
        }
    }
    if kind == "quiz"
        && let Some(items) = data["items"].as_array().filter(|v| !v.is_empty())
    {
        let i = data["state"]["index"].as_u64().unwrap_or_default() as usize % items.len();
        let q = &items[i];
        panel = panel.child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(label(&q["question"])),
        );
        let answer = data["state"]["answer"].as_u64();
        for (n, title) in q["options"]
            .as_array()
            .into_iter()
            .flatten()
            .take(8)
            .enumerate()
        {
            let correct = q["correct"] == n;
            let data_state = data["state"].clone();
            row = row.child(
                button(n, label(title))
                    .when(answer == Some(n as u64), |b| {
                        b.text_color(if q["correct"] == n {
                            theme::good()
                        } else {
                            theme::bad()
                        })
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let mut state = if data_state.is_object() {
                            data_state.clone()
                        } else {
                            serde_json::json!({})
                        };
                        state["answer"] = n.into();
                        state["results"][i.to_string()] = correct.into();
                        v.edit("/state", state, cx)
                    })),
            );
        }
        if answer.is_some() || q["options"].is_null() {
            let next = (i + 1) % items.len();
            if answer.is_some() {
                panel = panel.child(label(&q["answer"]));
            }
            let state = data["state"].clone();
            row = row.child(
                button(
                    99,
                    if answer.is_some() {
                        "Weiter"
                    } else {
                        "Aufdecken"
                    }
                    .into(),
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    if answer.is_some() {
                        let mut state = state.clone();
                        state["index"] = next.into();
                        state["answer"] = Value::Null;
                        v.edit("/state", state, cx)
                    } else {
                        v.edit("/state/answer", 0.into(), cx)
                    }
                })),
            );
        }
    }
    if kind == "data"
        && let Some(rows) = data["rows"].as_array()
    {
        panel = panel.child(format!("{} Zeilen", rows.len()));
        for r in rows.iter().take(3) {
            panel = panel.child(
                div()
                    .truncate()
                    .child(r.to_string().chars().take(150).collect::<String>()),
            );
        }
    }
    if kind == "nodes" || kind == "floorplan" {
        for v in data[if kind == "nodes" { "nodes" } else { "items" }]
            .as_array()
            .into_iter()
            .flatten()
            .take(10)
        {
            row = row.child(
                div()
                    .bg(theme::subtle())
                    .p(p(8.))
                    .rounded(p(8.))
                    .child(label(&v["label"])),
            );
        }
    }
    if kind == "math" {
        panel = panel.child(div().font_family(theme::MONO).child(format!(
                "f(x) = {}",
                data["state"]["formula"]
                    .as_str()
                    .or_else(|| data["formula"].as_str())
                    .unwrap_or("a*sin(x)+b")
            )));
    }
    if let Some(actions) = data["actions"].as_array() {
        for (i, a) in actions.iter().take(12).enumerate() {
            let a = a.clone();
            row =
                row.child(button(i + 300, label(&a["label"])).on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(BlockEvent::Action(a.clone()))),
                ));
        }
    }
    panel.child(row).into_any_element()
}

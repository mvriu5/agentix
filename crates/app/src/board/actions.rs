//! Actions offered by native selection controls. Only these buttons can send a turn.
use super::*;
use agentix_core::model::{Kind, Width};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Action {
    Chart,
    Totals,
    Ask(&'static str),
}

const ANALYZE: Action = Action::Ask(
    "Analysiere die Auswahl, erkläre Auffälligkeiten anhand der konkreten Werte und platziere eine kurze Einschätzung daneben.",
);
const TOOL: Action = Action::Ask(
    "Erstelle neben der Auswahl ein sofort bedienbares Werkzeug mit sinnvollen Reglern und lokal berechneten Ergebnissen. Nutze bestehende Daten über $ref und behalte die Quelle.",
);
const COMPARE: Action = Action::Ask(
    "Vergleiche die ausgewählten Blöcke direkt nebeneinander nach gemeinsamen Kriterien. Erhalte die Originale und verknüpfe Werte per $ref.",
);

pub(crate) fn actions(
    kind: Kind,
    multiple: bool,
    marked: bool,
) -> &'static [(&'static str, Action)] {
    use Action::*;
    if multiple {
        return &[("Vergleichen", COMPARE), ("Analysieren", ANALYZE)];
    }
    if marked {
        return &[
            (
                "Bereich erklären",
                Ask("Erkläre gezielt die markierte Stelle. Zeige die Erklärung daneben."),
            ),
            (
                "Untersuchen",
                Ask(
                    "Untersuche nur den markierten Bereich auf Auffälligkeiten und mögliche Ursachen.",
                ),
            ),
        ];
    }
    match kind {
        Kind::Grid => &[
            ("Diagramm", Chart),
            ("Summen", Totals),
            ("Analysieren", ANALYZE),
        ],
        Kind::Chart => &[
            ("Analysieren", ANALYZE),
            (
                "Prognose",
                Ask(
                    "Erweitere das ausgewählte Diagramm um eine klar als Schätzung markierte Prognose, falls die Zeitreihe geeignet ist. Behalte vorhandene Bindungen und erkläre die Annahmen.",
                ),
            ),
            ("Regler", TOOL),
        ],
        Kind::Image => &[
            (
                "Bild erklären",
                Ask("Erkläre das ausgewählte Bild anhand der sichtbaren Details."),
            ),
            (
                "Text erkennen",
                Ask("Extrahiere sichtbaren Text des Bilds auf dem Canvas. Erfinde nichts hinzu."),
            ),
        ],
        Kind::Text => &[
            (
                "Kürzen",
                Ask("Kürze den ausgewählten Text direkt im selben Block. Bewahre Fakten und Ton."),
            ),
            (
                "Visualisieren",
                Ask(
                    "Visualisiere die wichtigsten Zusammenhänge der Auswahl daneben als passendes Diagramm.",
                ),
            ),
            ("Werkzeug", TOOL),
        ],
        Kind::Stats | Kind::Form | Kind::Scene | Kind::Simulation | Kind::Widget => {
            &[("Analysieren", ANALYZE), ("Werkzeug", TOOL)]
        }
        Kind::Kanban | Kind::Timeline | Kind::Calendar => &[
            (
                "Engpässe",
                Ask("Markiere Engpässe des Plans und erkläre die Risiken neben der Auswahl."),
            ),
            (
                "Priorisieren",
                Ask(
                    "Priorisiere die Einträge der Auswahl direkt im bestehenden Plan. Bewahre alle Aufgaben.",
                ),
            ),
        ],
        _ => &[
            ("Analysieren", ANALYZE),
            (
                "Zusammenfassen",
                Ask("Fasse die Auswahl kompakt auf dem Canvas daneben zusammen."),
            ),
        ],
    }
}

// Use column IDs, never display labels or a snapshot of the displayed numbers.
pub(super) fn projection(source: &Block, action: Action) -> Option<Block> {
    let grid: Value = serde_json::from_str(agentix_blocks::unfenced(&source.body)).ok()?;
    let rows = grid["rows"].as_array().filter(|r| !r.is_empty())?;
    let mut axis = None;
    let mut entries = vec![];
    for col in grid["columns"].as_array()?.iter().take(24) {
        let Some(key) = col.as_str().or_else(|| col["id"].as_str()) else {
            continue;
        };
        if key.is_empty() || key.contains('.') || key == "*" {
            continue;
        }
        let label = col["label"].as_str().unwrap_or(key);
        let path = json!({"$ref": format!("{}.rows.*.{key}",source.id)});
        let numeric = col["type"] == "number" || rows.iter().all(|row| row[key].is_number());
        if numeric {
            entries.push(if action == Action::Totals {
                json!({"label": label, "value": {"$sum":path}})
            } else {
                json!({"name":label, "data":path})
            });
        } else if axis.is_none() && rows.iter().all(|r| r[key].is_string()) {
            axis = Some(path);
        }
    }
    if entries.is_empty() {
        return None;
    }
    let (kind, title, body) = if action == Action::Totals {
        (Kind::Stats, "Summen", json!({"items":entries}))
    } else {
        let mut spec = json!({"kind":"bar","series":entries});
        if let Some(axis) = axis {
            spec["x"] = axis
        }
        (Kind::Chart, "Diagramm", spec)
    };
    Some(Block {
        kind,
        title: Some(format!(
            "{title} · {}",
            source.title.as_deref().unwrap_or("Tabelle")
        )),
        width: Width::Half,
        body: body.to_string(),
        ..Default::default()
    })
}

impl Board {
    pub(crate) fn run_action(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.selected.is_empty()
            || self
                .selected
                .iter()
                .any(|id| self.block(id).is_none_or(|b| b.streaming))
        {
            return;
        }
        let prompt = match action {
            Action::Ask(prompt) => prompt,
            Action::Chart | Action::Totals => {
                let Some(grid) = self
                    .block(&self.selected[0])
                    .filter(|b| b.kind == Kind::Grid)
                else {
                    return;
                };
                if let Some(block) = projection(grid, action) {
                    self.add_blocks(vec![block], cx);
                    return;
                }
                if action == Action::Chart {
                    "Erstelle aus der ausgewählten Tabelle ein passendes Diagramm. Verknüpfe die Daten per $ref."
                } else {
                    "Erstelle sinnvolle Summen aus der Tabelle mit $sum und $ref."
                }
            }
        };
        // A separate draft may already have images waiting for the composer.
        let draft = std::mem::take(&mut self.attachments);
        self.send_selected(prompt.into(), true, cx);
        self.attachments = draft;
    }
}

// Image blocks use a left-aligned, aspect-preserving render below their title.
// Marks are relative to the whole block (including caption and comments).
fn crop_bounds(block: &Block, frame: Space, w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
    let line = block.marks.last()?;
    let width = frame.right - frame.left;
    let height = frame.bottom - frame.top;
    let title = if block.title.is_some() { 30. } else { 0. };
    let scale = (width / w as f32).min(1.).min(720. / h as f32);
    if scale <= 0. {
        return None;
    }
    let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
    for &(x, y) in line {
        let u = (x * width / 100. / scale).clamp(0., w as f32);
        let v = ((y * height / 100. - title) / scale).clamp(0., h as f32);
        l = l.min(u.floor() as u32);
        r = r.max(u.ceil() as u32);
        t = t.min(v.floor() as u32);
        b = b.max(v.ceil() as u32);
    }
    if r <= l || b <= t {
        return None;
    }
    Some((l, t, r - l, b - t))
}

impl Board {
    pub(super) fn selected_image(&self, block: &Block, cx: &Context<Self>) -> Option<String> {
        use base64::Engine;
        let img = self.slots.get(&block.id)?.view.read(cx).export_image()?;
        let size = img.size(0);
        let (w, h) = (size.width.0 as u32, size.height.0 as u32);
        let (left, top, width, height) = if block.marks.is_empty() {
            (0, 0, w, h)
        } else {
            crop_bounds(block, *self.frames.borrow().get(&block.id)?, w, h)?
        };
        let pixels = img.as_bytes(0)?;
        let mut crop = image::RgbaImage::from_fn(width, height, |x, y| {
            let at = (((y + top) * w + x + left) * 4) as usize;
            image::Rgba([pixels[at + 2], pixels[at + 1], pixels[at], pixels[at + 3]])
        });
        if width.max(height) > 1280 {
            let longest = width.max(height);
            crop = image::imageops::thumbnail(
                &crop,
                (width * 1280 / longest).max(1),
                (height * 1280 / longest).max(1),
            );
        }
        let mut out = std::io::Cursor::new(Vec::new());
        crop.write_to(&mut out, image::ImageFormat::Png).ok()?;
        Some(format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(out.into_inner())
        ))
    }
}

#[test]
fn crop_excludes_title_and_preserves_source_scale() {
    let block = Block {
        title: Some("Title".into()),
        marks: vec![vec![(25., 30.), (75., 70.)]],
        ..Default::default()
    };
    let frame = Space {
        right: 400.,
        bottom: 300.,
        ..Default::default()
    };
    assert_eq!(
        crop_bounds(&block, frame, 800, 400),
        Some((200, 120, 400, 240))
    );
}

// Some providers emit literal chart arrays even when asked for bindings.
// Only repair a unique, exact match from this turn or an explicitly selected
// table. Do not guess from totals, single values, or unrelated older blocks.
pub(super) fn bind_new_charts(canvas: &mut Canvas, reply: &Reply) -> Vec<String> {
    let before: HashSet<_> = reply.before.iter().collect();
    if !canvas
        .blocks
        .iter()
        .any(|b| b.kind == Kind::Chart && !before.contains(&b.id))
    {
        return vec![];
    }
    let mut grids = canvas.blocks.iter().filter(|b| {
        b.kind == Kind::Grid && (!before.contains(&b.id) || reply.message.selected.contains(&b.id))
    });
    let Some(grid) = grids.next() else {
        return vec![];
    };
    if grids.next().is_some() {
        return vec![];
    }
    let Ok(data) = serde_json::from_str::<Value>(agentix_blocks::unfenced(&grid.body)) else {
        return vec![];
    };
    let (Some(rows), Some(columns)) = (data["rows"].as_array(), data["columns"].as_array()) else {
        return vec![];
    };
    if rows.len() < 2 {
        return vec![];
    }
    let source = grid.id.clone();
    let reference = |values: &Value| -> Option<Value> {
        let values = values.as_array().filter(|v| v.len() == rows.len())?;
        let mut keys = columns
            .iter()
            .take(24)
            .filter_map(|col| col.as_str().or_else(|| col["id"].as_str()))
            .filter(|&key| {
                !key.contains('.')
                    && key != "*"
                    && !key.is_empty()
                    && rows
                        .iter()
                        .zip(values)
                        .all(|(r, v)| (v.is_string() || v.is_number()) && r.get(key) == Some(v))
            });
        let key = keys.next()?;
        if keys.next().is_some() {
            return None;
        }
        Some(json!({"$ref":format!("{source}.rows.*.{key}")}))
    };
    let mut changed = vec![];
    for block in canvas
        .blocks
        .iter_mut()
        .filter(|b| b.kind == Kind::Chart && !before.contains(&b.id))
    {
        let Ok(mut chart) = serde_json::from_str::<Value>(agentix_blocks::unfenced(&block.body))
        else {
            continue;
        };
        let Some(axis) = reference(&chart["x"]) else {
            continue;
        };
        let Some(series) = chart["series"].as_array_mut() else {
            continue;
        };
        let Some(refs) = series
            .iter()
            .map(|s| reference(&s["data"]))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        if refs.is_empty() {
            continue;
        }
        for (s, path) in series.iter_mut().zip(refs) {
            s["data"] = path;
        }
        chart["x"] = axis;
        block.body = chart.to_string();
        changed.push(block.id.clone());
    }
    changed
}

use crate::{shell::Shell, ui};
use agentix_blocks::theme;
use agentix_core::model::Kind;
use base64::Engine;
use gpui::{ClipboardEntry, Context, Div, Focusable, Image, ImageFormat, div, img, prelude::*, px};
use std::sync::Arc;
pub fn encode(image: &Image) -> String {
    let data = base64::engine::general_purpose::STANDARD.encode(&image.bytes);
    format!("data:{};base64,{data}", image.format.mime_type())
}
const TOOLS: [(&str, &str, &str); 7] = [
    (
        "Spreadsheet",
        "tabelle excel formel budget spreadsheet",
        "Erstelle ein Spreadsheet mit Formeln für ",
    ),
    (
        "Gantt",
        "gantt zeitplan projekt termine",
        "Plane als Gantt-Diagramm mit Abhängigkeiten: ",
    ),
    (
        "Globus",
        "globe globus reise flug route",
        "Visualisiere auf einem interaktiven Globus: ",
    ),
    (
        "Schaltung",
        "circuit schaltung strom widerstand",
        "Baue eine simulierbare Gleichstromschaltung für ",
    ),
    (
        "Whiteboard",
        "zeichnen whiteboard skizze",
        "Skizziere auf einem Whiteboard: ",
    ),
    (
        "Vergleich",
        "vergleich slider vorher nachher",
        "Erstelle einen Vorher/Nachher-Slider für ",
    ),
    (
        "Parallel",
        "parallel agenten",
        "/parallel Aufgabe A | Aufgabe B",
    ),
];
impl Shell {
    pub fn paste_images(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        let mut found = false;
        for entry in item.into_entries() {
            if let ClipboardEntry::Image(mut image) = entry {
                found = true;
                if self.board.read(cx).attachments.len() >= 4
                    || image.bytes.len() > 12 * 1024 * 1024
                {
                    self.notice = Some("Maximal vier Bilder mit je 12 MB".into());
                    break;
                }
                if !matches!(
                    image.format,
                    ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Webp | ImageFormat::Gif
                ) {
                    let Ok(decoded) = image::load_from_memory(&image.bytes) else {
                        self.notice = Some("Bildformat nicht unterstützt".into());
                        break;
                    };
                    let mut data = std::io::Cursor::new(Vec::new());
                    if decoded
                        .write_to(&mut data, image::ImageFormat::Png)
                        .is_err()
                    {
                        break;
                    }
                    image = Image::from_bytes(ImageFormat::Png, data.into_inner());
                }
                self.board.update(cx, |b, cx| {
                    b.attachments.push(Arc::new(image));
                    cx.notify();
                });
            }
        }
        if found {
            cx.notify()
        }
        found
    }
    pub fn attachment_row(&self, cx: &mut Context<Self>) -> Option<Div> {
        let images = &self.board.read(cx).attachments;
        if images.is_empty() {
            return None;
        }
        Some(
            div()
                .flex()
                .gap_2()
                .px_3()
                .pt_2()
                .children(images.iter().enumerate().map(|(i, im)| {
                    ui::button(("attachment", i))
                        .gap_1()
                        .rounded(px(9.))
                        .p_1()
                        .bg(theme::subtle())
                        .child(
                            img(im.clone())
                                .size(px(44.))
                                .rounded(px(6.))
                                .object_fit(gpui::ObjectFit::Cover),
                        )
                        .child(ui::icon("close", 13., theme::muted()))
                        .tooltip(ui::tooltip("Bild entfernen"))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.board.update(cx, |b, cx| {
                                if i < b.attachments.len() {
                                    b.attachments.remove(i);
                                    cx.notify();
                                }
                            })
                        }))
                })),
        )
    }
    pub fn smart_row(&self, cx: &mut Context<Self>) -> Option<Div> {
        let b = self.board.read(cx);
        let typed = self.input.read(cx).text().trim().to_owned();
        let lower = typed.to_lowercase();
        let q = lower.trim_start_matches('/');
        let mut chips: Vec<(String, String)> = vec![];
        let mut reference = None;
        if let Some((before, fragment)) = typed.rsplit_once('@')
            && !fragment.contains(' ')
        {
            for block in b
                .canvas
                .blocks
                .iter()
                .rev()
                .filter(|v| b.slots.contains_key(&v.id))
            {
                let title = block.title.as_deref().unwrap_or(&block.id);
                if title.to_lowercase().contains(&fragment.to_lowercase())
                    || block.id.contains(fragment)
                {
                    chips.push((
                        format!("@{}", title.chars().take(24).collect::<String>()),
                        format!("{before}[{}] ", block.id),
                    ));
                }
                if chips.len() == 3 {
                    break;
                }
            }
        } else if !typed.is_empty() {
            for (label, keys, prompt) in TOOLS {
                if (typed.starts_with('/') && keys.split_whitespace().any(|k| k.starts_with(q)))
                    || keys.split_whitespace().any(|k| lower.contains(k))
                {
                    chips.push((
                        label.into(),
                        if typed.starts_with('/') || label == "Parallel" {
                            prompt.into()
                        } else {
                            format!("{prompt}{typed}")
                        },
                    ));
                }
            }
        } else if !b.attachments.is_empty() {
            for (title, prompt) in [
                ("Bild analysieren", "Analysiere die angehängten Bilder."),
                (
                    "UI nachbauen",
                    "Baue das abgebildete Layout als responsive Design-Vorschau nach.",
                ),
                (
                    "Text erkennen",
                    "Extrahiere den Text als editierbares Dokument.",
                ),
            ] {
                chips.push((title.into(), prompt.into()))
            }
        } else if !b.busy() && b.selected.is_empty() && b.target.is_none()
            && let Some(block) = b.selected.last().and_then(|id| b.block(id)).or_else(|| {
                b.canvas
                    .blocks
                    .iter()
                    .rev()
                    .find(|v| b.slots.contains_key(&v.id) && !v.streaming)
            })
        {
            reference = Some(block.id.clone());
            let specific = match block.kind {
                Kind::Chart | Kind::Stats => (
                    "Daten anzeigen",
                    "Erstelle aus den Daten ein verknüpftes Spreadsheet.",
                ),
                Kind::Grid | Kind::Live => (
                    "Visualisieren",
                    "Visualisiere die Daten in einem passenden interaktiven Diagramm.",
                ),
                Kind::Map => (
                    "Auf Globus",
                    "Übertrage die Orte auf einen interaktiven Globus.",
                ),
                Kind::Scene => (
                    "Steuerung",
                    "Ergänze Regler für die wichtigsten Objektparameter.",
                ),
                Kind::Tool if block.body.contains("\"gantt\"") => (
                    "Kritischer Pfad",
                    "Prüfe den kritischen Pfad und zeige Engpässe.",
                ),
                Kind::Tool if block.body.contains("\"spreadsheet\"") => (
                    "Formeln prüfen",
                    "Prüfe alle Formeln und markiere Auffälligkeiten.",
                ),
                _ => (
                    "Vertiefen",
                    "Erkläre die wichtigsten Details an einem konkreten Beispiel.",
                ),
            };
            for (label, text) in [
                specific,
                (
                    "Zusammenfassen",
                    "Fasse die wichtigsten Punkte kurz zusammen.",
                ),
                ("Nächste Schritte", "Leite konkrete nächste Schritte ab."),
            ] {
                chips.push((label.into(), text.into()))
            }
        }
        if chips.is_empty() {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .justify_center()
                .text_size(px(12.))
                .children(
                    chips
                        .into_iter()
                        .take(7)
                        .enumerate()
                        .map(|(i, (label, text))| {
                            let id = reference.clone();
                            ui::button(("smart", i))
                                .child(label)
                                .rounded(px(12.))
                                .border_1()
                                .border_color(theme::border())
                                .bg(theme::surface())
                                .text_color(theme::muted())
                                .hover(|b| b.text_color(theme::accent()))
                                .px_2()
                                .py_1()
                                .on_click(cx.listener(move |s, _, window, cx| {
                                    if let Some(id) = &id {
                                        s.board.update(cx, |b, cx| {
                                            if !b.selected.contains(id) {
                                                b.select(id, false, cx)
                                            }
                                        });
                                    }
                                    s.input.update(cx, |f, cx| f.set_text(&text, cx));
                                    window.focus(&s.input.focus_handle(cx), cx);
                                    cx.notify();
                                }))
                        }),
                ),
        )
    }
}

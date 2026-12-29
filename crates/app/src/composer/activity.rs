//! A single unobtrusive activity line beside the draft.

use crate::board::Board;
use agentix_blocks::theme;
use agentix_core::model::Kind;
use gpui::{Animation, AnimationExt, div, prelude::*, px, relative};
use std::{f32::consts::TAU, time::Duration};

/// Never put a tool argument, a code fragment or reasoning text in the composer.
/// The stream tells us the phase and the native parser tells us the block kind.
fn captions(event: &str, writing: Option<Kind>) -> &'static [&'static str] {
    match event {
        "Denkt nach" => &[
            "Denkt nach",
            "Ordnet die Anfrage ein",
            "Wägt Möglichkeiten ab",
            "Entwickelt einen Ansatz",
        ],
        "Schreibt" | "Schreibt auf den Canvas" => match writing {
            Some(Kind::Chart) => &["Erstellt ein Diagramm"],
            Some(Kind::Stats) => &["Stellt Kennzahlen dar"],
            Some(Kind::Image | Kind::Svg) => &["Gestaltet eine Grafik"],
            Some(Kind::Grid) => &["Erstellt eine Tabelle"],
            Some(Kind::Form) => &["Erstellt ein Formular"],
            Some(Kind::Comparison | Kind::Variants) => &["Vergleicht Optionen"],
            Some(Kind::Live) => &["Richtet Live-Daten ein"],
            Some(Kind::Kanban | Kind::Timeline | Kind::Calendar) => &["Strukturiert den Plan"],
            Some(Kind::Mindmap | Kind::Flowchart) => &["Verknüpft Elemente"],
            Some(Kind::Map) => &["Erstellt eine Karte"],
            Some(Kind::Scene) => &["Baut die 3D-Szene auf"],
            Some(Kind::Simulation) => &["Erstellt eine Simulation"],
            Some(Kind::Widget) => &["Erstellt ein Widget"],
            Some(Kind::Tool) => &["Erstellt ein Werkzeug"],
            Some(Kind::Iframe) => &["Erstellt eine Vorschau"],
            Some(Kind::Text) | None => &[
                "Schreibt die Antwort",
                "Gestaltet den Canvas",
                "Ergänzt Details",
                "Schreibt weiter",
            ],
        },
        "Verbindet sich neu" => &["Verbindet sich neu"],
        "Fasst den Verlauf zusammen" => &["Verdichtet den Verlauf"],
        "Zeichnet ein Bild" => &["Zeichnet ein Bild"],
        "Übermittelt Nachricht" => &["Sendet die Nachricht"],
        "Nachricht übermittelt" => &["Nachricht übermittelt"],
        s if s.starts_with("Sucht im Web") => &["Sucht im Web"],
        s if s.starts_with("Durchsucht Dateien") => &["Durchsucht Dateien"],
        s if s.starts_with("Liest") => &["Liest eine Quelle"],
        _ => &["Arbeitet an der Antwort"],
    }
}

pub(super) fn render(board: &Board) -> Option<impl IntoElement + use<>> {
    let event = board.activity.as_deref()?;
    let writing = board
        .canvas
        .blocks
        .iter()
        .rev()
        .find(|b| b.streaming)
        .map(|b| b.kind);
    let labels = captions(event, writing);
    let turn = board.turn;
    let start = turn.saturating_sub(1) % labels.len();
    // Reserve a stable width so label changes never rewrap a draft or move its caret.
    // GPUI freezes repeating animations at their first frame under reduced motion.
    let clock = Animation::new(Duration::from_secs(6 * labels.len() as u64))
        .repeat()
        .with_max_fps(24.);
    Some(
        div()
            .flex()
            .flex_none()
            .w(px(182.))
            .max_w(relative(0.44))
            .h(px(22.))
            .items_center()
            .justify_end()
            .text_size(px(12.))
            .text_color(theme::muted())
            .with_animation(("composer-activity", turn), clock, move |line, t| {
                let phase = t * labels.len() as f32;
                let label = labels[(start + phase as usize) % labels.len()];
                let dots = (0..3).map(|i| {
                    let wave = (TAU * (phase * 4. - i as f32 * 0.16)).sin();
                    div()
                        .size(px(4.))
                        .rounded_full()
                        .bg(theme::accent().opacity(0.66 + wave * 0.32))
                });
                line.child(div().min_w_0().truncate().child(label)).child(
                    div()
                        .flex()
                        .flex_none()
                        .ml(px(8.))
                        .gap(px(3.))
                        .children(dots),
                )
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_follow_the_active_phase_and_never_echo_tool_input() {
        assert!(captions("Denkt nach", None).len() > 2);
        assert!(captions("Schreibt", None).len() > 2);
        assert_eq!(
            captions("Schreibt", Some(Kind::Scene)),
            ["Baut die 3D-Szene auf"]
        );
        assert_eq!(
            captions("Denkt nach", Some(Kind::Scene)),
            captions("Denkt nach", None)
        );
        for event in [
            "Sucht im Web: secret",
            "Durchsucht Dateien: secret",
            "Liest secret",
            "secret",
        ] {
            assert!(!captions(event, None).join(" ").contains("secret"));
        }
    }
}

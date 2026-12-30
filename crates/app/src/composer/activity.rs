//! One live, privacy-safe description shared by the composer and canvas cursors.

use crate::board::{Board, WorkingAgent};
use agentix_blocks::theme;
use agentix_core::{agent::Provider, model::Kind};
use gpui::{Animation, AnimationExt, Hsla, div, prelude::*, px, relative};
use std::{f32::consts::TAU, time::Duration};

pub(crate) fn tint(agent: &WorkingAgent) -> Hsla {
    match agent.lane {
        1 => return theme::good(),
        2 => return gpui::rgb(if theme::is_dark() { 0xc4a7ff } else { 0x7c3aed }).into(),
        3 => return gpui::rgb(if theme::is_dark() { 0x5edce5 } else { 0x007580 }).into(),
        _ => {}
    }
    match agent.provider {
        Provider::Claude => theme::provider_claude(),
        Provider::Codex => theme::provider_codex(),
    }
}

/// Never echo CLI tool arguments, search terms or reasoning. Change the
/// description on an actual phase transition, not on a timer.
pub(crate) fn caption(agent: &WorkingAgent) -> &'static str {
    match agent.event.as_str() {
        "Denkt nach" => "Denkt nach",
        "Schreibt" | "Schreibt auf den Canvas" => match (agent.kind, agent.editing) {
            (Some(Kind::Chart), true) => "Ändert das Diagramm",
            (Some(Kind::Grid), true) => "Ändert die Tabelle",
            (Some(Kind::Text), true) => "Überarbeitet den Text",
            (Some(_), true) => "Bearbeitet den Block",
            (Some(Kind::Chart), _) => "Erstellt ein Diagramm",
            (Some(Kind::Stats), _) => "Stellt Kennzahlen dar",
            (Some(Kind::Image | Kind::Svg), _) => "Gestaltet eine Grafik",
            (Some(Kind::Grid), _) => "Erstellt eine Tabelle",
            (Some(Kind::Form), _) => "Erstellt ein Formular",
            (Some(Kind::Comparison | Kind::Variants), _) => "Vergleicht Optionen",
            (Some(Kind::Live), _) => "Richtet Live-Daten ein",
            (Some(Kind::Kanban | Kind::Timeline | Kind::Calendar), _) => "Strukturiert den Plan",
            (Some(Kind::Mindmap | Kind::Flowchart), _) => "Verknüpft Elemente",
            (Some(Kind::Map), _) => "Erstellt eine Karte",
            (Some(Kind::Scene), _) => "Baut die 3D-Szene auf",
            (Some(Kind::Simulation), _) => "Erstellt eine Simulation",
            (Some(Kind::Widget), _) => "Erstellt ein Widget",
            (Some(Kind::Tool), _) => "Erstellt ein Werkzeug",
            (Some(Kind::Iframe), _) => "Erstellt eine Vorschau",
            (Some(Kind::Text), _) => "Schreibt einen Text",
            (None, _) => "Schreibt die Antwort",
        },
        "Verbindet sich neu" => "Verbindet sich neu",
        "Fasst den Verlauf zusammen" => "Verdichtet den Verlauf",
        "Zeichnet ein Bild" => "Zeichnet ein Bild",
        "Übermittelt Nachricht" => "Sendet die Nachricht",
        "Nachricht übermittelt" => "Nachricht übermittelt",
        s if s.starts_with("Sucht im Web") => "Sucht im Web",
        s if s.starts_with("Durchsucht Dateien") => "Durchsucht Dateien",
        s if s.starts_with("Liest") => "Liest eine Quelle",
        _ => "Arbeitet an der Antwort",
    }
}

pub(super) fn render(board: &Board) -> Option<impl IntoElement + use<>> {
    let agents = board.working();
    let agent = agents.first()?;
    let label = if agents.len() > 1 {
        format!("{} Agenten arbeiten", agents.len())
    } else {
        caption(agent).to_owned()
    };
    let color = tint(agent);
    // Reserve a stable width so label changes never rewrap a draft or move its caret.
    // GPUI freezes repeating animations at their first frame under reduced motion.
    let clock = Animation::new(Duration::from_millis(1450))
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
            .with_animation(("composer-activity", board.turn), clock, move |line, t| {
                let dots = (0..3).map(|i| {
                    let wave = (TAU * (t - i as f32 * 0.16)).sin();
                    div()
                        .size(px(4.))
                        .rounded_full()
                        .bg(color.opacity(0.66 + wave * 0.32))
                });
                line.child(div().min_w_0().truncate().child(label.clone()))
                    .child(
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
        let mut agent = WorkingAgent {
            provider: Provider::Claude,
            lane: 0,
            parallel: false,
            focus: None,
            event: "Schreibt".into(),
            kind: Some(Kind::Grid),
            editing: false,
        };
        assert_eq!(caption(&agent), "Erstellt eine Tabelle");
        agent.editing = true;
        assert_eq!(caption(&agent), "Ändert die Tabelle");
        agent.event = "Denkt nach".into();
        assert_eq!(caption(&agent), "Denkt nach");
        for event in [
            "Sucht im Web: secret",
            "Durchsucht Dateien: secret",
            "Liest secret",
            "secret",
        ] {
            agent.event = event.into();
            assert!(!caption(&agent).contains("secret"));
        }
    }
}

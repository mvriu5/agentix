//! The text field at the bottom and everything that hangs on it.

use crate::{board::Board, menus::Menu, shell::Shell, ui};
use agentix_blocks::theme;
use agentix_core::agent::Status;
use gpui::{
    Animation, AnimationExt, Context, Div, Focusable, FontWeight, MouseButton, Stateful, Window,
    canvas, div, prelude::*, pulsating_between, px, white,
};
use std::time::Duration;

const WIDTH: f32 = 720.;
const BOTTOM: f32 = 20.;
/// Distance from the lower edge to the top of the agent pill, for its menu.
pub const PILL_TOP: f32 = BOTTOM + 46.;

const EXAMPLES: [(&str, &str); 3] = [
    (
        "Interaktiver Rechner",
        "Baue einen Projektkostenrechner mit Tagessatz, einem Regler für Arbeitstage und einem Rabatt. Verknüpfe die Eingaben mit der Gesamtsumme und einem Diagramm.",
    ),
    (
        "Projekt planen",
        "Plane einen Website-Launch als Kanban mit Aufgaben zum Verschieben. Ergänze daneben eine Zeitleiste mit den Meilensteinen.",
    ),
    (
        "3D-Modell erkunden",
        "Erstelle ein drehbares 3D-Modell mit einer Sonne und drei kreisenden Planeten. Erkläre daneben die Umlaufzeiten.",
    ),
];

pub fn width(window: &Window) -> f32 {
    (f32::from(window.viewport_size().width) - 48.).min(WIDTH)
}

impl Shell {
    pub fn composer(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let covered = self.covered.clone();
        let view = self.canvas.clone();
        // Tells the canvas how much room to leave at its end.
        let measure = canvas(
            move |bounds, _, cx| {
                let height = f32::from(bounds.size.height) + BOTTOM + 32.;
                if (covered.replace(height) - height).abs() > 0.5 {
                    cx.defer(move |cx| view.update(cx, |_, cx| cx.notify()));
                }
            },
            |_, _, _, _| {},
        );
        div()
            .absolute()
            .bottom_0()
            .left_0()
            .w_full()
            .flex()
            .justify_center()
            .pb(px(BOTTOM))
            .child(
                div()
                    .relative()
                    .w(px(width(window)))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(measure.absolute().size_full())
                    .when_some(self.notice.clone(), |d, msg| {
                        d.child(
                            ui::button("notice")
                                .bg(theme::surface())
                                .p_2()
                                .rounded_lg()
                                .child(msg)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.notice = None;
                                    cx.notify();
                                })),
                        )
                    })
                    .children(self.notices(cx))
                    .child(self.field(cx)),
            )
    }

    fn field(&self, cx: &mut Context<Self>) -> Div {
        div()
            .occlude()
            .flex()
            .flex_col()
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .rounded(px(18.))
            .shadow(ui::shadow())
            // The whole box is the text field, not just the line inside.
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|shell, _, window, cx| {
                    window.focus(&shell.input.focus_handle(cx), cx);
                    window.prevent_default();
                }),
            )
            .children(self.selection_chip(cx))
            .child(
                div()
                    .px(px(18.))
                    .pt(px(14.))
                    .pb(px(8.))
                    .child(self.input.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.))
                    .pb(px(8.))
                    .child(self.pill(cx))
                    .child({
                        let row = div().flex().items_center().gap(px(6.));
                        #[cfg(windows)]
                        let row = row.child(self.microphone(cx));
                        row.child(self.send_button(cx))
                    }),
            )
    }

    fn selection_chip(&self, cx: &mut Context<Self>) -> Option<Div> {
        let board = self.board.read(cx);
        let label = match board.selected.as_slice() {
            [] => return None,
            [id] => {
                let title = board.block(id).and_then(|block| block.title.clone());
                title.unwrap_or_else(|| "1 Block".into())
            }
            many => format!("{} Blöcke", many.len()),
        };
        let chip = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .max_w_full()
            .h(px(26.))
            .pl(px(10.))
            .pr(px(3.))
            .rounded(px(8.))
            .bg(theme::accent().opacity(0.09))
            .text_color(theme::accent())
            .text_size(px(13.))
            .child(div().truncate().child(label))
            .child(
                ui::button("clear-selection")
                    .flex_none()
                    .size(px(20.))
                    .justify_center()
                    .rounded(px(6.))
                    .hover(|el| el.bg(theme::accent().opacity(0.12)))
                    .child(ui::icon("close", 12., theme::accent()))
                    .tooltip(ui::tooltip("Auswahl aufheben (Esc)"))
                    .on_click(cx.listener(|shell, _, _, cx| {
                        shell.board.update(cx, Board::deselect);
                    })),
            );
        Some(div().flex().px(px(12.)).pt(px(12.)).child(chip))
    }

    fn pill(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let prefs = self.prefs.read(cx);
        let provider = prefs.settings.provider;
        let ready = match prefs.agents.get(&provider) {
            Some(agent) => matches!(agent.status, Status::Ready { .. }),
            None => true,
        };
        ui::button("agent")
            .h(px(30.))
            .px(px(10.))
            .gap(px(6.))
            .rounded(px(10.))
            .when(matches!(self.menu, Menu::Agents), |el| {
                el.bg(theme::subtle())
            })
            .hover(|el| el.bg(theme::subtle()))
            .text_size(px(13.))
            .text_color(theme::muted())
            .when(!ready, |el| {
                el.child(div().size(px(6.)).rounded_full().bg(theme::bad()))
            })
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::text())
                    .child(provider.name()),
            )
            .children(prefs.model_name())
            .child(ui::icon("chevron", 13., theme::muted()))
            .tooltip(ui::tooltip("Agent, Modell und Ordner"))
            .on_click(cx.listener(|shell, _, _, cx| shell.toggle_agents(cx)))
    }

    fn send_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let busy = self.board.read(cx).busy();
        let empty = self.input.read(cx).text().trim().is_empty();
        // With text there is something to queue, so the button sends.
        let stops = busy && empty;
        let (id, icon, tip) = if stops {
            ("stop", "stop", "Stoppen")
        } else if busy {
            ("send", "send", "Danach senden (Enter)")
        } else {
            ("send", "send", "Senden (Enter)")
        };
        let enabled = stops || !empty;
        let color = if enabled {
            theme::text()
        } else {
            theme::border()
        };
        ui::button(id)
            .flex_none()
            .size(px(32.))
            .justify_center()
            .rounded_full()
            .bg(color)
            .when(enabled, |el| {
                el.hover(|el| el.bg(theme::text().opacity(0.85)))
            })
            .when(!enabled, |el| el.cursor_default())
            .child(ui::icon(icon, 16., white()))
            .tooltip(ui::tooltip(tip))
            .on_click(cx.listener(move |shell, _, window, cx| {
                if stops {
                    shell.board.update(cx, Board::stop);
                } else {
                    shell.submit(cx);
                }
                window.focus(&shell.input.focus_handle(cx), cx);
            }))
    }

    /// Quiet lines above the field: examples, what the agent does, errors, the queue.
    fn notices(&self, cx: &mut Context<Self>) -> Option<Div> {
        let board = self.board.read(cx);
        let mut lines = vec![];
        if let Some(failure) = &board.failure {
            let again = failure.message.is_some();
            let retry = cx.listener(|shell, _, _, cx| shell.board.update(cx, Board::retry));
            let dismiss = cx.listener(|shell, _, _, cx| {
                shell.board.update(cx, |board, cx| {
                    board.failure = None;
                    cx.notify();
                });
            });
            let line = notice()
                .child(ui::icon("alert", 14., theme::bad()))
                .child(div().min_w_0().py(px(4.)).child(failure.text.clone()))
                .when(again, |el| {
                    el.child(
                        ui::button("retry")
                            .flex_none()
                            .px(px(6.))
                            .h(px(22.))
                            .rounded(px(6.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::text())
                            .hover(|el| el.bg(theme::subtle()))
                            .child("Erneut versuchen")
                            .on_click(retry),
                    )
                })
                .child(close("dismiss", "Ausblenden").on_click(dismiss));
            lines.push(line);
        }
        if let Some(activity) = &board.activity {
            let pulse = Animation::new(Duration::from_millis(1800))
                .repeat()
                .with_easing(pulsating_between(0.35, 1.))
                .with_max_fps(30.);
            let dot = div()
                .flex_none()
                .size(px(6.))
                .mx(px(4.))
                .rounded_full()
                .bg(theme::accent())
                .with_animation("pulse", pulse, |el, t| el.opacity(t));
            let text = div().min_w_0().truncate().child(activity.clone());
            lines.push(notice().child(dot).child(text));
        }
        for (at, message) in board.queue.iter().enumerate() {
            let text = message.text.lines().next().unwrap_or_default().to_owned();
            let remove = cx.listener(move |shell, _, _, cx| {
                shell.board.update(cx, |board, cx| {
                    board.queue.remove(at);
                    cx.notify();
                });
            });
            let text = div()
                .min_w_0()
                .truncate()
                .text_color(theme::text())
                .child(text);
            lines.push(
                notice()
                    .child(ui::icon("clock", 14., theme::muted()))
                    .child(div().flex_none().child("Danach:"))
                    .child(text)
                    .child(close(("unqueue", at), "Nicht senden").on_click(remove)),
            );
        }
        if lines.is_empty() {
            return self.examples(cx);
        }
        let list = div().flex().flex_col().items_start().gap(px(4.));
        Some(list.children(lines))
    }

    fn examples(&self, cx: &mut Context<Self>) -> Option<Div> {
        let board = self.board.read(cx);
        if !board.canvas.blocks.is_empty() || !self.input.read(cx).text().is_empty() {
            return None;
        }
        let chips = EXAMPLES.iter().enumerate().map(|(at, (label, text))| {
            ui::button(("example", at))
                .h(px(30.))
                .px(px(11.))
                .rounded(px(10.))
                .border_color(theme::border())
                .bg(theme::surface())
                .hover(|el| el.bg(theme::subtle()).text_color(theme::text()))
                .child(*label)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.input.update(cx, |input, cx| input.set_text(text, cx));
                    window.focus(&shell.input.focus_handle(cx), cx);
                }))
        });
        let row = div()
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(8.))
            .pb(px(4.))
            .text_size(px(13.))
            .text_color(theme::muted())
            .children(chips);
        Some(row)
    }
}

/// One line. Its background keeps it readable above blocks.
fn notice() -> Div {
    div()
        .occlude()
        .flex()
        .items_center()
        .gap(px(6.))
        .max_w_full()
        .min_h(px(28.))
        .px(px(10.))
        .ml(px(8.))
        .rounded(px(9.))
        .bg(theme::surface().opacity(0.94))
        .text_size(px(13.))
        .text_color(theme::muted())
}

fn close(id: impl Into<gpui::ElementId>, tip: &'static str) -> Stateful<Div> {
    ui::button(id)
        .flex_none()
        .size(px(22.))
        .justify_center()
        .rounded(px(6.))
        .hover(|el| el.bg(theme::subtle()))
        .child(ui::icon("close", 12., theme::muted()))
        .tooltip(ui::tooltip(tip))
}

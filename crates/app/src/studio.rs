use crate::{menus::Menu, shell::Shell, ui};
use agentix_blocks::theme;
use gpui::{Context, Div, Focusable, Window, div, prelude::*, px};

impl Shell {
    fn auto_layout(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.board.read(cx).busy() {
            return;
        }
        self.tools = false;
        self.board.update(cx, crate::board::Board::auto_layout);
        self.canvas.update(cx, |view, cx| {
            view.fit_layout = true;
            cx.notify();
        });
        w.focus(&self.canvas.focus_handle(cx), cx);
        cx.notify();
    }

    fn slides(&self, cx: &Context<Self>) -> Vec<String> {
        let b = self.board.read(cx);
        let frames = b.frames.borrow();
        let mut ids: Vec<_> = b
            .canvas
            .blocks
            .iter()
            .filter(|b1| b.slots.contains_key(&b1.id))
            .map(|b| b.id.clone())
            .collect();
        ids.sort_by(|a, b| match (frames.get(a), frames.get(b)) {
            (Some(a), Some(b)) => a.top.total_cmp(&b.top).then(a.left.total_cmp(&b.left)),
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            _ => std::cmp::Ordering::Equal,
        });
        ids
    }
    pub fn advance(&mut self, step: isize, w: &mut Window, cx: &mut Context<Self>) {
        let ids = self.slides(cx);
        let current = self
            .canvas
            .read(cx)
            .slide
            .as_ref()
            .or_else(|| self.board.read(cx).selected.last());
        let at = ids
            .iter()
            .position(|id| Some(id) == current)
            .unwrap_or_default()
            .saturating_add_signed(step);
        let Some(id) = ids.get(at) else {
            return;
        };
        #[cfg(windows)]
        {
            self.recording = None;
        }
        self.tools = false;
        self.menu = Menu::None;
        self.canvas
            .update(cx, |v, cx| v.present(Some(id.clone()), cx));
        w.focus(&self.canvas.focus_handle(cx), cx);
        cx.notify();
    }
    pub fn end_show(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.canvas.update(cx, |v, cx| v.present(None, cx));
        w.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }
    pub fn show_controls(&self, cx: &mut Context<Self>) -> Div {
        let ids = self.slides(cx);
        let at = ids
            .iter()
            .position(|id| Some(id) == self.canvas.read(cx).slide.as_ref())
            .map_or(0, |i| i + 1);
        div()
            .absolute()
            .bottom(px(18.))
            .w_full()
            .flex()
            .justify_center()
            .child(
                ui::popover()
                    .flex_row()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        ui::button("prev")
                            .p_1()
                            .child("←")
                            .on_click(cx.listener(|s, _, w, cx| s.advance(-1, w, cx))),
                    )
                    .child(format!("{at} / {}", ids.len()))
                    .child(
                        ui::button("next")
                            .p_1()
                            .child("→")
                            .on_click(cx.listener(|s, _, w, cx| s.advance(1, w, cx))),
                    )
                    .child(
                        ui::button("exit")
                            .p_1()
                            .child("Beenden · Esc")
                            .on_click(cx.listener(|s, _, w, cx| s.end_show(w, cx))),
                    ),
            )
    }
    pub fn studio(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let bottom = if w.viewport_size().width < px(845.) {
            self.covered.get().max(120.) - 18.
        } else {
            20.
        };
        let mut panel = div()
            .absolute()
            .bottom(px(bottom))
            .left(px(16.))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.));
        let b = self.board.read(cx);
        if b.slots.is_empty() {
            return panel;
        }
        if self.tools {
            let selected = !b.selected.is_empty();
            let mut menu = ui::popover().w(px(224.));
            for (i, label) in ["Alles einpassen", "Auswahl fokussieren", "Präsentieren"]
                .into_iter()
                .enumerate()
            {
                if i == 1 && !selected {
                    continue;
                }
                menu = menu.child(
                    ui::button(("action", i))
                        .p_2()
                        .rounded_md()
                        .hover(|d| d.bg(theme::subtle()))
                        .child(label)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.tools = false;
                            if i == 2 {
                                s.advance(0, w, cx);
                            } else {
                                s.canvas.update(cx, |v, cx| v.focus_blocks(i == 1, cx));
                                cx.notify();
                            }
                        })),
                );
            }
            for only in [false, true] {
                if only && !selected {
                    continue;
                }
                let mut row = div().flex().gap(px(6.));
                for (i, ext) in ["html", "png", "pdf"].into_iter().enumerate() {
                    row = row.child(
                        ui::button(("export", i + 3 * only as usize))
                            .rounded_md()
                            .p_2()
                            .hover(|d| d.bg(theme::border()))
                            .bg(theme::subtle())
                            .child(ext.to_uppercase())
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.tools = false;
                                s.export(ext, only, cx);
                                cx.notify();
                            })),
                    );
                }
                menu = menu
                    .child(ui::separator())
                    .child(ui::heading(if only {
                        "Auswahl exportieren"
                    } else {
                        "Canvas exportieren"
                    }))
                    .child(row);
            }
            let available = (f32::from(w.viewport_size().height) - bottom - 124.).max(96.);
            panel = panel.child(
                menu.id("studio-actions")
                    .max_h(px(available))
                    .overflow_y_scroll(),
            );
        }
        let busy = b.busy();
        panel.child(
            ui::popover()
                .gap(px(2.))
                .child(
                    ui::icon_button(
                        "auto-layout",
                        "auto-layout",
                        if busy {
                            "Auto-Layout nach der Antwort verfügbar"
                        } else {
                            "Auto-Layout · Alle Blöcke anordnen und einpassen"
                        },
                    )
                    .debug_selector(|| "auto-layout".into())
                    .when(busy, |button| button.opacity(0.45).cursor_default())
                    .when(!busy, |button| {
                        button.on_click(cx.listener(|s, _, w, cx| {
                            s.auto_layout(w, cx);
                        }))
                    }),
                )
                .child(
                    ui::icon_button("studio", "tools", "Ansicht, Präsentation und Export")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.tools = !s.tools;
                            cx.notify();
                        })),
                ),
        )
    }
}

//! Opens, renames and deletes saved canvases.

use super::{Menu, appear, row};
use crate::{
    board::Board,
    input::{Input, InputEvent},
    shell::Shell,
    store::Entry,
    ui,
};
use agentix_blocks::theme;
use gpui::{
    AnyElement, Context, Entity, Focusable, FontWeight, SharedString, Subscription, Window, div,
    prelude::*, px, white,
};

const UNTITLED: &str = "Ohne Titel";

#[derive(Default)]
pub struct Canvases {
    entries: Vec<Entry>,
    special: Row,
    error: Option<String>,
}

/// The one row that shows something other than its title.
#[derive(Default)]
enum Row {
    #[default]
    None,
    Rename {
        id: String,
        input: Entity<Input>,
        _enter: Subscription,
    },
    Delete(String),
}

impl Shell {
    pub fn toggle_canvases(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.menu, Menu::Canvases(_)) {
            self.close_menu(window, cx);
        } else {
            self.list_canvases(None, cx);
        }
    }

    /// Shows the menu with fresh entries. Unsaved changes are written first.
    fn list_canvases(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        for board in self.boards() {
            board.update(cx, |board, _| board.flush());
        }
        self.menu = Menu::Canvases(Canvases {
            entries: self.prefs.read(cx).store.list(),
            special: Row::None,
            error,
        });
        cx.notify();
    }

    pub(super) fn canvases(
        &self,
        menu: &Canvases,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let height = f32::from(window.viewport_size().height) - 120.;
        let rows: Vec<_> = menu
            .entries
            .iter()
            .enumerate()
            .map(|(at, entry)| self.canvas_row(at, entry, &menu.special, cx))
            .collect();
        let shortcut = div()
            .ml_auto()
            .text_size(px(12.))
            .text_color(theme::muted())
            .child("Strg+N");
        let new = row("new-canvas")
            .child(ui::icon("plus", 14., theme::muted()))
            .child("Neuer Canvas")
            .child(shortcut)
            .on_click(cx.listener(|shell, _, window, cx| shell.open(None, window, cx)));
        let popover = ui::popover()
            .absolute()
            .top(px(0.))
            .left(px(8.))
            .w(px(320.))
            .child(new)
            .children(menu.error.clone().map(|error| {
                div()
                    .px(px(8.))
                    .py(px(6.))
                    .text_color(theme::bad())
                    .child(error)
            }))
            .when(!rows.is_empty(), |el| {
                el.child(ui::separator()).child(
                    div()
                        .id("canvases")
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .max_h(px(height.clamp(120., 420.)))
                        .overflow_y_scroll()
                        .children(rows),
                )
            });
        appear("canvases-menu", popover)
    }

    fn canvas_row(
        &self,
        at: usize,
        entry: &Entry,
        special: &Row,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = entry.id.clone();
        match special {
            Row::Rename { id: i, input, .. } if *i == id => {
                return div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .w_full()
                    .h(px(32.))
                    .px(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme::accent())
                    .child(input.clone())
                    .into_any_element();
            }
            Row::Delete(i) if *i == id => return self.delete_row(id, cx),
            _ => {}
        }
        let current = self.board.read(cx).id == id;
        let busy = |b: &Entity<Board>| b.read(cx).id == id && b.read(cx).busy();
        let working = self.boards().any(busy);
        let title = entry.title.clone().unwrap_or_else(|| UNTITLED.into());
        let group = SharedString::from(format!("canvas-{at}"));
        let (rename, delete) = (entry.clone(), id.clone());
        let rename = cx.listener(move |shell, _, window, cx| {
            cx.stop_propagation();
            shell.start_rename(&rename, window, cx);
        });
        let delete = cx.listener(move |shell, _, _, cx| {
            cx.stop_propagation();
            shell.set_row(Row::Delete(delete.clone()), cx);
        });
        let actions = div()
            .flex()
            .flex_none()
            .opacity(0.)
            .group_hover(group.clone(), |el| el.opacity(1.))
            .child(ui::icon_button(("rename", at), "pencil", "Umbenennen").on_click(rename))
            .child(ui::icon_button(("delete", at), "trash", "Löschen").on_click(delete));
        row(("canvas", at))
            .group(group)
            .flex_none()
            .pr(px(3.))
            .when(current, |el| el.bg(theme::subtle()))
            .when(working, |el| {
                let dot = div().flex_none().size(px(6.)).rounded_full();
                el.child(dot.bg(theme::accent()))
            })
            .child(div().flex_1().min_w_0().truncate().child(title))
            .child(actions)
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.open(Some(id.clone()), window, cx);
            }))
            .into_any_element()
    }

    fn delete_row(&self, id: String, cx: &mut Context<Self>) -> AnyElement {
        let action = |name: &'static str| {
            ui::button(name)
                .h(px(24.))
                .px(px(8.))
                .rounded(px(6.))
                .font_weight(FontWeight::MEDIUM)
        };
        let keep = action("keep")
            .hover(|el| el.bg(theme::subtle()))
            .child("Abbrechen")
            .on_click(cx.listener(|shell, _, _, cx| shell.set_row(Row::None, cx)));
        let confirm = action("confirm-delete")
            .bg(theme::bad())
            .text_color(white())
            .hover(|el| el.bg(theme::bad().opacity(0.88)))
            .child("Löschen")
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.delete_canvas(&id, window, cx);
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(px(32.))
            .pl(px(9.))
            .pr(px(4.))
            .gap(px(4.))
            .child(div().flex_1().child("Endgültig löschen?"))
            .child(keep)
            .child(confirm)
            .into_any_element()
    }

    fn set_row(&mut self, special: Row, cx: &mut Context<Self>) {
        if let Menu::Canvases(menu) = &mut self.menu {
            menu.special = special;
            cx.notify();
        }
    }

    fn start_rename(&mut self, entry: &Entry, window: &mut Window, cx: &mut Context<Self>) {
        let title = entry.title.clone().unwrap_or_default();
        let input = cx.new(|cx| {
            let mut input = Input::new(UNTITLED, false, cx);
            input.set_text(&title, cx);
            input.select_everything(cx);
            input
        });
        window.focus(&input.focus_handle(cx), cx);
        let id = entry.id.clone();
        let enter = cx.subscribe_in(&input, window, move |shell, input, event, window, cx| {
            if let InputEvent::Submit = event {
                let title = input.read(cx).text().to_owned();
                window.focus(&shell.input.focus_handle(cx), cx);
                shell.rename_canvas(&id, &title, cx);
            }
        });
        let special = Row::Rename {
            id: entry.id.clone(),
            input,
            _enter: enter,
        };
        self.set_row(special, cx);
    }

    fn rename_canvas(&mut self, id: &str, title: &str, cx: &mut Context<Self>) {
        let open = self.boards().find(|board| board.read(cx).id == id).cloned();
        let mut failed = None;
        if let Some(board) = open {
            board.update(cx, |board, cx| board.rename(title, cx));
        } else {
            let store = self.prefs.read(cx).store.clone();
            if let Some(mut document) = store.load(id) {
                let title = title.trim();
                document.canvas.title = (!title.is_empty()).then(|| title.to_owned());
                failed = store.save(id, store.version(), &document).err();
            }
        }
        let error = failed.map(|error| format!("Umbenennen fehlgeschlagen: {error}"));
        self.list_canvases(error, cx);
    }

    fn delete_canvas(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let result = self.prefs.read(cx).store.delete(id);
        if result.is_ok() {
            self.forget(id, window, cx);
        }
        let error = result.err();
        let error = error.map(|error| format!("Löschen fehlgeschlagen: {error}"));
        self.list_canvases(error, cx);
    }

    /// Shows the first row as if one of its buttons had been clicked.
    #[cfg(debug_assertions)]
    pub fn debug_row(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Menu::Canvases(menu) = &self.menu else {
            return;
        };
        match menu.entries.first().cloned() {
            Some(entry) if name == "rename" => self.start_rename(&entry, window, cx),
            Some(entry) => self.set_row(Row::Delete(entry.id), cx),
            None => {}
        }
    }
}

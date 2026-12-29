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
    pub open: bool,
    progress: f32,
    last: Option<std::time::Instant>,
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
}

impl Canvases {
    pub fn animate(&mut self) {
        self.last = Some(std::time::Instant::now());
    }
    pub fn width(&self) -> f32 {
        let x = self.progress;
        x * x * (3. - 2. * x) * 260.
    }
}
impl Shell {
    pub fn toggle_canvases(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(window, cx);
        self.sidebar.open = !self.sidebar.open;
        self.sidebar.animate();
        if self.sidebar.open {
            self.list_canvases(None, cx);
        }
        cx.notify();
    }
    pub fn sidebar_width(&mut self, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let side = &mut self.sidebar;
        let target = if side.open { 1. } else { 0. };
        if cx.reduce_motion() {
            side.progress = target;
        }
        if side.progress != target {
            let now = std::time::Instant::now();
            let elapsed = side
                .last
                .replace(now)
                .map_or(0., |t| now.duration_since(t).as_secs_f32());
            side.progress =
                (side.progress + elapsed * if side.open { 4.6 } else { -5.6 }).clamp(0., 1.);
            window.request_animation_frame();
        }
        side.width()
    }

    /// Shows the menu with fresh entries. Unsaved changes are written first.
    pub fn list_canvases(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        for board in self.boards() {
            board.update(cx, |board, _| board.flush());
        }
        self.sidebar.entries = self.prefs.read(cx).store.list();
        self.sidebar.special = Row::None;
        self.sidebar.error = error;

        cx.notify();
    }

    pub fn sidebar_view(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let menu = &self.sidebar;
        let mut entries = menu.entries.clone();
        let current = self.board.read(cx);
        if !entries.iter().any(|e| e.id == current.id)
            && (!current.canvas.blocks.is_empty() || current.busy())
        {
            entries.insert(
                0,
                Entry {
                    id: current.id.clone(),
                    title: current.canvas.title.clone(),
                    modified: 0,
                },
            );
        }
        let rows = entries
            .iter()
            .enumerate()
            .map(|(i, e)| self.canvas_row(i, e, &menu.special, cx))
            .collect::<Vec<_>>();
        let new = row("new-canvas")
            .h(px(36.))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .child(ui::icon("plus", 15., theme::text()))
            .child("Neuer Canvas")
            .child(
                div()
                    .ml_auto()
                    .text_color(theme::muted())
                    .text_size(px(11.))
                    .child("Strg+N"),
            )
            .on_click(cx.listener(|s, _, w, cx| s.open(None, w, cx)));
        let name = self.prefs.read(cx).settings.profiles.active_name();
        let profile = row("sidebar-profile")
            .h(px(48.))
            .child(self.profile_button(cx))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(ui::icon("chevron", 14., theme::muted()))
            .on_click(cx.listener(|s, _, _, cx| s.toggle_profile(cx)));
        div()
            .flex_none()
            .overflow_hidden()
            .w(px(width))
            .h_full()
            .border_r_1()
            .border_color(theme::border())
            .bg(theme::subtle().opacity(0.48))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(260.))
                    .h_full()
                    .p_2()
                    .gap_2()
                    .text_size(px(13.))
                    .opacity((width / 260.).powf(1.6))
                    .child(new)
                    .child(
                        div()
                            .px_2()
                            .mt_3()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::muted())
                            .child("Meine Canvases"),
                    )
                    .children(
                        menu.error
                            .clone()
                            .map(|s| div().text_color(theme::bad()).child(s)),
                    )
                    .child(
                        div()
                            .id("canvases")
                            .min_h_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .overflow_y_scroll()
                            .children(rows),
                    )
                    .child(profile),
            )
            .into_any_element()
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
            _ => {}
        }
        let current = self.board.read(cx).id == id;
        let busy = |b: &Entity<Board>| b.read(cx).id == id && b.read(cx).busy();
        let working = self.boards().any(busy);
        let title = if current {
            self.board.read(cx).canvas.title.clone()
        } else {
            entry.title.clone()
        }
        .unwrap_or_else(|| UNTITLED.into());
        let group = SharedString::from(format!("canvas-{at}"));
        let (rename, delete) = (entry.clone(), id.clone());
        let rename = cx.listener(move |shell, _, window, cx| {
            cx.stop_propagation();
            shell.start_rename(&rename, window, cx);
        });
        let delete_title = title.clone();
        let delete = cx.listener(move |shell, e: &gpui::ClickEvent, _, cx| {
            cx.stop_propagation();
            shell.menu = Menu::Delete {
                id: delete.clone(),
                title: delete_title.clone(),
                y: e.position().y.into(),
            };
            cx.notify();
        });
        let actions = div()
            .flex()
            .flex_none()
            .opacity(0.)
            .group_hover(group.clone(), |el| el.opacity(1.))
            .child(ui::icon_button(("rename", at), "pencil", "Umbenennen").on_click(rename))
            .child(
                ui::icon_button(("delete", at), "trash", "Löschen")
                    .debug_selector(move || format!("delete-{at}").into())
                    .on_click(delete),
            );
        row(("canvas", at))
            .group(group)
            .flex_none()
            .pr(px(3.))
            .when(current, |el| el.bg(theme::surface()))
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

    pub(super) fn delete_menu(
        &self,
        id: String,
        title: String,
        y: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let action = |name: &'static str| {
            ui::button(name)
                .h(px(30.))
                .px(px(8.))
                .rounded(px(6.))
                .font_weight(FontWeight::MEDIUM)
        };
        let keep = action("keep")
            .debug_selector(|| "keep".into())
            .hover(|el| el.bg(theme::subtle()))
            .child("Abbrechen")
            .on_click(cx.listener(|shell, _, w, cx| shell.close_menu(w, cx)));
        let confirm = action("confirm-delete")
            .bg(theme::bad())
            .text_color(white())
            .hover(|el| el.bg(theme::bad().opacity(0.88)))
            .child("Löschen")
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.close_menu(window, cx);
                shell.delete_canvas(&id, window, cx);
            }));
        let height = f32::from(window.viewport_size().height) - crate::canvas::TITLEBAR;
        let anchor = y - crate::canvas::TITLEBAR;
        let top = anchor - 138.;
        appear(
            "delete-menu",
            ui::popover()
                .absolute()
                .left(px(8.))
                .top(px(top.clamp(4., (height - 114.).max(4.))))
                .w(px(244.))
                .p_3()
                .gap_1()
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child("Endgültig löschen?"),
                )
                .child(div().truncate().text_color(theme::muted()).child(title))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .mt_1()
                        .child(keep)
                        .child(confirm),
                ),
        )
    }

    fn set_row(&mut self, special: Row, cx: &mut Context<Self>) {
        self.sidebar.special = special;
        cx.notify();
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
        let menu = &self.sidebar;
        match menu.entries.first().cloned() {
            Some(entry) if name == "rename" => self.start_rename(&entry, window, cx),
            Some(entry) => {
                self.menu = Menu::Delete {
                    id: entry.id,
                    title: entry.title.unwrap_or_else(|| UNTITLED.into()),
                    y: 148.,
                };
                cx.notify();
            }
            None => {}
        }
    }
}

//! Opens, renames and deletes saved canvases.

use super::{appear, row};
use crate::{
    board::Board,
    input::{Input, InputEvent},
    shell::Shell,
    store::Entry,
    ui,
};
use agentix_blocks::theme;
use gpui::{
    AnimationExt, AnyElement, App, Context, Entity, Focusable, FontWeight, MouseButton,
    SharedString, SpringAnimation, SpringConfig, Subscription, Task, Window, div, prelude::*, px,
};

const UNTITLED: &str = "Ohne Titel";
const ROW_HEIGHT: f32 = 32.;
const ROW_GAP: f32 = 2.;

#[derive(Clone)]
struct CanvasDrag {
    id: String,
    title: String,
    at: usize,
}

impl Render for CanvasDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        appear(
            "moving-canvas",
            div()
                .flex()
                .items_center()
                .gap_2()
                .w(px(242.))
                .h(px(ROW_HEIGHT))
                .px_2()
                .bg(theme::surface())
                .border_1()
                .border_color(theme::accent())
                .shadow(ui::shadow())
                .rounded(px(8.))
                .font_family(theme::FONT)
                .text_size(px(13.))
                .text_color(theme::text())
                .child(ui::icon("grip", 14., theme::accent()))
                .child(div().min_w_0().truncate().child(self.title.clone())),
        )
    }
}

#[derive(Default)]
pub struct Canvases {
    pub open: bool,
    progress: f32,
    last: Option<std::time::Instant>,
    entries: Vec<Entry>,
    refresh: Option<Task<()>>,
    pub(crate) opening: Option<(String, Task<()>)>,
    special: Row,
    error: Option<String>,
}

/// The one row that shows something other than its title.
#[derive(Default)]
enum Row {
    #[default]
    None,
    Delete(String),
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
        self.sidebar.special = Row::None;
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

    pub fn list_canvases(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        self.sidebar.special = Row::None;
        self.sidebar.error = error;
        self.refresh_canvases(cx);
        cx.notify();
    }

    /// Keep the last list visible during the scan. Replacing the task cancels
    /// an older result, including one started before a rename or deletion.
    pub(crate) fn refresh_canvases(&mut self, cx: &mut Context<Self>) {
        let store = self.prefs.read(cx).store.clone();
        let scan = cx.background_spawn(async move { store.list() });
        self.sidebar.refresh = Some(cx.spawn(async move |this, cx| {
            let mut entries = scan.await;
            let _ = this.update(cx, |shell, cx| {
                // A drag may have reordered rows since the scan began.
                shell.order_canvases(&mut entries, cx);
                shell.sidebar.entries = entries;
                cx.notify();
            });
        }));
    }

    fn canvas_entries(&self, cx: &App) -> Vec<Entry> {
        let mut entries = self.sidebar.entries.clone();
        // Opening the sidebar must not force a synchronous save during a reply.
        for board in self.boards() {
            let board = board.read(cx);
            if let Some(entry) = entries.iter_mut().find(|e| e.id == board.id) {
                entry.title = board.canvas.title.clone();
            } else if !board.canvas.blocks.is_empty()
                || board.busy()
                || board.canvas.title.is_some()
            {
                entries.insert(
                    0,
                    Entry {
                        id: board.id.clone(),
                        title: board.canvas.title.clone(),
                        modified: 0,
                    },
                );
            }
        }
        entries
    }

    fn move_canvas(&mut self, source: &str, target: &str, cx: &mut Context<Self>) {
        let mut entries = self.canvas_entries(cx);
        let Some(from) = entries.iter().position(|e| e.id == source) else {
            return;
        };
        let Some(to) = entries.iter().position(|e| e.id == target) else {
            return;
        };
        if from == to {
            return;
        }
        let moved = entries.remove(from);
        entries.insert(to, moved);
        self.save_canvas_order(entries.iter().map(|e| e.id.clone()).collect(), cx);
        self.sidebar.entries = entries;
        cx.notify();
    }

    pub fn sidebar_view(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let menu = &self.sidebar;
        let rows = self
            .canvas_entries(cx)
            .iter()
            .enumerate()
            .map(|(i, e)| {
                // Key by document so each row slides to its new slot after a move or deletion.
                let y = px(i as f32 * (ROW_HEIGHT + ROW_GAP));
                let slide = SpringAnimation::new(SpringConfig::new(700., 52., 1.)).to(y);
                div()
                    .flex_none()
                    .h(px(ROW_HEIGHT))
                    .w_full()
                    .child(self.canvas_row(i, e, &menu.special, cx))
                    .with_spring(
                        SharedString::from(format!("slot-{}", e.id)),
                        slide,
                        move |el, pos| el.top(pos - y),
                    )
            })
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
                            .gap(px(ROW_GAP))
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
        let current = self.board.read(cx).id == id;
        let label = entry.title.as_deref().unwrap_or(UNTITLED).to_owned();
        let editor = || {
            div()
                .flex()
                .items_center()
                .w_full()
                .h(px(ROW_HEIGHT))
                .pl_2()
                .pr(px(3.))
                .rounded(px(8.))
                .border_1()
                .bg(theme::surface())
                .on_mouse_down_out(cx.listener(|shell, _, window, cx| {
                    shell.cancel_canvas_row(window, cx);
                }))
        };
        match special {
            Row::Rename { id: i, input, .. } if *i == id => {
                let field = input.clone();
                let save = ui::icon_button("save-title", "check", "Speichern").on_click(
                    cx.listener(move |shell, _, window, cx| {
                        shell.finish_rename(&id, &field, window, cx);
                    }),
                );
                let cancel = ui::icon_button("cancel-title", "close", "Abbrechen").on_click(
                    cx.listener(|shell, _, window, cx| {
                        shell.cancel_canvas_row(window, cx);
                    }),
                );
                return appear(
                    "edit-title",
                    editor()
                        .border_color(theme::accent())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(input.clone()),
                        )
                        .child(save)
                        .child(cancel),
                );
            }
            Row::Delete(i) if *i == id => {
                let keep = ui::icon_button("keep", "close", "Abbrechen")
                    .debug_selector(|| "keep".into())
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.cancel_canvas_row(window, cx);
                    }));
                let confirm = ui::button("confirm-delete")
                    .debug_selector(|| "confirm-delete".into())
                    .h(px(24.))
                    .px_2()
                    .rounded(px(6.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(12.))
                    .bg(theme::bad())
                    .text_color(theme::surface())
                    .hover(|el| el.bg(theme::bad().opacity(0.88)))
                    .child("Löschen")
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.cancel_canvas_row(window, cx);
                        shell.delete_canvas(&id, window, cx);
                    }));
                return appear(
                    "remove-canvas",
                    editor()
                        .border_color(theme::bad().opacity(0.42))
                        .gap_1()
                        .child(div().flex_1().min_w_0().truncate().child(label))
                        .child(confirm)
                        .child(keep),
                );
            }
            _ => {}
        }
        let busy = |b: &Entity<Board>| b.read(cx).id == id && b.read(cx).busy();
        let working = self.boards().any(busy);
        let loading = self
            .sidebar
            .opening
            .as_ref()
            .is_some_and(|(key, _)| key == &id);
        let group = SharedString::from(format!("canvas-{at}"));
        let rename = entry.clone();
        let delete = id.clone();
        let actions = div()
            .flex()
            .flex_none()
            .opacity(0.)
            .group_hover(group.clone(), |el| el.opacity(1.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                ui::icon_button(("rename", at), "pencil", "Umbenennen")
                    .debug_selector(move || format!("rename-{at}").into())
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        cx.stop_propagation();
                        shell.start_rename(&rename, window, cx);
                    })),
            )
            .child(
                ui::icon_button(("delete", at), "trash", "Löschen")
                    .debug_selector(move || format!("delete-{at}").into())
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        cx.stop_propagation();
                        shell.set_row(Row::Delete(delete.clone()), cx);
                    })),
            );
        let drag = CanvasDrag {
            id: id.clone(),
            title: label.clone(),
            at,
        };
        let target = id.clone();
        row(("canvas", at))
            .debug_selector(move || format!("canvas-{at}").into())
            .group(group.clone())
            .flex_none()
            .pr(px(3.))
            .pl(px(3.))
            .gap_1()
            .when(current, |el| el.bg(theme::surface()))
            .child(
                div()
                    .flex_none()
                    .cursor_move()
                    .opacity(0.35)
                    .group_hover(group, |el| el.opacity(1.))
                    .child(ui::icon("grip", 14., theme::muted())),
            )
            .when(working, |el| {
                let dot = div().flex_none().size(px(6.)).rounded_full();
                el.child(dot.bg(theme::accent()))
            })
            .child(div().flex_1().min_w_0().truncate().child(label))
            .when(loading, |el| el.child("…"))
            .child(actions)
            .on_drag(drag, |item, _, _, cx| cx.new(|_| item.clone()))
            .drag_over::<CanvasDrag>(move |style, source, _, _| match source.at.cmp(&at) {
                std::cmp::Ordering::Less => style.border_b_2().border_color(theme::accent()),
                std::cmp::Ordering::Greater => style.border_t_2().border_color(theme::accent()),
                std::cmp::Ordering::Equal => style.opacity(0.4),
            })
            .on_drop(cx.listener(move |shell, source: &CanvasDrag, _, cx| {
                shell.move_canvas(&source.id, &target, cx);
            }))
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.open(Some(id.clone()), window, cx);
            }))
            .into_any_element()
    }

    pub fn cancel_canvas_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if matches!(self.sidebar.special, Row::None) {
            return false;
        }
        window.focus(&self.input.focus_handle(cx), cx);
        self.set_row(Row::None, cx);
        true
    }

    fn finish_rename(
        &mut self,
        id: &str,
        input: &Entity<Input>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = input.read(cx).text().to_owned();
        window.focus(&self.input.focus_handle(cx), cx);
        self.rename_canvas(id, &title, cx);
    }

    fn set_row(&mut self, special: Row, cx: &mut Context<Self>) {
        self.sidebar.opening = None;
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
                shell.finish_rename(&id, input, window, cx);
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
            board.update(cx, |board, cx| {
                board.rename(title, cx);
                board.save_pending(cx);
            });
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
            self.sidebar.entries.retain(|entry| entry.id != id);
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
                self.set_row(Row::Delete(entry.id), cx);
            }
            None => {}
        }
    }
}

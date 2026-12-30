//! The window: title bar, the open canvas, the composer and the menus.

use crate::{
    board::Board,
    canvas::{CanvasView, TITLEBAR},
    input::{self, Input, InputEvent},
    menus::Menu,
    prefs::Prefs,
    store::{Entry, Placement, Store},
    titlebar,
};
use agentix_blocks::theme;
use gpui::{
    AnyView, App, ClickEvent, Context, Div, Entity, Focusable, KeyBinding, KeyDownEvent,
    StyleRefinement, Subscription, Window, WindowBounds, actions, div, linear_color_stop,
    linear_gradient, prelude::*, px,
};
use std::{cell::Cell, rc::Rc, sync::Arc};

actions!(
    shell,
    [
        Cancel,
        NewCanvas,
        ToggleSidebar,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        FocusNext,
        FocusPrevious
    ]
);

pub fn bind_keys(cx: &mut App) {
    let shell = Some("Shell");
    let canvas = Some("Shell && !Input");
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-n", NewCanvas, shell),
        KeyBinding::new("cmd-b", ToggleSidebar, shell),
        KeyBinding::new("cmd-=", ZoomIn, shell),
        KeyBinding::new("cmd-+", ZoomIn, shell),
        KeyBinding::new("cmd--", ZoomOut, shell),
        KeyBinding::new("cmd-0", ZoomReset, shell),
        KeyBinding::new("cmd-z", input::Undo, shell),
        KeyBinding::new("cmd-shift-z", input::Redo, shell),
        KeyBinding::new("cmd-v", input::Paste, canvas),
    ]);
    cx.bind_keys([
        KeyBinding::new("escape", Cancel, shell),
        KeyBinding::new("ctrl-n", NewCanvas, shell),
        KeyBinding::new("ctrl-b", ToggleSidebar, shell),
        KeyBinding::new("ctrl-=", ZoomIn, shell),
        KeyBinding::new("ctrl-+", ZoomIn, shell),
        KeyBinding::new("ctrl--", ZoomOut, shell),
        KeyBinding::new("ctrl-0", ZoomReset, shell),
        KeyBinding::new("tab", FocusNext, shell),
        KeyBinding::new("shift-tab", FocusPrevious, shell),
        KeyBinding::new("ctrl-z", input::Undo, shell),
        KeyBinding::new("ctrl-shift-z", input::Redo, shell),
        KeyBinding::new("ctrl-y", input::Redo, shell),
        KeyBinding::new("ctrl-v", input::Paste, canvas),
        KeyBinding::new("backspace", input::Backspace, canvas),
        KeyBinding::new("delete", input::Delete, canvas),
    ]);
}

pub struct Shell {
    pub prefs: Entity<Prefs>,
    pub board: Entity<Board>,
    pub canvas: Entity<CanvasView>,
    pub input: Entity<Input>,
    pub sidebar: crate::menus::Canvases,
    pub menu: Menu,
    pub tools: bool,
    pub focus_draft: bool,
    pub notice: Option<String>,
    #[cfg(windows)]
    pub recording: Option<crate::dictation::Recording>,
    /// Canvases that are not shown while their agent still writes.
    pub background: Vec<Entity<Board>>,
    /// Height the composer covers at the bottom of the canvas.
    pub covered: Rc<Cell<f32>>,
    board_events: Subscription,
    preview_events: Subscription,
    pub browser: Option<crate::browser::Drawer>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(store: Arc<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let prefs = cx.new(|_| Prefs::new(store.clone()));
        let last = prefs.read(cx).settings.last.clone();
        // Two windows must not write the same file, so a second one starts empty.
        let last = last.filter(|_| store.is_first());
        let restored = last
            .as_ref()
            .and_then(|id| store.load(id).map(|d| (id.clone(), d)))
            .or_else(|| {
                store
                    .is_first()
                    .then(|| {
                        store
                            .list()
                            .into_iter()
                            .find_map(|e| store.load(&e.id).map(|d| (e.id, d)))
                    })
                    .flatten()
            });
        let (last, document) = restored.unzip();
        let id = last
            .filter(|_| document.is_some())
            .unwrap_or_else(|| store.new_id());
        prefs.update(cx, |prefs, cx| {
            prefs.change(cx, |settings| settings.last = Some(id.clone()));
        });
        let board = cx.new(|cx| Board::new(id, document, prefs.clone(), cx));
        let input = cx.new(|cx| Input::new("Was möchtest du sehen?", true, cx));
        let covered = Rc::new(Cell::new(150.));
        let canvas =
            cx.new(|cx| CanvasView::new(board.clone(), input.clone(), covered.clone(), window, cx));
        Self::restore_view(&canvas, &prefs, &board, cx);
        window.focus(&input.focus_handle(cx), cx);
        // The shell is gone with its window, so quitting would come too late to save.
        let shell = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = shell.update(cx, |shell, cx| shell.flush(cx));
            true
        });
        let subscriptions = vec![
            cx.observe(&prefs, |_, _, cx| cx.notify()),
            cx.subscribe(&input, |shell, _, event, cx| match event {
                InputEvent::Submit => shell.submit(cx),
                InputEvent::Changed => cx.notify(),
            }),
            cx.observe_window_bounds(window, |shell, window, cx| {
                let placement = placement(window);
                shell.prefs.update(cx, |prefs, cx| {
                    prefs.change(cx, |settings| settings.window = Some(placement));
                });
            }),
            // A button that had the focus may disappear.
            cx.on_focus_lost(window, |shell, window, cx| {
                window.focus(&shell.input.focus_handle(cx), cx);
            }),
            cx.on_app_quit(|shell, cx| {
                shell.flush(cx);
                async {}
            }),
        ];
        let preview_events = Self::watch_links(&board, cx);
        let board_events = cx.observe(&board, |_, _, cx| cx.notify());
        Self {
            prefs,
            board,
            canvas,
            input,
            sidebar: Default::default(),
            menu: Menu::None,
            tools: false,
            focus_draft: false,
            notice: None,
            #[cfg(windows)]
            recording: None,
            background: vec![],
            covered,
            board_events,
            preview_events,
            browser: None,
            _subscriptions: subscriptions,
        }
    }

    /// Every canvas that is in memory.
    pub fn boards(&self) -> impl Iterator<Item = &Entity<Board>> {
        self.background.iter().chain(std::iter::once(&self.board))
    }

    fn restore_view(
        canvas: &Entity<CanvasView>,
        prefs: &Entity<Prefs>,
        board: &Entity<Board>,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = prefs
            .read(cx)
            .settings
            .views
            .get(&board.read(cx).id)
            .copied()
        {
            canvas.update(cx, |v, cx| v.restore(view, cx));
        }
    }

    fn remember_view(&self, cx: &mut Context<Self>) {
        let b = self.board.read(cx);
        if b.canvas.blocks.is_empty() {
            return;
        }
        let id = b.id.clone();
        let view = self.canvas.read(cx).viewpoint();
        self.prefs.update(cx, |p, cx| {
            p.change(cx, |s| {
                s.views.insert(id.clone(), view);
                s.last = Some(id);
            })
        });
    }

    fn flush(&mut self, cx: &mut Context<Self>) {
        self.remember_view(cx);
        for board in self.boards() {
            board.update(cx, |board, _| board.flush());
        }
        self.prefs.update(cx, |prefs, _| prefs.flush());
    }

    pub fn submit(&mut self, cx: &mut Context<Self>) {
        #[cfg(windows)]
        {
            self.recording = None;
        }
        self.notice = None;
        let mut text = self.input.read(cx).text().trim().to_owned();
        if text.is_empty() && !self.board.read(cx).attachments.is_empty() {
            text = "Analysiere die angehängten Bilder.".into();
        }
        if text.is_empty() {
            return;
        }
        self.input.update(cx, |input, cx| input.set_text("", cx));
        if text.split_whitespace().next() == Some("/note") {
            let args = text["/note".len()..].trim();
            if let Some((id, note)) = args.split_once(char::is_whitespace)
                && self.board.read(cx).block(id).is_some()
            {
                self.board.update(cx, |b, cx| b.comment(id, note.trim(), cx));
            } else {
                self.notice = Some("Kommentar oder Zielblock fehlt".into());
                self.input.update(cx, |input, cx| input.set_text(&text, cx));
            }
            return;
        }
        self.board.update(cx, |board, cx| board.send(text, cx));
    }

    /// Shows another canvas. The current one keeps working if its agent still writes.
    pub fn open(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        // Dropping the previous task prevents a slow read from winning a later click.
        self.sidebar.opening = None;
        self.tools = false;
        #[cfg(windows)]
        {
            self.recording = None;
        }
        self.notice = None;
        self.menu = Menu::None;
        window.focus(&self.input.focus_handle(cx), cx);
        if id.as_ref() == Some(&self.board.read(cx).id) {
            return cx.notify();
        }
        let store = self.prefs.read(cx).store.clone();
        let Some(id) = id else {
            let board = cx.new(|cx| Board::new(store.new_id(), None, self.prefs.clone(), cx));
            return self.switch_board(board, window, cx);
        };
        if let Some(at) = self.background.iter().position(|b| b.read(cx).id == id) {
            let board = self.background.remove(at);
            return self.switch_board(board, window, cx);
        }
        let key = id.clone();
        let load = cx.background_spawn(async move { store.load(&key) });
        let row = id.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let document = load.await;
            let _ = this.update_in(cx, |shell, window, cx| {
                shell.sidebar.opening = None;
                let Some(document) = document else {
                    shell.list_canvases(Some("Canvas konnte nicht geladen werden.".into()), cx);
                    return;
                };
                let board = cx.new(|cx| Board::new(id, Some(document), shell.prefs.clone(), cx));
                shell.switch_board(board, window, cx);
            });
        });
        self.sidebar.opening = Some((row, task));
        cx.notify();
    }

    fn switch_board(&mut self, board: Entity<Board>, window: &mut Window, cx: &mut Context<Self>) {
        self.remember_view(cx);
        let before = std::mem::replace(&mut self.board, board);
        before.update(cx, |board, cx| {
            if !board.busy() {
                board.flush();
            }
            board.deselect(cx);
        });
        if before.read(cx).busy() {
            self.background.push(before);
        }
        self.show(window, cx);
    }

    /// Connects the window to the current board.
    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let board = self.board.clone();
        self.canvas = cx.new(|cx| {
            let (input, covered) = (self.input.clone(), self.covered.clone());
            CanvasView::new(board.clone(), input, covered, window, cx)
        });
        Self::restore_view(&self.canvas, &self.prefs, &board, cx);
        if self.sidebar.open {
            self.list_canvases(None, cx);
        }
        self.preview_events = Self::watch_links(&board, cx);
        self.browser = None;
        self.board_events = cx.observe(&board, |_, _, cx| cx.notify());
        let id = board.read(cx).id.clone();
        self.prefs.update(cx, |prefs, cx| {
            prefs.change(cx, |settings| settings.last = Some(id));
        });
        cx.notify();
    }

    /// Lets go of background canvases whose reply is complete.
    fn retire(&mut self, cx: &mut Context<Self>) {
        self.background.retain(|board| {
            let busy = board.read(cx).busy();
            if !busy {
                board.update(cx, |board, _| board.flush());
            }
            busy
        });
        if self.sidebar.open {
            self.refresh_canvases(cx);
        }
        cx.notify();
    }

    pub(crate) fn order_canvases(&self, entries: &mut [Entry], cx: &App) {
        let order = &self.prefs.read(cx).settings.canvas_order;
        if !order.is_empty() {
            let positions: std::collections::HashMap<_, _> =
                order.iter().enumerate().map(|(i, id)| (id, i)).collect();
            // Unsorted new canvases stay above the manual order, newest first.
            entries.sort_by_key(|e| positions.get(&e.id).copied());
        }
    }

    pub fn save_canvas_order(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        self.prefs
            .update(cx, |p, cx| p.change(cx, |s| s.canvas_order = ids));
    }

    /// A canvas is being deleted: close it if it is open.
    pub fn forget(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.background.retain(|board| {
            let keep = board.read(cx).id != id;
            if !keep {
                board.update(cx, |board, _| board.discard());
            }
            keep
        });
        if self.board.read(cx).id == id {
            self.board.update(cx, |board, _| board.discard());
            self.open(None, window, cx);
        }
        self.prefs.update(cx, |p, cx| {
            p.change(cx, |s| {
                s.views.remove(id);
                s.canvas_order.retain(|entry| entry != id);
            })
        });
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.browser.is_some() {
            self.close_preview(window, cx);
            return;
        }
        #[cfg(windows)]
        if self.recording.take().is_some() {
            cx.notify();
            return;
        }
        if self.tools {
            self.tools = false;
            cx.notify();
            return;
        }
        if self.menu.is_open() {
            self.close_menu(window, cx);
        } else if !self.cancel_canvas_row(window, cx) {
            self.board.update(cx, Board::deselect);
        }
    }

    /// Typing while the canvas has the focus goes to the input.
    fn key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &e.keystroke;
        // Control and Alt together are AltGr, which types characters such as @.
        let command = key.modifiers.control != key.modifiers.alt || key.modifiers.platform;
        let canvas = self.canvas.focus_handle(cx);
        if let Some(text) = &key.key_char
            && !command
            && canvas.is_focused(window)
            && !text.chars().any(char::is_control)
        {
            window.focus(&self.input.focus_handle(cx), cx);
            self.input.update(cx, |input, cx| input.insert(text, cx));
            cx.stop_propagation();
        }
    }

    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        self.board.update(cx, |board, cx| {
            board.delete(&board.selected.clone(), cx);
        });
    }
}

/// A white edge that turns transparent in the direction of `angle`.
fn fade(angle: f32, height: f32) -> Div {
    let white = linear_color_stop(theme::surface(), 0.);
    let clear = linear_color_stop(theme::surface().opacity(0.), 1.);
    div()
        .absolute()
        .left_0()
        .w_full()
        .h(px(height))
        .bg(linear_gradient(angle, white, clear))
}

fn placement(window: &Window) -> Placement {
    let state = window.window_bounds();
    let bounds = state.get_bounds();
    Placement {
        x: bounds.origin.x.into(),
        y: bounds.origin.y.into(),
        width: bounds.size.width.into(),
        height: bounds.size.height.into(),
        maximized: matches!(state, WindowBounds::Maximized(_)),
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.focus_draft) {
            window.focus(&self.input.focus_handle(cx), cx);
        }
        if self.background.iter().any(|board| !board.read(cx).busy()) {
            cx.defer_in(window, |shell, _, cx| shell.retire(cx));
        }
        let title = self.board.read(cx).canvas.title.clone();
        let name = title.unwrap_or_else(|| "Neuer Canvas".into());
        let window_title = format!("{name} – Agentix");
        if window.window_title() != window_title {
            window.set_window_title(&window_title);
        }
        let sw = self.sidebar_width(window, cx);
        let toggle = cx.listener(|shell, _: &ClickEvent, window, cx| {
            shell.browser = None;
            shell.toggle_canvases(window, cx);
        });
        // Sidebar popovers never overlap the native canvas editors.
        let blocked = matches!(self.menu, Menu::Agents) || self.browser.is_some() || self.tools;
        if self.canvas.read(cx).blocked != blocked {
            self.canvas.update(cx, |v, cx| {
                v.blocked = blocked;
                cx.notify();
            });
        }
        let canvas = AnyView::from(self.canvas.clone());
        let drawer = self.preview_layer(window, cx);
        if self.canvas.read(cx).slide.is_some() {
            return div()
                .size_full()
                .relative()
                .font_family(theme::FONT)
                .bg(theme::surface())
                .text_color(theme::text())
                .on_key_down(cx.listener(
                    |s, e: &KeyDownEvent, w, cx| match e.keystroke.key.as_str() {
                        "escape" if s.browser.is_some() => s.close_preview(w, cx),
                        _ if s.browser.is_some() => (),
                        "escape" => s.end_show(w, cx),
                        "left" | "up" => s.advance(-1, w, cx),
                        "right" | "down" | "space" => s.advance(1, w, cx),
                        _ => {}
                    },
                ))
                .child(titlebar::titlebar(
                    "Präsentation",
                    0.,
                    cx.listener(|s, _: &ClickEvent, w, cx| s.end_show(w, cx)),
                    window,
                ))
                .child(
                    div()
                        .relative()
                        .h(window.viewport_size().height - px(TITLEBAR))
                        .w_full()
                        .child(canvas)
                        .child(self.show_controls(cx))
                        .children(drawer),
                )
                .into_any_element();
        }
        div()
            .id("shell-root")
            .on_drop(cx.listener(|s, paths: &gpui::ExternalPaths, _, cx| {
                s.import_files(paths.paths().to_vec(), cx)
            }))
            .key_context("Shell")
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::surface())
            .text_color(theme::text())
            .font_family(theme::FONT)
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(|shell, _: &ToggleSidebar, window, cx| {
                shell.browser = None;
                shell.toggle_canvases(window, cx)
            }))
            .on_action(cx.listener(|shell, _: &NewCanvas, window, cx| {
                shell.open(None, window, cx);
            }))
            .on_action(cx.listener(|shell, _: &ZoomIn, _, cx| {
                shell
                    .canvas
                    .update(cx, |canvas, cx| canvas.zoom_step(true, cx));
            }))
            .on_action(cx.listener(|shell, _: &ZoomOut, _, cx| {
                shell
                    .canvas
                    .update(cx, |canvas, cx| canvas.zoom_step(false, cx));
            }))
            .on_action(cx.listener(|shell, _: &ZoomReset, _, cx| {
                shell.canvas.update(cx, CanvasView::zoom_reset);
            }))
            .on_action(cx.listener(|_, _: &FocusNext, window, cx| window.focus_next(cx)))
            .on_action(cx.listener(|_, _: &FocusPrevious, window, cx| window.focus_prev(cx)))
            .on_action(cx.listener(|shell, _: &input::Undo, _, cx| {
                shell.board.update(cx, Board::undo);
            }))
            .on_action(cx.listener(|shell, _: &input::Redo, _, cx| {
                shell.board.update(cx, Board::redo);
            }))
            .on_action(cx.listener(|shell, _: &input::Backspace, _, cx| shell.delete_selected(cx)))
            .on_action(cx.listener(|shell, _: &input::Delete, _, cx| shell.delete_selected(cx)))
            .on_action(cx.listener(|shell, _: &input::Paste, window, cx| {
                window.focus(&shell.input.focus_handle(cx), cx);
                if shell.paste_images(cx) {
                    return;
                }
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    shell.input.update(cx, |input, cx| input.insert(&text, cx));
                }
            }))
            .on_key_down(cx.listener(Self::key_down))
            .child(titlebar::titlebar(name, sw, toggle, window))
            .child(
                div()
                    .flex()
                    .relative()
                    .h(window.viewport_size().height - px(TITLEBAR))
                    .w_full()
                    .when(sw > 0., |r| r.child(self.sidebar_view(sw, cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .relative()
                            .h_full()
                            // Typing or an open menu must not redraw all blocks.
                            .child(canvas.cached(StyleRefinement::default().size_full()))
                            // Fade a veil, not the cached view. Changing parent opacity
                            // would invalidate all block paint on every transition frame.
                            .when(!cx.reduce_motion(), |d| {
                                use gpui::AnimationExt;
                                let fade =
                                    gpui::Animation::new(std::time::Duration::from_millis(190))
                                        .with_easing(gpui::ease_out_quint());
                                d.child(div().absolute().inset_0().with_animation(
                                    ("canvas-switch", self.canvas.entity_id()),
                                    fade,
                                    |veil, t| {
                                        veil.when(t < 1., |d| {
                                            d.bg(theme::surface().opacity(1. - t))
                                        })
                                    },
                                ))
                            })
                            // Blocks fade out at the title bar and below the composer.
                            .child(fade(180., 16.).top_0())
                            .child(fade(0., 72.).bottom_0())
                            .child(self.composer(window, cx))
                            .child(self.studio(window, cx)),
                    )
                    .children(self.menu_layer(window, cx))
                    .children(drawer),
            )
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "shell_tests.rs"]
mod tests;

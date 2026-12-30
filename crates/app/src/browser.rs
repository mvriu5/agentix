//! An isolated, on-demand web preview shared by links and iframe cards.
use crate::{
    board::{Board, BoardEvent},
    menus::Menu,
    shell::Shell,
    ui,
};
use agentix_blocks::{preview_url, theme};
use gpui::{
    Animation, AnimationExt, AnyElement, Bounds, ClipboardItem, Context, Div, Entity, Focusable,
    MouseButton, Pixels, Subscription, Window, canvas, div, ease_out_quint, prelude::*, px,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

#[derive(Clone)]
pub struct Drawer {
    work: Option<Rc<crate::workbench::Session>>,
    url: String,
    embed: bool,
    expanded: bool,
    host: Rc<RefCell<Host>>,
}

#[derive(Default)]
struct Host {
    bounds: Option<Bounds<Pixels>>,
    failed: bool,
    hidden: bool,
    viewport: Option<Viewport>,
    #[cfg(any(windows, target_os = "macos"))]
    view: Option<wry::WebView>,
}

#[derive(Copy, Clone, PartialEq)]
struct Viewport {
    full: Bounds<Pixels>,
    clip: Bounds<Pixels>,
    zoom: f32,
}

impl Host {
    #[cfg(any(windows, target_os = "macos"))]
    fn apply_theme(&self) {
        if let Some(view) = &self.view {
            let _ = view.evaluate_script(&format!(
                "document.documentElement.classList.toggle('dark', {})",
                theme::is_dark()
            ));
        }
    }
    #[cfg(any(windows, target_os = "macos"))]
    fn fit(&self) {
        if let (Some(v), Some(web)) = (self.viewport, &self.view) {
            let scale = v.zoom;
            let offset = v.full.origin - v.clip.origin;
            let args = serde_json::json!([
                f32::from(offset.x) / scale,
                f32::from(offset.y) / scale,
                f32::from(v.full.size.width) / scale,
                f32::from(v.full.size.height) / scale
            ]);
            let _=web.evaluate_script(&format!("((x,y,w,h)=>{{if(window.fitCanvas)window.fitCanvas(x,y,w,h);else if(document.querySelector('iframe'))Object.assign(document.querySelector('iframe').style,{{position:'absolute',left:x+'px',top:y+'px',width:w+'px',height:h+'px'}})}})(...{args})"));
        }
    }
}
fn iframe(url: &str) -> String {
    let src = url
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; frame-src https:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"><style>body{{margin:0;overflow:hidden}}iframe{{display:block;border:0;width:100vw;height:100vh}}</style><iframe src="{src}" sandbox="allow-scripts" referrerpolicy="no-referrer" title="Agentix"></iframe>"#
    )
}

#[cfg(any(windows, target_os = "macos"))]
mod native {
    use super::*;
    use raw_window_handle::{HasWindowHandle, WindowHandle};
    use wry::{
        NewWindowResponse, PermissionResponse, Rect, WebContext, WebViewBuilder,
        dpi::{LogicalPosition, LogicalSize},
    };

    fn frame_page(url: &str) -> String {
        use base64::Engine;
        format!(
            "data:text/html;charset=utf-8;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(iframe(url))
        )
    }

    pub(super) fn load_frame(view: &wry::WebView, url: &str) -> wry::Result<()> {
        view.load_url(&frame_page(url))
    }
    fn rect(b: Bounds<Pixels>) -> Rect {
        Rect {
            position: LogicalPosition::new(f64::from(b.left()), f64::from(b.top())).into(),
            size: LogicalSize::new(f64::from(b.size.width), f64::from(b.size.height)).into(),
        }
    }

    pub(super) fn surface(
        host: Rc<RefCell<Host>>,
        url: String,
        embed: bool,
        work: Option<Rc<crate::workbench::Session>>,
    ) -> AnyElement {
        canvas(
            move |bounds, window, cx| place(host, url, embed, work, bounds, window, cx),
            |_, _, _, _| {},
        )
        .size_full()
        .absolute()
        .inset_0()
        .into_any_element()
    }
    pub(super) fn place(
        host: Rc<RefCell<Host>>,
        url: String,
        embed: bool,
        work: Option<Rc<crate::workbench::Session>>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
            return;
        }
        let weak = Rc::downgrade(&host);
        let mut state = host.borrow_mut();
        if state.bounds == Some(bounds) {
            return;
        }
        if state.bounds.replace(bounds).is_some() {
            if let Some(view) = &state.view {
                let _ = view.set_bounds(rect(bounds));
            }
            return;
        }
        let handle = Window::window_handle(window);
        // WebView2 can pump messages during creation. Release GPUI and RefCell borrows first.
        cx.spawn(async move |cx| {
            let Ok(parent) = handle.update(cx, |_, window, _| {
                HasWindowHandle::window_handle(window).map(|w| w.as_raw())
            }) else {
                return;
            };
            if weak.upgrade().is_none() {
                return;
            }
            let (tx, rx) = async_channel::bounded(1);
            let local = work.is_some();
            let frame = embed.then(|| frame_page(&url));
            let result = parent.ok().and_then(|raw| {
                // SAFETY: the live native handle was obtained above on this UI thread
                // without yielding. It is borrowed only for the synchronous child creation.
                let parent = unsafe { WindowHandle::borrow_raw(raw) };
                let mut context =
                    WebContext::new(dirs::data_local_dir().map(|p| p.join("Agentix/Preview")));
                let builder = WebViewBuilder::new_with_web_context(&mut context);
                let builder = if let Some(work) = &work {
                    work.configure(builder)
                } else {
                    builder
                };
                builder
                    .with_bounds(rect(bounds))
                    .with_focused(false)
                    .with_visible(false)
                    .with_incognito(true)
                    .with_general_autofill_enabled(false)
                    .with_permission_handler(|_| PermissionResponse::Deny)
                    .with_download_started_handler(|_, _| false)
                    .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
                    .with_navigation_handler(move |s| {
                        if local {
                            s == crate::workbench::URL || s == "work://localhost/"
                        } else if let Some(page) = &frame {
                            s == *page || s == "about:blank"
                        } else {
                            preview_url(&s, false).is_some()
                        }
                    })
                    .with_on_page_load_handler(move |_, _| {
                        let _ = tx.try_send(());
                    })
                    .build_as_child(&parent)
                    .ok()
            });
            {
                let Some(host) = weak.upgrade() else {
                    return;
                };
                let mut state = host.borrow_mut();
                state.view = result.filter(|view| {
                    let _ = view.set_bounds(rect(state.bounds.unwrap_or(bounds)));
                    let load = if embed {
                        load_frame(view, &url)
                    } else {
                        view.load_url(&url)
                    };
                    if let Some(v) = state.viewport {
                        let _ = view.zoom(v.zoom as f64);
                    }
                    load.is_ok() && view.set_visible(!state.hidden).is_ok()
                });
                state.failed = state.view.is_none();
            }
            drop(work);
            let _ = handle.update(cx, |_, window, _| window.refresh());
            while rx.recv().await.is_ok() {
                if let Some(host) = weak.upgrade() {
                    if local {
                        host.borrow().apply_theme();
                    }
                    host.borrow().fit();
                }
                if weak.upgrade().is_none()
                    || handle.update(cx, |_, window, _| window.refresh()).is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }
}

impl Drawer {
    #[cfg(any(windows, target_os = "macos"))]
    pub fn apply_theme(&self) {
        if self.work.is_some() {
            self.host.borrow().apply_theme();
        }
    }
    pub(crate) fn hide(&self) {
        let mut h = self.host.borrow_mut();
        if !h.hidden {
            h.hidden = true;
            #[cfg(any(windows, target_os = "macos"))]
            if let Some(view) = &h.view {
                let _ = view.set_visible(false);
            }
        }
    }
    pub(crate) fn failed(&self) -> bool {
        self.host.borrow().failed
    }
    pub(crate) fn matches_block(&self, b: &agentix_core::model::Block, revision: u64) -> bool {
        if self.embed {
            return b.kind == agentix_core::model::Kind::Iframe
                && serde_json::from_str::<serde_json::Value>(agentix_blocks::unfenced(&b.body))
                    .ok()
                    .is_some_and(|j| {
                        j.get("src")
                            .or_else(|| j.get("url"))
                            .and_then(|v| v.as_str())
                            .and_then(|u| preview_url(u, true))
                            .as_deref()
                            == Some(self.url.as_str())
                    });
        }
        if b.kind != agentix_core::model::Kind::Tool {
            return false;
        }
        if let Some(session) = &self.work
            && session.revision.get() != revision
            && !b.streaming
            && let Ok(old) = serde_json::from_str::<serde_json::Value>(&session.data)
            && let Ok(new) =
                serde_json::from_str::<serde_json::Value>(agentix_blocks::unfenced(&b.body))
        {
            return old["tool"] == new["tool"] && old["files"] == new["files"];
        }
        true
    }
    pub(crate) fn scroll_origin(&self) -> Option<(gpui::Point<Pixels>, f32)> {
        self.host.borrow().viewport.map(|v| (v.clip.origin, v.zoom))
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn place(
        &self,
        full: Bounds<Pixels>,
        clip: Bounds<Pixels>,
        zoom: f32,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let v = Viewport { full, clip, zoom };
        let old = self.host.borrow_mut().viewport.replace(v);
        native::place(
            self.host.clone(),
            if self.embed {
                self.url.clone()
            } else {
                crate::workbench::URL.into()
            },
            self.embed,
            self.work.clone(),
            clip,
            window,
            cx,
        );
        let mut h = self.host.borrow_mut();
        if let Some(web) = &h.view {
            if old.is_none_or(|x| x.zoom != zoom) {
                let _ = web.zoom(zoom as f64);
            }
            if old != Some(v) {
                h.fit();
            }
            if h.hidden {
                let _ = web.set_visible(true);
            }
        }
        h.hidden = false;
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub fn show_accounts(&self, accounts: serde_json::Value) {
        if let Some(web) = &self.host.borrow().view {
            let _ = web.evaluate_script(&format!(
                "window.showAccounts?.(JSON.parse({}))",
                serde_json::json!(accounts.to_string())
            ));
        }
    }

    pub fn owns(&self, session: &Rc<crate::workbench::Session>) -> bool {
        self.work.as_ref().is_some_and(|w| Rc::ptr_eq(w, session))
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn sync_tool(&self, board: &Board) {
        let Some(session) = &self.work else { return };
        let Some(slot) = board.slots.get(&session.id) else {
            return;
        };
        if session.revision.get() == slot.revision {
            return;
        }
        if let Some(view) = &self.host.borrow().view
            && let Some(block) = agentix_core::bindings::resolve(&board.canvas)
                .into_iter()
                .find(|b| b.id == session.id && !b.streaming)
            && let Ok(spec) =
                serde_json::from_str::<serde_json::Value>(agentix_blocks::unfenced(&block.body))
        {
            session.revision.set(slot.revision);
            let _ = view.evaluate_script(&format!(
                "window.syncTool?.(JSON.parse({}))",
                serde_json::json!(spec.to_string())
            ));
        }
    }
    #[cfg(windows)]
    pub fn audio_result(&self, result: Result<String, &str>) {
        if let Some(view) = &self.host.borrow().view {
            let js = match result {
                Ok(text) => format!("window.audioNext?.({})", serde_json::json!(text)),
                Err(e) => format!("window.audioFailed?.({})", serde_json::json!(e)),
            };
            let _ = view.evaluate_script(&js);
        }
    }
    pub fn tool(title: String, work: Rc<crate::workbench::Session>) -> Self {
        Self {
            url: title,
            expanded: !work.id.is_empty(),
            work: Some(work),
            embed: false,
            host: Default::default(),
        }
    }
    fn new(url: String, embed: bool) -> Self {
        Self {
            url,
            work: None,
            embed,
            expanded: false,
            host: Default::default(),
        }
    }
    fn address(&self) -> String {
        #[cfg(any(windows, target_os = "macos"))]
        if !self.embed
            && let Some(view) = &self.host.borrow().view
            && let Ok(url) = view.url()
            && let Some(url) = preview_url(&url, false)
        {
            return url;
        }
        self.url.clone()
    }
    fn navigate(&self, action: usize) {
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(view) = &self.host.borrow().view {
            let _ = match action {
                0 => view.go_back(),
                1 => view.go_forward(),
                _ if self.embed => native::load_frame(view, &self.url),
                _ => view.reload(),
            };
        }
    }
}

impl Shell {
    pub fn watch_links(board: &Entity<Board>, cx: &mut Context<Self>) -> Subscription {
        cx.subscribe(board, |s, _, event, cx| {
            match event {
                BoardEvent::FocusTool(id) => {
                    s.canvas.update(cx, |v, cx| v.present(Some(id.clone()), cx));
                    cx.notify();
                    return;
                }
                BoardEvent::OpenTool(id) => {
                    s.open_tool(id.clone(), cx);
                    return;
                }
                #[cfg(windows)]
                BoardEvent::Voice => {
                    s.focus_draft = true;
                    s.toggle_voice(cx);
                    return;
                }
                BoardEvent::Draft(text) => {
                    if text.starts_with("/note ") && !s.input.read(cx).text().is_empty() {
                        s.notice = Some("Bitte zuerst den aktuellen Entwurf abschließen.".into());
                        cx.notify();
                        return;
                    }
                    s.focus_draft = true;
                    s.input.update(cx, |field, cx| field.insert(text, cx));
                    cx.notify();
                    return;
                }
                _ => {}
            }
            if let BoardEvent::Choice(ids) = event
                && s.canvas.read(cx).slide.is_some()
            {
                let board = s.board.read(cx);
                let next = ids
                    .iter()
                    .find(|id| board.slots.contains_key(*id))
                    .cloned()
                    .or_else(|| {
                        board
                            .canvas
                            .blocks
                            .iter()
                            .find(|b| board.slots.contains_key(&b.id))
                            .map(|b| b.id.clone())
                    });
                s.canvas.update(cx, |v, cx| v.present(next, cx));
                cx.notify();
            }
            if let BoardEvent::Preview { url, embed, id } = event
                && let Some(url) = preview_url(url, *embed)
            {
                s.menu = Menu::None;
                s.tools = false;
                #[cfg(windows)]
                {
                    s.recording = None;
                }
                if *embed {
                    s.canvas
                        .update(cx, |v, cx| v.mount(id.clone(), Drawer::new(url, true), cx));
                } else {
                    s.browser = Some(Drawer::new(url, false));
                }
                cx.notify();
            }
        })
    }
    pub fn close_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.browser = None;
        if self.canvas.read(cx).slide.is_some() {
            window.focus(&self.canvas.focus_handle(cx), cx);
        } else {
            window.focus(&self.input.focus_handle(cx), cx);
        }
        cx.notify();
    }
    pub fn preview_layer(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.browser.as_ref()?;

        let width = f32::from(window.viewport_size().width);
        let settings = d.work.as_ref().is_some_and(|session| session.id.is_empty());
        let w = if d.expanded {
            width - 16.
        } else if settings {
            430_f32.min(width - 24.)
        } else {
            (width * 0.49).clamp(480., 960.).min(width - 24.)
        };
        let address = d.address();
        let mut bar = div()
            .flex()
            .gap(px(4.))
            .items_center()
            .p(px(if settings { 7. } else { 10. }))
            .border_b_1()
            .border_color(theme::border());
        if d.work.is_some() {
            bar = bar.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .px_2()
                    .text_size(px(14.))
                    .child(d.url.clone()),
            );
        } else {
            for (i, (icon, tip)) in [
                ("back", "Zurück"),
                ("forward", "Weiter"),
                ("reset", "Neu laden"),
            ]
            .into_iter()
            .enumerate()
            {
                if d.embed && i < 2 {
                    continue;
                }
                bar = bar.child(ui::icon_button(("web", i), icon, tip).on_click(cx.listener(
                    move |s, _, _, _| {
                        if let Some(d) = &s.browser {
                            d.navigate(i);
                        }
                    },
                )));
            }
            bar = bar
                .child(
                    ui::button("address")
                        .flex_1()
                        .min_w_0()
                        .bg(theme::subtle())
                        .rounded(px(7.))
                        .h(px(30.))
                        .px_2()
                        .text_size(px(12.))
                        .text_color(theme::muted())
                        .gap_2()
                        .child(div().truncate().flex_1().min_w_0().child(address))
                        .child(ui::icon("copy", 13., theme::muted()))
                        .tooltip(ui::tooltip("Adresse kopieren"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let Some(d) = &s.browser {
                                cx.write_to_clipboard(ClipboardItem::new_string(d.address()));
                            }
                        })),
                )
                .child(
                    ui::icon_button("external", "external", "Im Browser öffnen").on_click(
                        cx.listener(|s, _, _, cx| {
                            if let Some(d) = &s.browser {
                                cx.open_url(&d.address());
                            }
                        }),
                    ),
                );
        }
        bar = bar
            .child(
                ui::icon_button("expand", "expand", "Größe wechseln").on_click(cx.listener(
                    |s, _, _, cx| {
                        if let Some(d) = &mut s.browser {
                            d.expanded = !d.expanded;
                            cx.notify();
                        }
                    },
                )),
            )
            .child(
                ui::icon_button("close-web", "close", "Schließen")
                    .on_click(cx.listener(|s, _, w, cx| s.close_preview(w, cx))),
            );
        let mut content = div()
            .flex_1()
            .min_h_0()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme::muted())
            .text_size(px(13.));
        if d.host.borrow().failed || !cfg!(any(windows, target_os = "macos")) {
            content = content.child("Vorschau nicht verfügbar · Bitte im Browser öffnen");
        } else {
            content = content.child(if settings {
                "Einstellungen werden geladen …"
            } else {
                "Vorschau wird geladen …"
            });
            #[cfg(any(windows, target_os = "macos"))]
            {
                content = content.child(native::surface(
                    d.host.clone(),
                    if d.work.is_some() {
                        crate::workbench::URL.to_string()
                    } else {
                        d.url.clone()
                    },
                    d.embed,
                    d.work.clone(),
                ));
            }
        }
        let panel = div()
            .absolute()
            .right_0()
            .top_0()
            .bottom_0()
            .w(px(w))
            .bg(theme::surface())
            .shadow(ui::shadow())
            .occlude()
            .flex()
            .flex_col()
            .child(bar)
            .when(d.embed, |p| {
                p.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_2()
                        .text_size(px(12.))
                        .text_color(theme::muted())
                        .child("iFrame · Eingeschränkte Vorschau")
                        .child(
                            ui::button("direct")
                                .text_color(theme::accent())
                                .child("Direkt anzeigen")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    if let Some(d) = &mut s.browser {
                                        d.embed = false;
                                        d.host = Default::default();
                                        cx.notify();
                                    }
                                })),
                        ),
                )
            })
            .child(content);
        let layer = div().absolute().inset_0().occlude().child(
            div()
                .absolute()
                .inset_0()
                .bg(theme::text().opacity(0.10))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, w, cx| s.close_preview(w, cx)),
                ),
        );
        Some(if cx.reduce_motion() {
            layer.child(panel)
        } else {
            layer.child(panel.with_animation(
                "preview-in",
                Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
                move |d, t| d.right(px((t - 1.) * w)),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn iframe_content_is_sandboxed() {
        let html = iframe("https://example.org/?x=\"<script>&");
        assert!(html.contains("sandbox=\"allow-scripts\""));
        assert!(html.contains("&quot;&lt;script&gt;&amp;"));
        assert!(!html.contains("allow-same-origin"));
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
#[gpui::test]
fn welcome_persists_the_name_once(cx: &mut gpui::TestAppContext) {
    let temp = crate::store::tests::Temp::new();
    let store = std::sync::Arc::new(temp.store());
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(store.clone(), window, cx));
    shell.update_in(cx, |s, _, cx| {
        s.welcome(cx);
        let session = s.browser.as_ref().unwrap().work.as_ref().unwrap();
        let mut data: serde_json::Value = serde_json::from_str(&session.data).unwrap();
        assert_eq!(data["tab"], "Willkommen");
        data["book"]["profiles"][0]["name"] = "Ada".into();
        let save = serde_json::json!({"book":data["book"],"welcome":true});
        session.tx.try_send(save.to_string()).unwrap();
    });
    cx.run_until_parked();
    shell.update_in(cx, |s, _, cx| {
        assert!(s.browser.is_none());
        s.prefs.update(cx, |p, _| p.flush());
        s.welcome(cx);
        assert!(s.browser.is_none());
    });
    let saved = store.settings();
    assert!(saved.name_confirmed);
    assert_eq!(saved.profiles.active_name(), "Ada");
}

/// Exercise the actual child WebView without visiting a website or using a saved canvas.
#[cfg(all(test, windows))]
#[test]
#[ignore = "requires WebView2 and an interactive desktop"]
fn native_preview_mounts_iframe() {
    use gpui::{Render, WindowOptions};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    struct Sample(
        Rc<RefCell<Host>>,
        Rc<RefCell<Host>>,
        Rc<crate::workbench::Session>,
    );
    impl Render for Sample {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .relative()
                .w(px(750.))
                .h(px(550.))
                .child(native::surface(
                    self.0.clone(),
                    "about:blank".into(),
                    true,
                    None,
                ))
                .child({
                    let editor = Drawer {
                        host: self.1.clone(),
                        ..Drawer::tool("Test".into(), self.2.clone())
                    };
                    canvas(
                        move |bounds, window, cx| {
                            let full = Bounds::new(
                                bounds.origin - gpui::point(px(8.), px(16.)),
                                gpui::size(px(720.), px(480.)),
                            );
                            editor.place(full, full.intersect(&bounds), 0.8, window, cx);
                        },
                        |_, _, _, _| {},
                    )
                    .size_full()
                })
        }
    }
    let ready = Arc::new(AtomicBool::new(false));
    let done = ready.clone();
    // Shell flushes its last viewport during application shutdown.
    let store_guard = Arc::new(crate::store::tests::Temp::new());
    let temp = store_guard.clone();
    gpui_platform::application().run(move |cx| {
        let host = Rc::new(RefCell::new(Host::default()));
        let tools = Rc::new(RefCell::new(Host::default()));
        let (tx, rx) = async_channel::bounded(64);
        let session = Rc::new(crate::workbench::Session {
            id: "test".into(),
            revision: Default::default(),
            tx,
            files: vec![],
            data: serde_json::json!({
                "tool":"app","state":{"x":1},
                "ui":{"type":"button","label":"Test","action":{"type":"set","key":"x","value":2}}
            })
            .to_string(),
        });
        let sample = Sample(host.clone(), tools.clone(), session);
        let bounds = Bounds::centered(None, gpui::size(px(800.), px(600.)), cx);
        let options = WindowOptions {
            show: false,
            focus: false,
            window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |_, cx| cx.new(|_| sample));
        cx.spawn(async move |cx| {
            let handle: gpui::AnyWindowHandle = opened.await.unwrap().into();
            handle
                .update(cx, |_, window, cx| {
                    let _ = window.draw(cx);
                })
                .unwrap();
            let check =
                "document.querySelector('iframe')?.getAttribute('sandbox') === 'allow-scripts'";
            let mut ok = false;
            let mut wheel = false;
            for _ in 0..100 {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if !ok && let Some(view) = &tools.borrow().view {
                    let _ = view.evaluate_script(include_str!("../workbench/test.js"));
                    while let Ok(s) = rx.try_recv() {
                        if s.contains("failure") {
                            eprintln!("{s}");
                        }
                        if s.contains("wheel") {
                            wheel = true;
                        }
                        if s.contains("passed") && wheel {
                            ok = true;
                        }
                    }
                }
                if (done.load(Ordering::Acquire) && ok) || host.borrow().failed {
                    break;
                }
                if let Some(view) = &host.borrow().view {
                    let seen = done.clone();
                    let _ = view.evaluate_script_with_callback(check, move |result| {
                        if result == "true" {
                            seen.store(true, Ordering::Release);
                        }
                    });
                }
            }
            if !ok || !restored_editors(cx, &temp).await {
                done.store(false, Ordering::Release);
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(ready.load(Ordering::Acquire));
}

/// A hidden native window reports a zero-sized viewport, so the fixture
/// gives its canvas explicit dimensions and keeps the production shell alive.
/// Start a real shell from disk with no current document pointer, then return
/// to the board from a new canvas. Both WebViews must receive their own data.
#[cfg(all(test, windows))]
async fn restored_editors(cx: &mut gpui::AsyncApp, temp: &crate::store::tests::Temp) -> bool {
    use crate::store::Document;
    struct Fixture(Entity<Shell>);
    impl gpui::Render for Fixture {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(1260.))
                .h(px(860.))
                .child(self.0.read(cx).canvas.clone())
        }
    }
    use agentix_core::model::{Block, Kind, Pin};
    use std::sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    };
    let store = Arc::new(temp.store());
    let mut doc = Document::default();
    for (i, name) in ["spreadsheet", "whiteboard"].into_iter().enumerate() {
        doc.canvas.blocks.push(Block {
            id: name.into(),
            kind: Kind::Tool,
            body: serde_json::json!({"tool":name,"state":{"cells":{"A1":"saved"}}}).to_string(),
            pin: Some(Pin {
                x: i as f32 * 550.,
                y: 0.,
                w: Some(516.),
            }),
            ..Default::default()
        });
    }
    store.save("1", store.version(), &doc).unwrap();
    let opened = cx.update(|cx| {
        let bounds = Bounds::centered(None, gpui::size(px(1260.), px(860.)), cx);
        cx.open_window(
            gpui::WindowOptions {
                show: false,
                focus: false,
                window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| Fixture(cx.new(|cx| Shell::new(store, window, cx)))),
        )
    });
    let window = opened.await.unwrap();
    for pass in 0..2 {
        let ready = Arc::new(AtomicU8::new(0));
        if pass == 1 {
            window
                .update(cx, |f, w, cx| {
                    f.0.update(cx, |s, cx| {
                        s.open(None, w, cx);
                        s.open(Some("1".into()), w, cx);
                    });
                    cx.notify();
                })
                .unwrap();
        }
        for _ in 0..80 {
            let handle: gpui::AnyWindowHandle = window.into();
            handle
                .update(cx, |_, w, cx| {
                    let _ = w.draw(cx);
                })
                .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            window
                .update(cx, |f, _, cx| {
                    let s = f.0.read(cx);
                    for (id, bit, script) in [
                        (
                            "spreadsheet",
                            1,
                            "document.querySelector('.sheet td input')?.value==='saved'",
                        ),
                        (
                            "whiteboard",
                            2,
                            "document.querySelector('.drawing canvas')?.clientWidth>200",
                        ),
                    ] {
                        if let Some(editor) = s.canvas.read(cx).editors.get(id)
                            && let Some(view) = &editor.host.borrow().view
                        {
                            let ready = ready.clone();
                            let _ = view.evaluate_script_with_callback(script, move |r| {
                                if r == "true" {
                                    ready.fetch_or(bit, Ordering::Release);
                                }
                            });
                        }
                    }
                })
                .unwrap();
            if ready.load(Ordering::Acquire) == 3 {
                break;
            }
        }
        if ready.load(Ordering::Acquire) != 3 {
            eprintln!(
                "Restored editor check {pass}: {}",
                ready.load(Ordering::Acquire)
            );
            return false;
        }
    }
    true
}

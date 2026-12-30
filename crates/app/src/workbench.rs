//! User-imported files are copied to opaque, local names. The isolated tool page
//! receives only its own data and assets, never a filesystem path or shell API.
use crate::{board::BoardEvent, browser::Drawer, shell::Shell};
use agentix_core::model::{Block, Kind, Width};
use gpui::{Context, PathPromptOptions};
use serde_json::{Value, json};
#[cfg(any(windows, target_os = "macos"))]
use std::borrow::Cow;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    rc::Rc,
};

pub struct Session {
    pub id: String,
    pub revision: std::cell::Cell<u64>,
    pub tx: async_channel::Sender<String>,
    pub data: String,
    pub files: Vec<PathBuf>,
}

#[cfg(windows)]
pub const URL: &str = "http://work.localhost/";
#[cfg(not(windows))]
pub const URL: &str = "work://localhost/";

#[cfg(any(windows, target_os = "macos"))]
impl Session {
    pub fn configure<'a>(&self, b: wry::WebViewBuilder<'a>) -> wry::WebViewBuilder<'a> {
        let data = self.data.clone();
        let files = self.files.clone();
        let tx = self.tx.clone();
        b.with_ipc_handler(move |req| {
            if req.body().len() < 1_200_000 {
                let _ = tx.try_send(req.into_body());
            }
        })
        .with_custom_protocol("work".into(), move |_, req| {
            use wry::http::Response;
            let (mime, bytes): (&str, Cow<'static, [u8]>) = match req.uri().path() {
                "/" => (
                    "text/html; charset=utf-8",
                    Cow::Borrowed(include_bytes!("../workbench/index.html")),
                ),
                "/land.json" => (
                    "application/json",
                    Cow::Borrowed(include_bytes!("../workbench/land.json")),
                ),
                "/tools.js" => (
                    "text/javascript",
                    Cow::Borrowed(include_bytes!("../workbench/tools.js")),
                ),
                "/app.js" => (
                    "text/javascript",
                    Cow::Borrowed(include_bytes!("../workbench/app.js")),
                ),
                "/vendor.js" => (
                    "text/javascript",
                    Cow::Borrowed(include_bytes!("../workbench/vendor.js")),
                ),
                "/pdf.min.mjs" => (
                    "text/javascript",
                    Cow::Borrowed(include_bytes!("../workbench/pdf.min.mjs")),
                ),
                "/pdf.worker.min.mjs" => (
                    "text/javascript",
                    Cow::Borrowed(include_bytes!("../workbench/pdf.worker.min.mjs")),
                ),
                "/Geist400.ttf" => (
                    "font/ttf",
                    Cow::Borrowed(include_bytes!("../fonts/Geist400.ttf")),
                ),
                "/Geist600.ttf" => (
                    "font/ttf",
                    Cow::Borrowed(include_bytes!("../fonts/Geist600.ttf")),
                ),
                "/claude.svg" => (
                    "image/svg+xml",
                    Cow::Borrowed(include_bytes!("../brands/claude.svg")),
                ),
                "/codex.svg" => (
                    "image/svg+xml",
                    Cow::Borrowed(include_bytes!("../brands/codex.svg")),
                ),
                "/data" => ("application/json", Cow::Owned(data.as_bytes().to_vec())),
                path => {
                    let Some(file) = path
                        .strip_prefix("/file/")
                        .and_then(|n| n.parse::<usize>().ok())
                        .and_then(|i| files.get(i))
                    else {
                        return Response::builder()
                            .status(404)
                            .body(Cow::Borrowed(&[][..]))
                            .unwrap();
                    };
                    match fs::read(file) {
                        Ok(v) => ("application/octet-stream", Cow::Owned(v)),
                        Err(_) => {
                            return Response::builder()
                                .status(404)
                                .body(Cow::Borrowed(&[][..]))
                                .unwrap();
                        }
                    }
                }
            };
            Response::builder()
                .header("Content-Type", mime)
                .header("Cache-Control", "no-store")
                .header("X-Content-Type-Options", "nosniff")
                .body(bytes)
                .unwrap()
        })
    }
}
fn file_kind(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => "gallery",
        "md" | "markdown" | "txt" => "document",
        "csv" | "tsv" | "xlsx" => "data",
        "json" => "json",
        "mp3" | "wav" | "m4a" | "ogg" | "flac" => "audio",
        "mp4" | "webm" | "mov" => "video",
        "obj" | "glb" => "model",
        "pdf" => "pdf",
        _ => return None,
    })
}

fn import(paths: Vec<PathBuf>, root: &Path) -> Result<Vec<Block>, String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let mut blocks = Vec::new();
    let mut images = vec![];
    let mut total = 0;
    for path in paths {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let Some(tool) = file_kind(&ext) else {
            return Err(format!("Format nicht unterstützt · {name}"));
        };
        let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
        total += meta.len();
        if !meta.is_file() || meta.len() > 128 << 20 || total > 256 << 20 {
            return Err("Maximal 128 MB pro Datei und 256 MB insgesamt".into());
        }
        let mut body = json!({"tool":tool,"state":{},"ext":ext});
        if matches!(tool, "document" | "json") {
            if meta.len() > 500_000 {
                return Err("Textdateien bis 500 KB werden unterstützt.".into());
            }
            let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
            if tool == "json" {
                serde_json::from_str::<Value>(&text).map_err(|e| e.to_string())?;
            }
            body["text"] = text.into();
        } else {
            let mut out = tempfile::Builder::new()
                .prefix("asset-")
                .rand_bytes(24)
                .tempfile_in(root)
                .map_err(|e| e.to_string())?;
            let source = fs::File::open(&path).map_err(|e| e.to_string())?;
            std::io::copy(&mut source.take(meta.len()), &mut out).map_err(|e| e.to_string())?;
            let (_, saved) = out.keep().map_err(|e| e.to_string())?;
            let file =
                json!({"key":saved.file_name().unwrap().to_string_lossy(),"name":name,"ext":ext});
            if tool == "gallery" {
                images.push(file);
                continue;
            }
            body["files"] = json!([file]);
            body["summary"] = format!("{name} · {} KB", meta.len().div_ceil(1024)).into();
        }
        blocks.push(Block {
            kind: Kind::Tool,
            title: Some(name),
            body: body.to_string(),
            width: Width::Full,
            ..Default::default()
        });
    }
    if !images.is_empty() {
        blocks.push(Block{kind:Kind::Tool,title:Some("Galerie".into()),body:json!({"tool":"gallery","summary":format!("{} Bilder",images.len()),"files":images,"state":{}}).to_string(),width:Width::Full,..Default::default()});
    }
    Ok(blocks)
}
impl Shell {
    pub fn choose_files(&mut self, cx: &mut Context<Self>) {
        let files = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Importieren".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(files))) = files.await {
                let _ = this.update(cx, |s, cx| s.import_files(files, cx));
            }
        })
        .detach();
    }
    pub fn import_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        if paths.len() > 32 {
            self.notice = Some("Bis zu 32 Dateien pro Import".into());
            cx.notify();
            return;
        }
        let root = self.prefs.read(cx).store.assets();
        let board = self.board.clone();
        self.notice = Some("Dateien werden importiert …".into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { import(paths, &root) })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.notice = None;
                match result {
                    Ok(blocks) => board.update(cx, |b, cx| {
                        b.add_blocks(blocks, cx);
                    }),
                    Err(msg) => s.notice = Some(msg),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub fn open_tool(&mut self, id: String, cx: &mut Context<Self>) {
        if self
            .canvas
            .read(cx)
            .editors
            .get(&id)
            .is_some_and(|p| !p.failed())
        {
            return;
        }
        let b = self.board.read(cx);
        let Some(block) = agentix_core::bindings::resolve(&b.canvas)
            .into_iter()
            .find(|b| b.id == id && b.kind == Kind::Tool && !b.streaming)
        else {
            return;
        };
        let Ok(mut spec) = serde_json::from_str::<Value>(agentix_blocks::unfenced(&block.body))
        else {
            return;
        };
        if !spec.is_object() {
            return;
        }
        spec["inline"] = json!(true);
        spec["localAsr"] = json!(cfg!(windows));
        spec["title"] = json!(block.title);
        let root = self.prefs.read(cx).store.assets();
        let files = spec["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| f["key"].as_str())
            .filter(|k| {
                k.starts_with("asset-")
                    && k.len() == 30
                    && k.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            })
            .map(|k| root.join(k))
            .collect();
        let (tx, rx) = async_channel::bounded::<String>(64);
        let session = Rc::new(Session {
            id: id.clone(),
            revision: std::cell::Cell::new(b.slots.get(&id).map_or(0, |slot| slot.revision)),
            tx,
            data: spec.to_string(),
            files,
        });
        let panel = Drawer::tool(
            block.title.unwrap_or_else(|| "Werkzeug".into()),
            session.clone(),
        );
        self.canvas
            .update(cx, |v, cx| v.mount(id.clone(), panel, cx));
        let board = self.board.clone();
        let session = Rc::downgrade(&session);
        cx.spawn(async move |this, cx| {
            while let Ok(raw) = rx.recv().await {
                let Ok(msg) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                #[cfg(windows)]
                if let Some(audio) = msg["audio"].as_str() {
                    let encoded = audio.to_owned();
                    let result = cx
                        .background_executor()
                        .spawn(async move { crate::dictation::decode_clip(encoded) })
                        .await;
                    let _ = this.update(cx, |s, cx| {
                        if let Some(active) = session.upgrade()
                            && let Some(drawer) = s.canvas.read(cx).editors.get(&id)
                            && drawer.owns(&active)
                        {
                            drawer.audio_result(result);
                        }
                    });
                    continue;
                }
                if this
                    .update(cx, |s, cx| {
                        if s.board != board
                            || !session.upgrade().is_some_and(|active| {
                                s.canvas
                                    .read(cx)
                                    .editors
                                    .get(&id)
                                    .is_some_and(|d| d.owns(&active))
                            })
                        {
                            return;
                        }
                        if let Some(key) = msg["canvasKey"].as_str() {
                            match key {
                                "b" => {
                                    s.sidebar.open = !s.sidebar.open;
                                    s.sidebar.animate();
                                    if s.sidebar.open {
                                        s.list_canvases(None, cx);
                                    }
                                    cx.notify();
                                }
                                "0" => s.canvas.update(cx, |v, cx| v.zoom_reset(cx)),
                                "-" | "+" | "=" => {
                                    s.canvas.update(cx, |v, cx| v.zoom_step(key != "-", cx))
                                }
                                "Escape" => {
                                    if s.canvas.read(cx).slide.is_some() {
                                        s.canvas.update(cx, |v, cx| v.present(None, cx));
                                    }
                                    s.focus_draft = true;
                                    cx.notify();
                                }
                                _ => {}
                            }
                            return;
                        }
                        if let Some(w) = msg["wheel"].as_array().filter(|v| v.len() == 5) {
                            s.canvas.update(cx, |v, cx| {
                                if let Some((origin, z)) =
                                    v.editors.get(&id).and_then(|d| d.scroll_origin())
                                {
                                    let n = |i: usize| {
                                        w[i].as_f64().unwrap_or_default().clamp(-10000., 10000.)
                                            as f32
                                            * z
                                    };
                                    let at = v.local(
                                        origin + gpui::point(gpui::px(n(2)), gpui::px(n(3))),
                                    );
                                    v.web_scroll((n(0), n(1)), at, w[4] == true, cx);
                                }
                            });
                            return;
                        }
                        if msg["attach"] == true {
                            s.choose_files(cx);
                            return;
                        }
                        // Workbench pages can only stage a visible attachment. Sending
                        // remains a separate native user action.
                        if let Some(encoded) = msg["preview"].as_str() {
                            use base64::Engine;
                            if board.read(cx).attachments.len() >= 4 {
                                s.notice = Some("Maximal vier Bildanhänge".into());
                            } else if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded)
                                && bytes.starts_with(&[0xff, 0xd8, 0xff])
                            {
                                board.update(cx, |b,cx| {
                                    b.attachments.push(std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, bytes)));
                                    b.select(&id, false, cx);
                                });
                                s.focus_draft = true;
                                s.notice = Some("Bildausschnitt angehängt · Frage eingeben oder diktieren".into());
                            }
                            cx.notify();
                            return;
                        }
                        board.update(cx, |b, cx| {
                            if let Some(patch) = msg.get("patch") {
                                b.tool_edit(&id, patch, cx);
                                if let Some(session) = session.upgrade()
                                    && let Some(slot) = b.slots.get(&id)
                                {
                                    session.revision.set(slot.revision);
                                }
                            }
                            if let Some(action) = msg.get("action") {
                                b.action(&id, action, cx);
                            }
                            if let Some(part) = msg["part"].as_str() {
                                if b.selected.as_slice() != [id.as_str()] { b.select(&id, false, cx); }
                                cx.emit(BoardEvent::Draft(format!(
                                    "[{} · {}] ",
                                    id,
                                    part.chars().take(6000).collect::<String>()
                                )));
                            }
                        });
                        if msg.get("part").is_some() || msg["action"]["type"] == "draft" {
                            s.focus_draft = true;
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
}
#[test]
fn isolated_import() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("photo.webp");
    fs::write(&p, b"photo").unwrap();
    let blocks = import(vec![p.clone(), p.clone()], dir.path()).unwrap();
    let data: Value = serde_json::from_str(&blocks[0].body).unwrap();
    let key = data["files"][0]["key"].as_str().unwrap();
    assert_eq!(key.len(), 30);
    assert_ne!(data["files"][1]["key"], key);
    assert_eq!(
        fs::read(dir.path().join(key)).unwrap(),
        fs::read(p).unwrap()
    );
    assert!(import(vec![dir.path().join("bad.exe")], dir.path()).is_err());
}

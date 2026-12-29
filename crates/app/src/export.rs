//! Offline document export. Only materialized, explicitly included blocks enter the file.
use crate::shell::Shell;
use agentix_core::{
    bindings::resolve,
    model::{Canvas, Kind},
};
use gpui::Context;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

type Images = std::collections::HashMap<String, std::sync::Arc<gpui::RenderImage>>;
fn encoded(img: &gpui::RenderImage) -> Option<String> {
    use base64::Engine;
    use image::ImageEncoder;
    let mut pixels = img.as_bytes(0)?.to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let size = img.size(0);
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(
            &pixels,
            size.width.0 as u32,
            size.height.0 as u32,
            image::ExtendedColorType::Rgba8,
        )
        .ok()?;
    Some(base64::engine::general_purpose::STANDARD.encode(png))
}

fn document(canvas: &Canvas, selection: Option<&[String]>, images: &Images) -> String {
    let hidden = crate::choices::hidden(canvas);
    let blocks: Vec<_> = resolve(canvas)
        .into_iter()
        .filter(|b| !hidden.contains(&b.id) && selection.is_none_or(|ids| ids.contains(&b.id)))
        .map(|b| {
            let body = agentix_blocks::unfenced(&b.body);
            let mut data = if b.kind.is_json() {
                serde_json::from_str::<Value>(body).unwrap_or(Value::Null)
            } else {
                Value::String(body.into())
            };
            if b.kind == Kind::Iframe {
                data = json!({"label":data["label"],"description":data["description"]});
            }
            if b.kind == Kind::Image {
                data =
                    json!({"alt":data["alt"],"png":images.get(&b.id).and_then(|img|encoded(img))});
            }
            if b.kind == Kind::Tool
                && let Some(map) = data.as_object_mut()
            {
                map.remove("files");
            }
            if b.kind == Kind::Live {
                data = json!({"value":data["value"],"unit":data["unit"]});
            }
            json!({"title":b.title,"kind":b.kind.as_str(),"width":b.width.as_str(),"data":data})
        })
        .collect();
    let payload = json!({"title":canvas.title,"blocks":blocks})
        .to_string()
        .replace('<', "\\u003c")
        .replace('&', "\\u0026");
    include_str!("export.html").replace("%%DATA%%", &payload)
}

impl Shell {
    pub fn export(&mut self, ext: &'static str, only: bool, cx: &mut Context<Self>) {
        let dir = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let dialog = cx.prompt_for_new_path(&dir, Some(&format!("Agentix.{ext}")));
        let b = self.board.read(cx);
        let canvas = b.canvas.clone();
        let selected = only.then(|| b.selected.clone());
        let images = b
            .slots
            .iter()
            .filter_map(|(id, slot)| Some((id.clone(), slot.view.read(cx).export_image()?)))
            .collect();
        cx.spawn(async move |this, cx| {
            let mut dest = match dialog.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) => return,
                _ => {
                    let _ = this.update(cx, |s, cx| {
                        s.notice = Some("Speicherdialog nicht verfügbar".into());
                        cx.notify();
                    });
                    return;
                }
            };
            if !dest
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case(ext))
            {
                dest.as_mut_os_string().push(format!(".{ext}"));
                if dest.exists() {
                    let _ = this.update(cx, |s, cx| {
                        s.notice =
                            Some("Datei existiert bereits. Bitte anderen Namen wählen.".into());
                        cx.notify();
                    });
                    return;
                }
            }
            let _ = this.update(cx, |s, cx| {
                s.notice = Some("Export läuft …".into());
                cx.notify();
            });
            let (tx, rx) = async_channel::bounded(1);
            std::thread::spawn(move || {
                let html = document(&canvas, selected.as_deref(), &images);
                let result = save(&html, &dest, ext)
                    .map(|_| format!("Gespeichert · {}", dest.display()))
                    .unwrap_or_else(|e| format!("Export fehlgeschlagen · {e}"));
                let _ = tx.send_blocking(result);
            });
            if let Ok(msg) = rx.recv().await {
                let _ = this.update(cx, |s, cx| {
                    s.notice = Some(msg);
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

fn browser() -> Option<PathBuf> {
    [
        "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
        "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
        "C:/Program Files/Google/Chrome/Application/chrome.exe",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/usr/bin/chromium",
        "/usr/bin/google-chrome",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
}
fn save(html: &str, dest: &Path, ext: &str) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    if ext == "html" {
        return fs::write(dest, html).map_err(io);
    }
    let exe = browser().ok_or("Edge oder Chrome erforderlich")?;
    let dir = tempfile::tempdir().map_err(io)?;
    let src = dir.path().join("canvas.html");
    fs::write(&src, html).map_err(io)?;
    let run = |height: u32| -> Result<Vec<u8>, String> {
        let out = dir.path().join(format!("canvas-{height}.{ext}"));
        let mut command = Command::new(&exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command
            .args([
                "--headless=new",
                "--disable-extensions",
                "--disable-background-networking",
                "--no-first-run",
                "--no-default-browser-check",
                "--hide-scrollbars",
                "--force-color-profile=srgb",
                "--force-device-scale-factor=1",
                "--no-pdf-header-footer",
            ])
            .arg(format!(
                "--user-data-dir={}",
                dir.path().join(format!("profile-{height}")).display()
            ))
            .arg(format!("--window-size=1440,{height}"))
            .arg(format!(
                "--{}={}",
                if ext == "png" {
                    "screenshot"
                } else {
                    "print-to-pdf"
                },
                out.display()
            ))
            .arg(format!(
                "{}#{ext}",
                url::Url::from_file_path(&src).map_err(|_| "Dateipfad")?
            ))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(io)?;
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().map_err(io)? {
                if !status.success() {
                    return Err("Browser konnte Datei nicht erstellen".into());
                }
                // Edge may return from its launcher before the rendering process exits.
                if let Ok(bytes) = fs::read(&out)
                    && (bytes.ends_with(b"%%EOF\n")
                        || bytes.ends_with(b"%%EOF")
                        || bytes.ends_with(b"IEND\xae\x42\x60\x82"))
                {
                    return Ok(bytes);
                }
            }
            if start.elapsed() > Duration::from_secs(20) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Zeitlimit erreicht".into());
            }
            std::thread::sleep(Duration::from_millis(80));
        }
    };
    if ext == "pdf" {
        let bytes = run(900)?;
        if !bytes.starts_with(b"%PDF") {
            return Err("PDF ungültig".into());
        }
        return fs::write(dest, bytes).map_err(io);
    }
    // A colored rule at the document end lets us crop without relying on browser stdout.
    for height in [2000, 6000, 16000] {
        let img = image::load_from_memory(&run(height)?)
            .map_err(|e| e.to_string())?
            .into_rgb8();
        if let Some(y) = (0..img.height()).find(|&y| {
            [0.10, 0.5, 0.90]
                .iter()
                .all(|f| img.get_pixel((img.width() as f32 * f) as u32, y).0 == [18, 129, 231])
        }) {
            return image::imageops::crop_imm(&img, 0, 0, img.width(), y)
                .to_image()
                .save_with_format(dest, image::ImageFormat::Png)
                .map_err(|e| e.to_string());
        }
    }
    Err("Canvas zu lang für PNG. Bitte PDF oder Auswahl verwenden.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentix_core::model::Block;
    #[test]
    fn exports_exclude_the_picker_and_other_previews() {
        let choice=Block{
            id:"picker".into(),kind:Kind::Variants,title:Some("choose me".into()),
            body:r#"{"selected":"a","options":[{"value":"a","blocks":["a"]},{"value":"b","blocks":["b"]}]}"#.into(),
            ..Default::default()
        };
        let canvas = Canvas {
            title: None,
            blocks: vec![
                choice,
                Block {
                    id: "a".into(),
                    body: "kept design".into(),
                    ..Default::default()
                },
                Block {
                    id: "b".into(),
                    body: "other design".into(),
                    ..Default::default()
                },
            ],
        };
        let doc = document(&canvas, None, &Images::new());
        assert!(doc.contains("kept design"));
        assert!(!doc.contains("other design"));
        assert!(!doc.contains("choose me"));
    }

    #[test]
    fn selection_is_inert_and_scoped() {
        let canvas = Canvas {
            title: Some("</script><script>bad".into()),
            blocks: vec![
                Block {
                    id: "a".into(),
                    body: "kept".into(),
                    ..Default::default()
                },
                Block {
                    id: "b".into(),
                    body: "excluded".into(),
                    ..Default::default()
                },
            ],
        };
        let doc = document(&canvas, Some(&["a".into()]), &Images::new());
        assert!(!doc.contains("<script>bad"));
        assert!(doc.contains("kept"));
        assert!(!doc.contains("excluded"));
    }
    #[test]
    #[ignore = "uses an installed browser"]
    fn render_files() {
        let tmp = tempfile::tempdir().unwrap();
        let html = document(
            &Canvas {
                title: Some("Test".into()),
                blocks: vec![Block {
                    body: "Hello".into(),
                    ..Default::default()
                }],
            },
            None,
            &Images::new(),
        );
        for ext in ["pdf", "png"] {
            save(&html, &tmp.path().join(ext), ext).unwrap();
        }
    }
}

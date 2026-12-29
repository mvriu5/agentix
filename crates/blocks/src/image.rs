//! Pictures from the web or from disk.

use crate::public_net;
use crate::{BlockEvent, BlockView, Content, background, fitted, is_web, note, skeleton, theme};
use ::image::{DynamicImage, Frame, ImageDecoder, ImageReader, Limits, imageops::FilterType};
use gpui::{
    AnyElement, Context, MouseButton, ObjectFit, RenderImage, SharedString, div, img, prelude::*, px,
};
use serde_json::Value;
use std::{
    fs::File,
    io::{Cursor, Read},
    path::{Component, Path, PathBuf, Prefix},
    sync::Arc,
    time::Duration,
};

const MAX_BYTES: u64 = 20 << 20;
/// Longest side that is kept. More is not visible and costs graphics memory.
const MAX_SIDE: u32 = 4096;
/// Portrait pictures would otherwise be taller than the window.
const MAX_HEIGHT: f32 = 720.;

pub struct ImageView {
    src: String,
    alt: SharedString,
    state: State,
}

enum State {
    Loading,
    Ready(Arc<RenderImage>),
    Failed(&'static str),
}

impl BlockView {
    /// Share the already decoded frame without opening a path or requesting a URL again.
    pub fn export_image(&self) -> Option<Arc<RenderImage>> {
        match &self.content {
            Content::Image(ImageView { state: State::Ready(image), .. }) => Some(image.clone()),
            _ => None,
        }
    }

    pub(crate) fn read_image(&mut self, json: &Value, cx: &mut Context<Self>) -> Result<(), String> {
        let text = |key: &str| json.get(key).and_then(Value::as_str).unwrap_or_default().trim();
        let src = text("src");
        if src.is_empty() {
            return Err("Dem Bild fehlt die Adresse.".into());
        }
        let alt: SharedString = text("alt").to_owned().into();
        if let Content::Image(image) = &mut self.content
            && image.src == src
        {
            image.alt = alt;
            return Ok(());
        }
        let before = std::mem::replace(
            &mut self.content,
            Content::Image(ImageView { src: src.into(), alt, state: State::Loading }),
        );
        if let Content::Image(ImageView { state: State::Ready(image), .. }) = before {
            cx.drop_image(image, None);
        }
        self.load_image(cx);
        Ok(())
    }

    fn load_image(&mut self, cx: &mut Context<Self>) {
        let Content::Image(image) = &mut self.content else {
            return;
        };
        image.state = State::Loading;
        let src = image.src.clone();
        let base = self.base.clone();
        let work = {
            let src = src.clone();
            move || load(&src, &base)
        };
        background(cx, work, move |view, result, cx| {
            let Content::Image(image) = &mut view.content else {
                return;
            };
            if image.src != src {
                return;
            }
            image.state = match result.unwrap_or(Err("Das Bild ist beschädigt.")) {
                Ok(image) => State::Ready(image),
                Err(reason) => State::Failed(reason),
            };
            cx.emit(BlockEvent::Resized);
            cx.notify();
        });
    }
}

impl ImageView {
    pub fn render(&self, scale: f32, cx: &mut Context<BlockView>) -> AnyElement {
        let s = move |v: f32| px(v * scale);
        let image = match &self.state {
            State::Loading => return skeleton(crate::Kind::Image, scale),
            State::Failed(reason) => return self.failure(reason, scale, cx),
            State::Ready(image) => image,
        };
        let size = image.size(0);
        let (w, h) = (i32::from(size.width) as f32, i32::from(size.height) as f32);
        let ratio = w / h;
        div()
            .w_full()
            .child(fitted(
                s(w.min(MAX_HEIGHT * ratio)),
                ratio,
                img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .rounded(s(8.)),
            ))
            .when(!self.alt.is_empty(), |el| {
                el.child(
                    div()
                        .mt(s(8.))
                        .text_size(s(13.))
                        .line_height(s(18.))
                        .text_color(theme::muted())
                        .child(self.alt.clone()),
                )
            })
            .into_any_element()
    }

    fn failure(&self, reason: &str, scale: f32, cx: &mut Context<BlockView>) -> AnyElement {
        let s = move |v: f32| px(v * scale);
        let link = crate::preview_url(&self.src, false);
        let action = move |id: &'static str| {
            div()
                .id(id)
                .cursor_pointer()
                .text_size(s(13.))
                .line_height(s(20.))
                .text_color(theme::accent())
                .hover(|el| el.underline())
                // The app would otherwise drag or select the block.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        div()
            .w_full()
            .p(s(16.))
            .rounded(s(8.))
            .bg(theme::subtle())
            .child(
                div()
                    .text_size(s(14.))
                    .line_height(s(20.))
                    .child(if self.alt.is_empty() { "Bild".into() } else { self.alt.clone() }),
            )
            .child(note(reason, scale))
            .child(
                div()
                    .mt(s(8.))
                    .flex()
                    .gap(s(16.))
                    .child(
                        action("retry")
                            .flex_none()
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.load_image(cx);
                                cx.notify();
                            }))
                            .child("Erneut laden"),
                    )
                    .map(|el| match link {
                        Some(link) => el.child(
                            action("link")
                                .min_w_0()
                                .truncate()
                                .child(link.clone())
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(BlockEvent::Preview(link.clone()));
                                })),
                        ),
                        None => el.child(div().min_w_0().truncate().child(note(&self.src, scale))),
                    }),
            )
            .into_any_element()
    }
}

fn load(src: &str, base: &Path) -> Result<Arc<RenderImage>, &'static str> {
    let bytes = if is_web(src) { download(src)? } else { read(src, base)? };
    decode(bytes)
}

/// Wikimedia asks apps to load thumbnails in one of its fixed widths and soon
/// refuses the often huge originals and other widths.
fn wikimedia_thumbnail(url: &str) -> Option<String> {
    let path = url.strip_prefix("https://upload.wikimedia.org/wikipedia/")?;
    let path = path.split(['?', '#']).next()?;
    let mut parts: Vec<_> = path.split('/').collect();
    if parts.get(1) == Some(&"thumb") {
        parts.remove(1);
        parts.pop();
    }
    let [wiki, a, ab, name] = parts[..] else {
        return None;
    };
    let ending = name.rsplit('.').next()?.to_ascii_lowercase();
    let suffix = match ending.as_str() {
        "jpg" | "jpeg" | "png" | "webp" => "",
        "svg" => ".png",
        _ => return None,
    };
    Some(format!(
        "https://upload.wikimedia.org/wikipedia/{wiki}/thumb/{a}/{ab}/{name}/1280px-{name}{suffix}"
    ))
}

fn download(url: &str) -> Result<Vec<u8>, &'static str> {
    // The original is the fallback for pictures narrower than the thumbnail.
    if let Some(bytes) = wikimedia_thumbnail(url).and_then(|url| fetch(&url).ok()) {
        return Ok(bytes);
    }
    fetch(url)
}

fn fetch(url: &str) -> Result<Vec<u8>, &'static str> {
    const FAILED: &str = "Das Bild ist nicht erreichbar.";
    let url = reqwest::Url::parse(url).map_err(|_| FAILED)?;
    if !public_net::allowed(&url) {
        return Err("Diese Adresse ist nicht erlaubt.");
    }
    let client = reqwest::blocking::Client::builder()
        .dns_resolver(Arc::new(public_net::PublicDns))
        .user_agent("Agentix/0.1")
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(25))
        .redirect(public_net::redirects())
        .build()
        .map_err(|_| FAILED)?;
    let request = || {
        client
            .get(url.clone())
            .header("Accept", "image/webp,image/png,image/jpeg,image/gif,image/*;q=0.8")
            .send()
            .map_err(|_| FAILED)
    };
    let mut response = request()?;
    if matches!(response.status().as_u16(), 429 | 503) {
        let wait = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()?.parse().ok())
            .unwrap_or(3);
        if wait <= 10 {
            std::thread::sleep(Duration::from_secs(wait));
            response = request()?;
        }
    }
    if !response.status().is_success() {
        return Err(match response.status().as_u16() {
            404 | 410 => "Das Bild gibt es unter dieser Adresse nicht.",
            401 | 403 => "Die Website gibt das Bild nicht heraus.",
            429 | 503 => "Die Website ist gerade überlastet.",
            _ => FAILED,
        });
    }
    let page = response
        .headers()
        .get("content-type")
        .is_some_and(|v| v.as_bytes().starts_with(b"text/html"));
    if page {
        return Err("Die Adresse führt zu einer Website, nicht zu einem Bild.");
    }
    limited(response, FAILED)
}

fn limited(source: impl Read, failed: &'static str) -> Result<Vec<u8>, &'static str> {
    let mut bytes = Vec::new();
    source
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| failed)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Das Bild ist größer als 20 MB.");
    }
    Ok(bytes)
}

fn read(src: &str, base: &Path) -> Result<Vec<u8>, &'static str> {
    const FAILED: &str = "Die Datei ist nicht lesbar.";
    let path = local_path(src, base).ok_or("Diese Adresse ist nicht erlaubt.")?;
    let file = File::open(&path).map_err(|_| "Die Datei gibt es nicht.")?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err(FAILED);
    }
    limited(file, FAILED)
}

/// Opening a network path sends the user's Windows credentials to that server, and a device
/// path can hang, so only files on a drive are allowed.
fn local_path(src: &str, base: &Path) -> Option<PathBuf> {
    let decoded;
    let src = match src.strip_prefix("file:///") {
        Some(path) => {
            decoded = path.replace("%20", " ");
            &decoded
        }
        None => src,
    };
    let slashes = |c| c == '/' || c == '\\';
    if src.starts_with(slashes) && src[1..].starts_with(slashes) || src.contains(['\0', '%']) {
        return None;
    }
    let path = Path::new(src);
    let mut components = path.components();
    match components.next()? {
        Component::Prefix(prefix) if !matches!(prefix.kind(), Prefix::Disk(_)) => return None,
        Component::Prefix(_) if !path.is_absolute() => return None,
        _ => {}
    }
    for part in path.components() {
        if let Component::Normal(part) = part {
            let part = part.to_str()?;
            let stem = part.split(['.', ' ']).next()?.to_ascii_uppercase();
            let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
                || stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT"));
            // A colon behind the drive names a hidden stream of a file.
            if device || part.contains(':') {
                return None;
            }
        }
    }
    Some(base.join(path))
}

fn decode(bytes: Vec<u8>) -> Result<Arc<RenderImage>, &'static str> {
    const UNKNOWN: &str = "Dieses Bildformat wird nicht unterstützt.";
    const BROKEN: &str = "Das Bild ist beschädigt oder zu groß.";
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| UNKNOWN)?;
    if reader.format().is_none() {
        return Err(UNKNOWN);
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(512 << 20);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| BROKEN)?;
    let orientation = decoder.orientation();
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| BROKEN)?;
    if let Ok(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    if image.width().max(image.height()) > MAX_SIDE {
        image = image.resize(MAX_SIDE, MAX_SIDE, FilterType::Triangle);
    }
    if image.width() == 0 || image.height() == 0 {
        return Err(BROKEN);
    }
    let mut pixels = image.into_rgba8();
    // GPUI wants BGRA.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_on_a_drive_are_opened() {
        let base = Path::new(r"C:\work");
        let ok = |src| local_path(src, base);
        assert_eq!(ok("a/b.png"), Some(base.join("a/b.png")));
        assert_eq!(ok(r"D:\x\b.png"), Some(r"D:\x\b.png".into()));
        assert_eq!(ok("file:///C:/my%20x/b.png"), Some("C:/my x/b.png".into()));
        for src in [
            r"\\server\share\a.png",
            "//server/share/a.png",
            r"\/server/share/a.png",
            r"\\?\C:\a.png",
            r"\\.\COM1",
            r"\??\C:\a.png",
            "file://///server/a.png",
            "file://server/a.png",
            "CON",
            "nul.png",
            r"C:\x\com1",
            "a.png:stream",
            "C:a.png",
            "",
        ] {
            assert_eq!(ok(src), None, "{src}");
        }
    }

    #[test]
    fn wikimedia_gets_requests_for_its_own_sizes() {
        const BASE: &str = "https://upload.wikimedia.org/wikipedia/commons";
        let small = Some(format!("{BASE}/thumb/9/97/Earth.jpg/1280px-Earth.jpg"));
        assert_eq!(wikimedia_thumbnail(&format!("{BASE}/9/97/Earth.jpg")), small);
        assert_eq!(wikimedia_thumbnail(&format!("{BASE}/thumb/9/97/Earth.jpg/777px-Earth.jpg")), small);
        assert_eq!(wikimedia_thumbnail(&format!("{BASE}/9/97/Earth.gif")), None);
        assert_eq!(wikimedia_thumbnail("https://example.com/9/97/Earth.jpg"), None);
    }

    #[test]
    fn broken_pictures_are_errors() {
        assert!(decode(b"hello".to_vec()).is_err());
        assert!(decode(b"\x89PNG\r\n\x1a\n123".to_vec()).is_err());
        assert!(decode(Vec::new()).is_err());
    }

    #[test]
    fn large_pictures_are_reduced() {
        let mut bytes = Vec::new();
        DynamicImage::new_rgb8(6000, 30)
            .write_to(&mut Cursor::new(&mut bytes), ::image::ImageFormat::Png)
            .unwrap();
        let size = decode(bytes).unwrap().size(0);
        assert_eq!(i32::from(size.width), 4096);
    }
}

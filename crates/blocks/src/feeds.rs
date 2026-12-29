use crate::{BlockView, background, public_net, theme, unfenced};
use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};
use reqwest::{Url, blocking::Client};
use serde_json::Value;
use std::{io::Read, sync::Arc, time::Duration};

pub fn variants(json: &Value, s: f32, cx: &mut Context<BlockView>) -> AnyElement {
    let mut row = div().flex().gap(px(8. * s)).w_full();
    let Some(options) = json["options"]
        .as_array()
        .filter(|o| (2..=3).contains(&o.len()))
    else {
        return div()
            .child("Bitte zwei oder drei Optionen angeben.")
            .into_any_element();
    };
    for (i, opt) in options.iter().enumerate() {
        let value = opt["value"].clone();
        if value.is_null() {
            continue;
        }
        let selected = json["selected"] == value;
        let ids: Vec<_> = opt["blocks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        row = row.child(
            div()
                .id(("variant", i))
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8. * s))
                .p(px(12. * s))
                .rounded(px(10. * s))
                .border_1()
                .border_color(if selected {
                    theme::accent()
                } else {
                    theme::border()
                })
                .cursor_pointer()
                .hover(|d| {
                    d.bg(theme::subtle())
                        .border_color(theme::accent().opacity(0.45))
                })
                .when(!ids.is_empty(), |d| {
                    d.on_hover(cx.listener(move |_, over: &bool, _, cx| {
                        cx.emit(crate::BlockEvent::Highlight(if *over {
                            ids.clone()
                        } else {
                            vec![]
                        }));
                    }))
                })
                .text_size(px(14. * s))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(opt["label"].as_str().unwrap_or("Option").to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .text_color(theme::muted())
                        .child(opt["detail"].as_str().unwrap_or("").to_string()),
                )
                .child(
                    div()
                        .text_color(if selected {
                            theme::accent()
                        } else {
                            theme::muted()
                        })
                        .child(if selected {
                            "✓ Ausgewählt"
                        } else {
                            "Auswählen"
                        }),
                )
                .on_click(cx.listener(move |v, _, _, cx| v.edit("/selected", value.clone(), cx))),
        );
    }
    row.into_any_element()
}

#[derive(Default)]
pub struct Feed {
    generation: u64,
    running: bool,
    pending: bool,
    status: &'static str,
}
impl Feed {
    pub fn cancel(&mut self) {
        *self = Self {
            generation: self.generation.wrapping_add(1),
            ..Default::default()
        };
    }
}
#[derive(Clone)]
struct Source {
    url: Url,
    path: String,
    seconds: u64,
}
fn source(raw: &str) -> Option<Source> {
    let v: Value = serde_json::from_str(unfenced(raw)).ok()?;
    let url = Url::parse(v["url"].as_str()?).ok()?;
    if url.scheme() != "https"
        || !public_net::allowed(&url)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.as_str().len() > 2048
    {
        return None;
    }
    let path = v.get("path").map_or(Some(""), Value::as_str)?;
    if !path.is_empty() && !path.starts_with('/') {
        return None;
    }
    Some(Source {
        url,
        path: path.to_owned(),
        seconds: v["interval"].as_u64().unwrap_or(60).clamp(15, 3600),
    })
}
fn scalar(bytes: &[u8], path: &str) -> Option<Value> {
    let data: Value = serde_json::from_slice(bytes).ok()?;
    let val = data.pointer(path)?;
    (val.is_number() || val.is_boolean() || val.as_str().is_some_and(|s| s.len() <= 256))
        .then(|| val.clone())
}
fn fetch(src: Source) -> Option<Value> {
    let client = Client::builder()
        .no_proxy()
        .dns_resolver(Arc::new(public_net::PublicDns))
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .ok()?;
    let response = client
        .get(src.url)
        .header("User-Agent", "Agentix")
        .header("Accept", "application/json")
        .send()
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut body = Vec::new();
    response.take(1_048_577).read_to_end(&mut body).ok()?;
    if body.len() > 1_048_576 {
        return None;
    }
    scalar(&body, &src.path)
}
impl BlockView {
    fn request(&mut self, cx: &mut Context<Self>) {
        if self.streaming || self.feed.pending {
            return;
        }
        let Some(src) = source(&self.raw) else {
            return;
        };
        let generation = self.feed.generation;
        let delay = Duration::from_secs(src.seconds);
        self.feed.pending = true;
        cx.notify();
        background(
            cx,
            move || fetch(src),
            move |v, result, cx| {
                if v.feed.generation != generation {
                    return;
                }
                v.feed.pending = false;
                if let Some(value) = result.flatten() {
                    v.edit("/value", value, cx);
                    v.feed.status = "Aktualisiert";
                } else {
                    v.feed.status = "Abruf fehlgeschlagen";
                }
                cx.notify();
                if v.feed.running {
                    let timer = cx.background_executor().timer(delay);
                    cx.spawn(async move |this, cx| {
                        timer.await;
                        let _ = this.update(cx, |v, cx| {
                            if v.feed.generation == generation && v.feed.running {
                                v.request(cx);
                            }
                        });
                    })
                    .detach();
                }
            },
        );
    }
}
pub fn render(
    json: &Value,
    raw: &str,
    feed: &Feed,
    s: f32,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let Some(src) = source(raw) else {
        return div()
            .child("Öffentliche HTTPS-Quelle und JSON-Pfad prüfen.")
            .into_any_element();
    };
    let value = match &json["value"] {
        Value::Null => "—".into(),
        Value::String(v) => v.clone(),
        v => v.to_string(),
    };
    let mut row = div().flex().items_center().gap(px(12. * s));
    for (i, label) in [
        if feed.running { "Pause" } else { "Start" },
        "Aktualisieren",
    ]
    .into_iter()
    .enumerate()
    {
        if i == 1 && (feed.running || feed.pending) {
            continue;
        }
        row = row.child(
            div()
                .id(("feed", i))
                .rounded(px(6. * s))
                .bg(theme::subtle())
                .px(px(10. * s))
                .py(px(6. * s))
                .cursor_pointer()
                .hover(|d| d.bg(theme::border()))
                .child(label)
                .on_click(cx.listener(move |v, _, _, cx| {
                    if v.feed.running {
                        v.feed.cancel();
                        cx.notify();
                        return;
                    }
                    v.feed.running = i == 0;
                    v.request(cx);
                })),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(px(10. * s))
        .text_size(px(13. * s))
        .child(
            div()
                .text_color(theme::muted())
                .child(format!("{} · {} s", src.url, src.seconds)),
        )
        .child(
            div()
                .text_size(px(26. * s))
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("{} {}", value, json["unit"].as_str().unwrap_or(""))),
        )
        .child(
            row.child(div().text_color(theme::muted()).child(if feed.pending {
                "Lädt…"
            } else {
                feed.status
            })),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_only() {
        for url in [
            "http://example.org",
            "https://127.0.0.1",
            "https://user:pass@example.org",
            "https://[::1]",
        ] {
            assert!(source(&serde_json::json!({"url":url}).to_string()).is_none());
        }
        assert_eq!(
            source(r#"{"url":"https://example.org","interval":1}"#)
                .unwrap()
                .seconds,
            15
        );
    }
    #[test]
    fn only_literal_scalars() {
        let input = br#"{"list":[42,{"$ref":"other"}]}"#;
        assert_eq!(scalar(input, "/list/0"), Some(42.into()));
        assert_eq!(scalar(input, "/list/1"), None);
    }
}

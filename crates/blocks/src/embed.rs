//! A click-to-load card. The shell owns the webview and its sandbox.
use crate::{BlockEvent, BlockView, note, public_net, theme, unfenced};
use gpui::{AnyElement, Context, FontWeight, MouseButton, div, prelude::*, px};
use reqwest::Url;
use serde_json::Value;

/// Normalize before handing a navigation to a browser. This checks the URL itself,
/// not where a DNS lookup or a subsequent redirect might lead.
pub fn preview_url(raw: &str, embed: bool) -> Option<String> {
    if raw.len() > 8192 || !crate::is_web(raw) || raw.contains('\\') {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    if (embed && url.scheme() != "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || !public_net::allowed(&url)
    {
        return None;
    }
    if let Some(domain) = url.domain() {
        let domain = domain.trim_end_matches('.');
        if !domain.contains('.') || domain.ends_with(".localhost") || domain.ends_with(".local") {
            return None;
        }
    }
    Some(url.into())
}

fn source(raw: &str) -> Option<String> {
    let spec: Value = serde_json::from_str(unfenced(raw)).ok()?;
    let src = spec.get("src").or_else(|| spec.get("url"))?.as_str()?;
    preview_url(src, true)
}

pub fn render(
    spec: &Value,
    raw: &str,
    streaming: bool,
    scale: f32,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let s = |n: f32| px(n * scale);
    if streaming {
        return note("Vorschau wird vorbereitet …", scale);
    }
    let Some(url) = source(raw) else {
        return note(
            "Für die Einbettung wird eine öffentliche HTTPS-Adresse benötigt.",
            scale,
        );
    };
    let label = spec["label"]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or("Webvorschau");
    let detail = spec["description"]
        .as_str()
        .filter(|v| !v.trim().is_empty());
    let origin = Url::parse(&url).unwrap().origin().ascii_serialization();
    div()
        .id("open-iframe")
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(s(5.))
        .p(s(14.))
        .rounded(s(12.))
        .border_1()
        .border_color(theme::border())
        .text_size(s(13.))
        .line_height(s(19.))
        .cursor_pointer()
        .tab_index(0)
        .hover(|d| d.bg(theme::subtle()))
        .focus_visible(|d| d.border_color(theme::accent()))
        .child(div().truncate().text_color(theme::muted()).child(origin))
        .child(
            div()
                .truncate()
                .text_size(s(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(label.to_owned()),
        )
        .when_some(detail, |d, desc| {
            d.child(
                div()
                    .truncate()
                    .text_color(theme::muted())
                    .child(desc.to_owned()),
            )
        })
        .child(
            div()
                .mt(s(4.))
                .text_color(theme::accent())
                .child("Vorschau öffnen →"),
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |view, _, _, cx| {
            if !view.streaming && source(&view.raw).as_ref() == Some(&url) {
                cx.emit(BlockEvent::Embed(url.clone()));
            }
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentix_core::model::{Block, Kind};
    use gpui::{Modifiers, TestAppContext, point, size};
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn only_explicit_public_targets_are_allowed() {
        assert_eq!(
            preview_url("http://EXAMPLE.org", false).as_deref(),
            Some("http://example.org/")
        );
        assert_eq!(
            preview_url("https://example.org/a?b=c#d", true).as_deref(),
            Some("https://example.org/a?b=c#d")
        );
        assert_eq!(preview_url("http://example.org", true), None);
        for raw in [
            "javascript:alert(1)",
            "file:///test",
            "https://user:pass@example.org",
            "https://localhost./",
            "https://api.localhost/",
            "https://[::1]/",
            "https://127.1",
            "https://example.org\n",
            r"https://example.org\bad",
        ] {
            assert_eq!(preview_url(raw, false), None, "{raw}");
            assert_eq!(preview_url(raw, true), None, "{raw}");
        }
        assert_eq!(source(r#"{"src":{"$ref":"input.values.url"}}"#), None);
        assert_eq!(source(r#"{"srcdoc":"<html>hello</html>"}"#), None);
    }

    fn click(
        cx: &mut TestAppContext,
        kind: Kind,
        body: &str,
        streaming: bool,
    ) -> Vec<(bool, String)> {
        let events = Rc::new(RefCell::new(Vec::new()));
        let block = Block {
            kind,
            body: body.into(),
            streaming,
            ..Default::default()
        };
        let (_view, cx) = cx.add_window_view(|_, cx: &mut Context<BlockView>| {
            let events = events.clone();
            cx.subscribe(&cx.entity(), move |_, _, e: &BlockEvent, _| match e {
                BlockEvent::Preview(url) => events.borrow_mut().push((false, url.clone())),
                BlockEvent::Embed(url) => events.borrow_mut().push((true, url.clone())),
                _ => {}
            })
            .detach();
            BlockView::new(&block, Default::default(), cx)
        });
        cx.simulate_resize(size(px(400.), px(240.)));
        cx.run_until_parked();
        let pos = if kind == Kind::Text {
            point(px(10.), px(10.))
        } else {
            point(px(60.), px(45.))
        };
        cx.simulate_mouse_move(pos, None, Modifiers::none());
        assert!(events.borrow().is_empty());
        cx.simulate_click(pos, Modifiers::none());
        events.take()
    }

    #[gpui::test]
    fn iframe_is_opt_in(cx: &mut TestAppContext) {
        let body = r#"{"src":"https://example.org/embed","label":"A"}"#;
        assert!(click(cx, Kind::Iframe, body, true).is_empty());
        assert_eq!(
            click(cx, Kind::Iframe, body, false),
            vec![(true, "https://example.org/embed".into())]
        );
    }

    #[gpui::test]
    fn markdown_uses_direct_preview(cx: &mut TestAppContext) {
        assert_eq!(
            click(cx, Kind::Text, "[Quelle](https://example.org/page)", false),
            vec![(false, "https://example.org/page".into())]
        );
    }
}

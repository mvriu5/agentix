//! Canvas title on the left, window controls on the right.

use crate::{canvas::TITLEBAR, ui};
use agentix_blocks::theme;
use gpui::{
    App, ClickEvent, FontWeight, IntoElement, SharedString, Window, WindowControlArea, div,
    prelude::*, px, rgb, white,
};

pub fn titlebar(
    title: impl Into<SharedString>,
    side: f32,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
) -> impl IntoElement {
    let maximize = if window.is_maximized() {
        "\u{e923}"
    } else {
        "\u{e922}"
    };
    let color = if window.is_window_active() {
        theme::text()
    } else {
        theme::faint()
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .w_full()
        .h(px(TITLEBAR))
        .bg(theme::surface())
        .child({
            let inset = if cfg!(target_os = "macos") { 80. } else { 10. };
            div()
                .flex()
                .flex_none()
                .items_center()
                .h_full()
                .w(px(side.max(inset + 36.)))
                .pl(px(inset))
                .overflow_hidden()
                .when(side > inset + 36., |d| {
                    d.border_r_1()
                        .border_color(theme::border())
                        .bg(theme::subtle().opacity(0.48))
                })
                .when(side > inset + 112., |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_1()
                            .items_center()
                            .gap_2()
                            .pl_1()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .opacity((side / 260.).min(1.))
                            .child(gpui::img("agentix.png").size(px(23.)))
                            .child("Agentix"),
                    )
                    .pr(px(10.))
                })
                .child(
                    ui::button("title")
                        .flex_none()
                        .size(px(30.))
                        .rounded(px(7.))
                        .justify_center()
                        .hover(|el| el.bg(theme::border().opacity(0.45)))
                        .child(ui::icon("sidebar", 16., theme::muted()))
                        .tooltip(ui::tooltip("Seitenleiste umschalten"))
                        .on_click(toggle),
                )
        })
        .child(
            div()
                .ml(px(12.))
                .max_w(px(360.))
                .truncate()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .child(title.into()),
        )
        // GPUI turns these areas into native hit tests, so snap layouts work.
        .child(
            div()
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag),
        )
        .children(
            [
                ("minimize", WindowControlArea::Min, "\u{e921}"),
                ("maximize", WindowControlArea::Max, maximize),
                ("close", WindowControlArea::Close, "\u{e8bb}"),
            ]
            .into_iter()
            .filter(|_| !cfg!(target_os = "macos"))
            .map(|(id, area, glyph)| {
                div()
                    .id(id)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(46.))
                    .h_full()
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(10.))
                    .text_color(color)
                    .hover(move |el| {
                        if id == "close" {
                            el.bg(rgb(0xc42b1c)).text_color(white())
                        } else {
                            el.bg(theme::border())
                        }
                    })
                    .window_control_area(area)
                    .child(glyph)
            }),
        )
}

//! Canvas title on the left, window controls on the right.

use crate::{canvas::TITLEBAR, ui};
use agentix_blocks::theme;
use gpui::{
    App, ClickEvent, FontWeight, IntoElement, SharedString, Window, WindowControlArea, div,
    prelude::*, px, rgb, white,
};

pub fn titlebar(
    title: impl Into<SharedString>,
    open: bool,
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
        .child(
            ui::button("title")
                .ml(px(if cfg!(target_os = "macos") { 80. } else { 8. }))
                .h(px(28.))
                .max_w(px(360.))
                .px(px(8.))
                .gap(px(4.))
                .rounded(px(7.))
                .when(open, |el| el.bg(theme::subtle()))
                .hover(|el| el.bg(theme::subtle()))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .child(div().truncate().child(title.into()))
                .child(ui::icon("chevron", 14., theme::muted()))
                .on_click(toggle),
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

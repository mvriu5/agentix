//! Small pieces every part of the interface shares.

use agentix_blocks::theme;
use gpui::{
    AnyView, App, BoxShadow, Context, Div, ElementId, Hsla, SharedString, Stateful, Svg, Window,
    div, hsla, prelude::*, px, svg,
};

/// Soft shadow for everything that floats above the canvas.
pub fn shadow() -> Vec<BoxShadow> {
    let dark = theme::is_dark();
    let layer = |y: f32, blur: f32, alpha: f32| {
        let color = if dark {
            hsla(0., 0., 0., alpha * 4.)
        } else {
            hsla(220. / 360., 0.4, 0.12, alpha)
        };
        BoxShadow::new(px(0.), px(y), color).blur_radius(px(blur))
    };
    vec![layer(1., 2., 0.04), layer(6., 24., 0.07)]
}

pub fn icon(name: &'static str, size: f32, color: Hsla) -> Svg {
    svg()
        .path(name)
        .size(px(size))
        .flex_none()
        .text_color(color)
}

pub fn provider_icon(provider: agentix_core::agent::Provider, size: f32) -> Svg {
    use agentix_core::agent::Provider;
    let (path, color) = match provider {
        Provider::Claude => ("brand-claude", theme::provider_claude()),
        Provider::Codex => ("brand-codex", theme::provider_codex()),
    };
    icon(path, size, color)
}

/// Mouse, keyboard and focus behaviour of a button without a look of its own.
pub fn button(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .cursor_pointer()
        .tab_index(0)
        .border_1()
        .border_color(gpui::transparent_black())
        .focus_visible(|el| el.border_color(theme::accent()))
}

pub fn icon_button(
    id: impl Into<ElementId>,
    name: &'static str,
    tip: &'static str,
) -> Stateful<Div> {
    button(id)
        .flex_none()
        .size(px(26.))
        .justify_center()
        .rounded(px(7.))
        .hover(|el| el.bg(theme::subtle()))
        .active(|el| el.bg(theme::border()))
        .child(icon(name, 15., theme::muted()))
        .tooltip(tooltip(tip))
}

/// Floating menus keep the mouse away from what is below.
pub fn popover() -> Div {
    div()
        .occlude()
        .flex()
        .flex_col()
        .p(px(6.))
        .bg(theme::raised())
        .border_1()
        .border_color(theme::border())
        .rounded(px(12.))
        .shadow(shadow())
        .text_size(px(13.))
}

pub fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .px(px(8.))
        .pt(px(6.))
        .pb(px(4.))
        .text_size(px(12.))
        .text_color(theme::muted())
        .child(text.into())
}

pub fn separator() -> Div {
    div().h(px(1.)).mx(px(8.)).my(px(6.)).bg(theme::border())
}

struct Tooltip(SharedString);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(7.))
            .bg(theme::text())
            .font_family(theme::FONT)
            .text_size(px(12.))
            .text_color(theme::surface())
            .child(self.0.clone())
    }
}

pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tooltip(text.clone())).into()
}

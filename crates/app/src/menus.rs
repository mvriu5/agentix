//! The list of canvases below the title, and the agent menu above the composer.

mod agents;
mod canvases;

use crate::{shell::Shell, ui};
use agentix_blocks::theme;
pub use canvases::Canvases;
use gpui::{
    Animation, AnimationExt, AnyElement, Context, Div, ElementId, Focusable, IntoElement,
    MouseButton, Stateful, Styled, Window, div, ease_out_quint, prelude::*, px,
};
use std::time::Duration;

#[derive(Default)]
pub enum Menu {
    #[default]
    None,

    Agents,
    Profile,
    Delete {
        id: String,
        title: String,
        y: f32,
    },
}

impl Menu {
    pub fn is_open(&self) -> bool {
        !matches!(self, Menu::None)
    }
}

impl Shell {
    pub fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = Menu::None;
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    /// Menus lie above a layer that catches the click which closes them.
    pub fn menu_layer(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let menu = match &self.menu {
            Menu::None => return None,

            Menu::Delete { id, title, y } => {
                self.delete_menu(id.clone(), title.clone(), *y, window, cx)
            }
            Menu::Profile => {
                let prefs = &self.prefs.read(cx).settings.profiles;
                let mut panel = ui::popover()
                    .absolute()
                    .left(px(8.))
                    .bottom(px(62.))
                    .w(px(244.))
                    .child(
                        div()
                            .p_2()
                            .text_color(theme::muted())
                            .truncate()
                            .child(prefs.active_name()),
                    );
                for (i, name) in ["Einstellungen", "Integrationen", "Nutzung"]
                    .into_iter()
                    .enumerate()
                {
                    panel = panel.child(
                        row(("profile", i))
                            .debug_selector(move || name.into())
                            .child(name)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.settings_drawer(if i == 0 { "Profil" } else { name }, cx)
                            })),
                    );
                }
                appear("profile-menu", panel)
            }
            Menu::Agents => self.agents(window, cx),
        };
        let close = cx.listener(|shell, _, window, cx| shell.close_menu(window, cx));
        let layer = div().absolute().inset_0().occlude();
        Some(
            layer
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .on_mouse_down(MouseButton::Left, close),
                )
                .child(menu),
        )
    }
}

fn row(id: impl Into<ElementId>) -> Stateful<Div> {
    ui::button(id)
        .w_full()
        .min_h(px(32.))
        .px(px(8.))
        .gap(px(8.))
        .rounded(px(8.))
        .hover(|el| el.bg(theme::subtle()))
}

fn appear(id: &'static str, menu: impl IntoElement + Styled + 'static) -> AnyElement {
    let fade = Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint());
    menu.with_animation(id, fade, |el, t| el.opacity(t))
        .into_any_element()
}

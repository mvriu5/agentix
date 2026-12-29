//! Discrete slider. Position zero clears the override and restores the CLI default.
use crate::{
    prefs::{Prefs, effort_name},
    shell::Shell,
};
use agentix_blocks::theme;
use gpui::{
    App, Bounds, Context, Corners, CursorStyle, DispatchPhase, Div, Entity, HitboxBehavior,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Window, canvas, div, fill,
    point, prelude::*, px, size,
};

fn index(fraction: f32, count: usize) -> usize {
    (fraction.clamp(0., 1.) * count as f32).round() as usize
}

pub(super) fn slider(prefs: &Entity<Prefs>, window: &mut Window, cx: &mut Context<Shell>) -> Div {
    let settings = prefs.read(cx);
    let choices = settings.effort_steps();
    let count = choices.len();
    let chosen = settings.effort();
    let selected = choices
        .iter()
        .position(|v| Some(v.as_str()) == chosen)
        .map_or(0, |i| i + 1);
    let value = chosen.map_or("Automatisch", effort_name).to_owned();
    let root = div()
        .flex_none()
        .flex()
        .flex_col()
        .p(px(8.))
        .text_size(px(12.))
        .text_color(theme::muted());
    if choices.is_empty() {
        return root.child("Dieses Modell hat keine Reasoning-Stufen.");
    }
    let end = effort_name(&choices[count - 1]).to_owned();
    let held = window.use_keyed_state("reasoning-drag", cx, |_, _| false);
    let prefs = prefs.clone();
    let choose = move |position: usize, cx: &mut App| {
        let value = position.checked_sub(1).map(|i| choices[i].as_str());
        prefs.update(cx, |prefs, cx| prefs.set_effort(value, cx));
    };
    let key = choose.clone();
    let control = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
            let left = f32::from(bounds.left()) + 14.;
            let width = (f32::from(bounds.size.width) - 28.).max(1.);
            let dragging = *held.read(cx);
            let edit = move |x: Pixels, cx: &mut App| {
                choose(index((f32::from(x) - left) / width, count), cx)
            };
            let drag = held.clone();
            let start = edit.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && e.button == MouseButton::Left
                    && hitbox.is_hovered(window)
                {
                    cx.stop_propagation();
                    drag.update(cx, |drag, _| *drag = true);
                    window.refresh();
                    start(e.position.x, cx);
                }
            });
            let drag = held.clone();
            let update = edit.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && *drag.read(cx) {
                    if e.pressed_button == Some(MouseButton::Left) {
                        cx.stop_propagation();
                        update(e.position.x, cx);
                    } else {
                        drag.update(cx, |drag, _| *drag = false);
                    }
                }
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture
                    && e.button == MouseButton::Left
                    && *held.read(cx)
                {
                    cx.stop_propagation();
                    held.update(cx, |drag, _| *drag = false);
                    window.refresh();
                    edit(e.position.x, cx);
                }
            });
            let y = f32::from(bounds.center().y);
            let offset = |step| width * step as f32 / count as f32;
            let mut draw = |x: f32, w: f32, h: f32, color: gpui::Hsla| {
                let area = Bounds::new(point(px(left + x), px(y - h / 2.)), size(px(w), px(h)));
                window.paint_quad(fill(area, color).corner_radii(Corners::all(px(w.min(h) / 2.))));
            };
            // Place a taller tick at every snap point, including Auto.
            let ticks = (width / (5. * count as f32)).round().max(2.) as usize;
            let x = offset(selected);
            for i in 0..=count * ticks {
                let t = i as f32 / (count * ticks) as f32;
                let major = i % ticks == 0;
                let color = if i <= selected * ticks {
                    theme::accent().opacity(0.55 + 0.45 * t)
                } else if major {
                    theme::faint()
                } else {
                    theme::border()
                };
                let h = 5. + 10. * t + if major { 8. } else { 0. };
                draw(width * t - 1.5, 3., h, color);
            }
            let halo = if dragging { 28. } else { 24. };
            draw(x - halo / 2., halo, halo, theme::accent().opacity(0.16));
            draw(x - 9., 18., 18., theme::accent());
            draw(x - 6., 12., 12., theme::surface());
            draw(x - 3., 6., 6., theme::accent());
        },
    )
    .w_full()
    .h(px(36.));
    root.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(theme::text())
            .child("Reasoning")
            .child(
                div()
                    .rounded_full()
                    .px_2()
                    .py(px(2.))
                    .bg(theme::accent().opacity(0.1))
                    .text_color(theme::accent())
                    .child(value),
            ),
    )
    .child(
        div()
            .id("reasoning-slider")
            .debug_selector(|| "reasoning-slider".into())
            .tab_index(0)
            .rounded_md()
            .border_1()
            .border_color(gpui::transparent_black())
            .focus_visible(|d| d.border_color(theme::accent()))
            .on_key_down(move |e, _, cx| {
                let position = match e.keystroke.key.as_str() {
                    "left" | "down" => selected.saturating_sub(1),
                    "right" | "up" => (selected + 1).min(count),
                    "home" => 0,
                    "end" => count,
                    _ => return,
                };
                key(position, cx);
                cx.stop_propagation();
            })
            .child(control),
    )
    .child(div().flex().justify_between().child("Auto").child(end))
}

#[test]
fn drag_snaps_to_nearest_step_and_stays_within_the_track() {
    assert_eq!(index(-1., 5), 0);
    assert_eq!(index(0.35, 5), 2);
    assert_eq!(index(1.2, 5), 5);
}

#[gpui::test]
fn effort_slider_drags_and_resets(cx: &mut gpui::TestAppContext) {
    use crate::{menus::Menu, store::tests::Temp};
    use gpui::Modifiers;
    let temp = Temp::new();
    let store = std::sync::Arc::new(temp.store());
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, cx) = cx.add_window_view(|window, cx| {
        let mut shell = Shell::new(store, window, cx);
        shell.menu = Menu::Agents;
        shell
    });
    cx.simulate_resize(size(px(1200.), px(840.)));
    cx.run_until_parked();
    let bounds = cx.debug_bounds("reasoning-slider").unwrap();
    let first = point(bounds.left() + px(8.), bounds.center().y);
    let last = point(bounds.right() - px(8.), bounds.center().y);
    let none = Modifiers::none();
    cx.simulate_mouse_down(first, MouseButton::Left, none);
    cx.simulate_mouse_move(last, MouseButton::Left, none);
    cx.simulate_mouse_up(last, MouseButton::Left, none);
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.prefs.read(cx).effort(), Some("max"))
    });
    cx.simulate_click(first, none);
    shell.read_with(cx, |s, cx| assert_eq!(s.prefs.read(cx).effort(), None));
}

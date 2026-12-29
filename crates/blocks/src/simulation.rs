//! Gravity experiments. The rendered motion and readout share the same parameters.
use super::{
    BlockView,
    chart::pen::Pen,
    number::fixed,
    scene::{self, Playback, number},
    theme,
};
use gpui::{AnyElement, Context, Window, canvas, div, prelude::*, px};
use serde_json::{Value, json};
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
struct Pendulum {
    angle: f32,
    length: f32,
    gravity: f32,
}

impl Pendulum {
    // Exact nonlinear period via the arithmetic-geometric mean.
    fn period(self) -> f32 {
        let (mut a, mut b) = (1., (self.angle / 2.).cos());
        for _ in 0..5 {
            (a, b) = ((a + b) * 0.5, (a * b).sqrt());
        }
        TAU * (self.length / self.gravity).sqrt() / a
    }

    fn at(self, time: f32) -> f32 {
        // Velocity Verlet integration from release with bounded work per frame.
        let dt = (time % self.period()) / 256.;
        let acc = |theta: f32| -(self.gravity / self.length) * theta.sin();
        let (mut theta, mut omega) = (self.angle, 0.);
        for _ in 0..256 {
            omega += 0.5 * dt * acc(theta);
            theta += dt * omega;
            omega += 0.5 * dt * acc(theta);
        }
        theta
    }

    fn paint(self, pen: &mut Pen, w: f32, h: f32, time: f32) {
        let s = pen.s;
        let x = w / 2.;
        let r = (h - 58. * s).min((x - 18. * s) / self.angle.sin()).max(0.);
        let y = 26. * s;
        let pos = |a: f32| (x + r * a.sin(), y + r * a.cos());
        let arc: Vec<_> = (0..=96)
            .map(|i| pos(self.angle * (i as f32 / 48. - 1.)))
            .collect();
        pen.line(&arc, 2. * s, theme::border());
        pen.dashed((x, y), pos(0.), theme::border());
        pen.line(
            &[(x - 24. * s, y), (x + 24. * s, y)],
            3. * s,
            theme::muted(),
        );
        let p = pos(self.at(time));
        pen.line(&[(x, y), p], 2. * s, theme::text());
        pen.dot((x, y), 4. * s, s, theme::muted());
        pen.dot(p, 12. * s, 2. * s, theme::accent());
    }
}

struct Throw {
    vx: f32,
    vy: f32,
    gravity: f32,
}

impl Throw {
    fn new(angle: f32, speed: f32, gravity: f32) -> Self {
        Self {
            vx: speed * angle.cos(),
            vy: speed * angle.sin(),
            gravity,
        }
    }
    fn duration(&self) -> f32 {
        2. * self.vy / self.gravity
    }
    fn at(&self, t: f32) -> (f32, f32) {
        (t * self.vx, t * (self.vy - 0.5 * self.gravity * t))
    }
    fn paint(&self, pen: &mut Pen, w: f32, h: f32, time: f32) {
        let s = pen.s;
        let end = self.duration();
        let range = self.at(end).0;
        let max_height = self.at(end * 0.5).1;
        let factor = ((w - 36. * s) / range)
            .min((h - 58. * s) / max_height)
            .max(0.);
        let left = (w - range * factor) * 0.5;
        let bottom = h - 25. * s;
        let pos = |t| {
            let (x, y) = self.at(t);
            (left + x * factor, bottom - y * factor)
        };
        let curve: Vec<_> = (0..=100).map(|i| pos(end * i as f32 / 100.)).collect();
        pen.line(
            &[(10. * s, bottom), (w - 10. * s, bottom)],
            pen.hair(),
            theme::faint(),
        );
        let peak = pos(end * 0.5);
        pen.dashed(peak, (peak.0, bottom), theme::border());
        pen.line(&curve, 2. * s, theme::accent().opacity(0.35));
        let current = (time % (end + 0.65)).min(end);
        let mut part = curve[..=(100. * current / end).min(100.) as usize].to_vec();
        part.push(pos(current));
        pen.line(&part, 2. * s, theme::accent());
        pen.dot(pos(current), 7. * s, 2. * s, theme::accent());
    }
}

pub(super) fn render(
    json: &Value,
    playback: &mut Playback,
    scale: f32,
    window: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let playing = json["playing"].as_bool().unwrap_or(false);
    let time = playback.clock(playing, window);
    let projectile = json["kind"] == "projectile";
    let degrees = number(&json["angle"], 35., 1., 85.);
    let angle = degrees.to_radians();
    let gravity = number(&json["gravity"], 9.81, 0.1, 100.);
    let length = number(&json["length"], 1., 0.1, 100.);
    let speed = number(&json["speed"], 15., 0.1, 500.);
    let pendulum = Pendulum {
        angle,
        length,
        gravity,
    };
    let shot = Throw::new(angle, speed, gravity);
    let fmt = |n: f32| fixed(n as f64, 2);
    let title = if projectile {
        format!(
            "Weite {} m  ·  Höhe {} m  ·  Flugzeit {} s",
            fmt(shot.at(shot.duration()).0),
            fmt(shot.at(shot.duration() / 2.).1),
            fmt(shot.duration())
        )
    } else {
        format!(
            "Länge {} m  ·  Periode {} s",
            fmt(length),
            fmt(pendulum.period())
        )
    };
    let plot = canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let (w, h) = (bounds.size.width.into(), bounds.size.height.into());
            let mut pen = Pen {
                origin: bounds.origin,
                s: scale,
                window,
                cx,
            };
            if projectile {
                shot.paint(&mut pen, w, h, time);
            } else {
                pendulum.paint(&mut pen, w, h, time);
            }
        },
    )
    .w_full()
    .h(px(number(&json["height"], 240., 150., 620.) * scale));
    let controls = div()
        .flex()
        .flex_wrap()
        .gap(px(8. * scale))
        .items_center()
        .child(scene::transport(playing, scale, cx))
        .child(scene::button("less", "−", scale, cx, move |view, cx| {
            view.edit("/angle", json!((degrees - 5.).max(1.)), cx)
        }))
        .child(crate::note(
            &format!("{}°", fixed(degrees as f64, 1)),
            scale,
        ))
        .child(scene::button("more", "+", scale, cx, move |view, cx| {
            view.edit("/angle", json!((degrees + 5.).min(85.)), cx)
        }))
        .child(scene::button(
            "gravity",
            if (gravity - 9.81).abs() < 0.01 {
                "Zum Mond"
            } else {
                "Zur Erde"
            },
            scale,
            cx,
            move |view, cx| {
                let g = if (gravity - 9.81).abs() < 0.01 {
                    1.62
                } else {
                    9.81
                };
                view.edit("/gravity", json!(g), cx);
            },
        ));
    div()
        .flex()
        .flex_col()
        .w_full()
        .gap(px(8. * scale))
        .child(crate::note(
            &format!("{title}  ·  g = {} m/s²", fmt(gravity)),
            scale,
        ))
        .child(div().overflow_hidden().w_full().child(plot))
        .child(controls)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pendulum_at_quarter_and_half_period() {
        let pendulum = Pendulum {
            angle: 1.2,
            length: 2.,
            gravity: 9.81,
        };
        let t = pendulum.period();
        assert!(t > TAU * (2_f32 / 9.81).sqrt());
        assert!(pendulum.at(t / 4.).abs() < 0.001);
        assert!((pendulum.at(t / 2.) + pendulum.angle).abs() < 0.001);
    }
    #[test]
    fn projectile_returns_to_ground_at_expected_range() {
        let shot = Throw::new(TAU / 8., 20., 9.81);
        let (x, y) = shot.at(shot.duration());
        assert!((x - 400. / 9.81).abs() < 0.001 && y.abs() < 0.001);
    }
}

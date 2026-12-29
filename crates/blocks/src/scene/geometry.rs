//! Perspective projection of regular solids and parametrized surfaces.
use super::number;
use crate::{
    chart::pen::{Pen, Xy, width},
    theme,
};
use gpui::Hsla;
use serde_json::Value;
use std::f32::consts::TAU;

type Point = [f32; 3];

struct Camera {
    center: Xy,
    focal: f32,
    yaw: (f32, f32),
    pitch: (f32, f32),
}

impl Camera {
    fn rotate(&self, [x, y, z]: Point) -> Point {
        let (s, c) = self.yaw;
        let (x, z) = (c * x + s * z, c * z - s * x);
        let (s, c) = self.pitch;
        [x, c * y - s * z, s * y + c * z]
    }
    fn project(&self, [x, y, z]: Point) -> Xy {
        let factor = self.focal / (4. - z);
        (self.center.0 + x * factor, self.center.1 - y * factor)
    }
}

struct Face {
    depth: f32,
    points: Vec<Xy>,
    color: Hsla,
}

// Lambert lighting in view space. Sort all faces together even for separate solids.
fn face(points: &[Point], color: Hsla, camera: &Camera) -> Option<Face> {
    let [x, y, z] = points[0];
    let [a, b, c] = points[1];
    let [d, e, f] = points[2];
    let (a, b, c, d, e, f) = (a - x, b - y, c - z, d - x, e - y, f - z);
    let (nx, ny, nz) = (b * f - c * e, c * d - a * f, a * e - b * d);
    let length = (nx * nx + ny * ny + nz * nz).sqrt();
    if length == 0. || nz * (4. - z) - nx * x - ny * y <= 0. {
        return None;
    }
    let shade = ((-0.45 * nx + 0.75 * ny + 0.48 * nz) / length).clamp(-1., 1.);
    let mut ink = color;
    ink.l = (ink.l + 0.24 * shade).clamp(0.15, 0.93);
    Some(Face {
        depth: points.iter().map(|p| p[2]).sum::<f32>() / points.len() as f32,
        points: points.iter().map(|p| camera.project(*p)).collect(),
        color: ink,
    })
}

fn mesh(shape: &str, mut emit: impl FnMut(&[Point])) {
    // The top and base wind in opposite directions as viewed from outside.
    if matches!(shape, "cube" | "pyramid" | "cylinder") {
        let sides = if shape == "cylinder" { 28 } else { 4 };
        let radius = if sides == 4 { 1.0 } else { 0.72 };
        let mut bottom = Vec::new();
        let mut top = Vec::new();
        for i in 0..sides {
            let theta = (i as f32 + 0.5) * TAU / sides as f32;
            let (z, x) = theta.sin_cos();
            bottom.push([radius * x, -0.7, radius * z]);
            top.push([radius * x, 0.7, radius * z]);
        }
        emit(&bottom);
        for i in 0..sides {
            let j = (i + 1) % sides;
            if shape == "pyramid" {
                emit(&[bottom[i], [0., 0.95, 0.], bottom[j]]);
            } else {
                emit(&[bottom[i], top[i], top[j], bottom[j]]);
            }
        }
        if shape != "pyramid" {
            top.reverse();
            emit(&top);
        }
        return;
    }
    let torus = shape == "torus";
    let at = |i: usize, j: usize| {
        let u = i as f32 * TAU / 24.;
        let v = if torus {
            j as f32 * TAU / 12.
        } else {
            (j as f32 - 6.) * TAU / 24.
        };
        let (r, y) = if torus {
            (0.72 + 0.26 * v.cos(), 0.26 * v.sin())
        } else {
            (v.cos(), v.sin())
        };
        [u.cos() * r, y, u.sin() * r]
    };
    for i in 0..24 {
        for j in 0..12 {
            let q = [at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)];
            if !torus && j == 11 {
                emit(&[q[0], q[1], q[3]])
            } else if !torus && j == 0 {
                emit(&q[..3])
            } else {
                emit(&q)
            }
        }
    }
}

pub(super) struct Object {
    shape: String,
    center: Point,
    size: f32,
    orbit: f32,
    theta: f32,
    label: String,
    accent: bool,
}

impl Object {
    pub fn parse(json: &Value, time: f32, first: bool) -> Self {
        let position = &json["position"];
        let phase = number(&json["phase"], 0., -360., 360.).to_radians();
        let period = number(&json["period"], 8., 0.1, 86400.);
        Self {
            shape: json["shape"].as_str().unwrap_or("cube").to_owned(),
            center: std::array::from_fn(|i| number(&position[i], 0., -10000., 10000.)),
            size: number(&json["size"], 1., 0.001, 10000.),
            orbit: number(&json["orbit"], 0., 0., 10000.),
            theta: phase + TAU * (time % period) / period,
            label: json["label"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(64)
                .collect(),
            accent: json["accent"].as_bool().unwrap_or(first),
        }
    }
    fn position(&self, t: f32) -> Point {
        [
            self.center[0] + self.orbit * t.cos(),
            self.center[1],
            self.center[2] + self.orbit * t.sin(),
        ]
    }
    fn extent(&self) -> f32 {
        let [x, y, z] = self.center;
        (x * x + y * y + z * z).sqrt() + self.orbit + 1.23 * self.size
    }
}

pub(super) fn paint(pen: &mut Pen, w: f32, h: f32, objects: &[Object], angles: Xy, zoom: f32) {
    let camera = Camera {
        center: (w / 2., h / 2.),
        focal: 1.75 * w.min(h) * zoom,
        yaw: angles.0.to_radians().sin_cos(),
        pitch: angles.1.to_radians().sin_cos(),
    };
    let extent = objects.iter().map(Object::extent).fold(0.001, f32::max);
    let mut faces = Vec::new();
    let mut labels = Vec::new();
    for object in objects {
        let position = object.position(object.theta);
        let color = if object.accent {
            theme::accent()
        } else {
            theme::muted()
        };
        if object.orbit > 0. {
            let path: Vec<_> = (0..=96)
                .map(|i| {
                    let p = object.position(TAU * i as f32 / 96.);
                    camera.project(camera.rotate(p.map(|n| n / extent)))
                })
                .collect();
            pen.line(&path, pen.hair(), theme::border());
        }
        mesh(&object.shape, |points| {
            let world: Vec<_> = points
                .iter()
                .map(|p| {
                    camera.rotate(std::array::from_fn(|i| {
                        (position[i] + p[i] * object.size) / extent
                    }))
                })
                .collect();
            if let Some(face) = face(&world, color, &camera) {
                faces.push(face)
            }
        });
        if !object.label.is_empty() {
            let at = camera.project(camera.rotate(position.map(|n| n / extent)));
            labels.push((at, object));
        }
    }
    faces.sort_unstable_by(|a, b| a.depth.total_cmp(&b.depth));
    for f in faces {
        pen.polygon(&f.points, f.color);
    }
    for ((x, y), object) in labels {
        let label = pen.fit(&object.label, w * 0.5, |txt| pen.small(txt));
        let y = y + camera.focal * object.size / (4. * extent) + 12. * pen.s;
        pen.text(
            &label,
            (x - width(&label) / 2.).clamp(0., (w - width(&label)).max(0.)),
            y.min(h - 9. * pen.s),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn perspective_and_depth() {
        let c = Camera {
            center: (0., 0.),
            focal: 100.,
            pitch: (0., 1.),
            yaw: (0., 1.),
        };
        assert!(c.project([1., 0., 1.]).0 > c.project([1., 0., -1.]).0);
        let c = Camera { yaw: (1., 0.), ..c };
        assert_eq!(c.rotate([1., 0., 0.]), [0., 0., -1.]);
    }

    #[test]
    fn all_meshes_have_visible_faces() {
        let c = Camera {
            center: (0., 0.),
            focal: 100.,
            pitch: (0., 1.),
            yaw: (0., 1.),
        };
        for shape in ["cube", "pyramid", "sphere", "torus", "cylinder"] {
            let mut visible = 0;
            mesh(shape, |q| {
                if face(q, theme::accent(), &c).is_some() {
                    visible += 1
                }
            });
            assert!(visible > 0, "{shape}");
        }
    }
    #[test]
    fn orbit_turns_a_quarter_in_two_seconds() {
        let o = Object::parse(&serde_json::json!({"period":8,"orbit":3}), 2., true);
        let point = o.position(o.theta);
        assert!(point[0].abs() < 0.0001 && (point[2] - 3.).abs() < 0.0001);
    }
}

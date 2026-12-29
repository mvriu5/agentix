//! Model transforms, view-space lighting and perspective projection.
use super::{
    number,
    raster::{Raster, Vertex},
};
use crate::{
    chart::pen::{Pen, Xy, width},
    theme,
};
use gpui::{Corners, RenderImage};
use serde_json::Value;
use std::{f32::consts::TAU, sync::Arc};

pub(super) type Point = [f32; 3];
fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(v: Point) -> Point {
    let len = dot(v, v).sqrt().max(1e-10);
    v.map(|c| c / len)
}
fn cross([x, y, z]: Point, [a, b, c]: Point) -> Point {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}
fn vec3(v: &Value, default: f32, min: f32, max: f32) -> Point {
    std::array::from_fn(|i| number(&v[i], default, min, max))
}
fn rotate([x, y, z]: Point, angles: Point) -> Point {
    let (s, c) = angles[0].to_radians().sin_cos();
    let (y, z) = (c * y - s * z, s * y + c * z);
    let (s, c) = angles[1].to_radians().sin_cos();
    let (x, z) = (c * x + s * z, c * z - s * x);
    let (s, c) = angles[2].to_radians().sin_cos();
    [c * x - s * y, s * x + c * y, z]
}

#[derive(Clone, PartialEq)]
pub(super) struct Object {
    shape: String,
    profile: Vec<(f32, f32)>,
    center: Point,
    scale: Point,
    basis: [Point; 3],
    orbit: f32,
    inclination: (f32, f32),
    theta: f32,
    label: String,
    color: Point,
    gloss: f32,
}
impl Object {
    pub fn parse(json: &Value, time: f32, first: bool) -> Self {
        let phase = number(&json["phase"], 0., -360., 360.).to_radians();
        let period = number(&json["period"], 8., 0.1, 86400.);
        let mut rotation = vec3(&json["rotation"], 0., -360., 360.);
        rotation[1] += number(&json["spin"], 0., -360., 360.) * time;
        let color = json["color"].as_str().and_then(theme::named).unwrap_or(
            if json["accent"].as_bool().unwrap_or(first) {
                theme::SERIES[0]
            } else {
                0x8799ad
            },
        );
        let mut object = Self {
            shape: json["shape"]
                .as_str()
                .unwrap_or("cube")
                .chars()
                .take(24)
                .collect(),
            profile: json["profile"]
                .as_array()
                .into_iter()
                .flatten()
                .take(32)
                .filter(|p| p[0].is_number() && p[1].is_number())
                .map(|p| (number(&p[0], 0., -100., 100.), number(&p[1], 0., 0., 100.)))
                .collect(),
            center: vec3(&json["position"], 0., -10000., 10000.),
            scale: vec3(&json["scale"], 1., 0.001, 100.)
                .map(|n| n * number(&json["size"], 1., 0.001, 10000.)),
            basis: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]].map(|v| rotate(v, rotation)),
            orbit: number(&json["orbit"], 0., 0., 10000.),
            inclination: number(&json["inclination"], 0., -180., 180.)
                .to_radians()
                .sin_cos(),
            theta: if json["orbit"].as_f64().unwrap_or(0.) > 0. {
                phase + TAU * (time % period) / period
            } else {
                0.
            },
            label: json["label"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(64)
                .collect(),
            color: [16, 8, 0].map(|shift| ((color >> shift) & 255) as f32),
            gloss: match json["material"].as_str() {
                Some("matte") => 0.,
                Some("metal") => 1.,
                _ => 0.32,
            },
        };
        if object.shape == "rod" {
            let a = vec3(&json["from"], 0., -10000., 10000.);
            let b = vec3(&json["to"], 0., -10000., 10000.);
            let d = sub(b, a);
            let y = unit(d);
            let x = unit(cross(
                y,
                if y[2].abs() > 0.95 {
                    [1., 0., 0.]
                } else {
                    [0., 0., 1.]
                },
            ));
            let radius = number(&json["radius"], 0.08, 0.001, 10000.);
            object.center = add(a, b).map(|n| n / 2.);
            object.basis = [x, y, cross(x, y)];
            object.scale = [
                radius / 0.72,
                dot(d, d).sqrt().max(0.001) / 1.4,
                radius / 0.72,
            ];
        }
        object
    }
    fn position(&self, t: f32) -> Point {
        let (s, c) = self.inclination;
        add(
            self.center,
            [
                self.orbit * t.cos(),
                s * self.orbit * t.sin(),
                c * self.orbit * t.sin(),
            ],
        )
    }
    fn transform(&self, v: Point, normal: bool) -> Point {
        // Inverse transpose for normals keeps the lighting correct on stretched solids.
        std::array::from_fn(|i| {
            (0..3)
                .map(|k| {
                    self.basis[k][i]
                        * if normal {
                            v[k] / self.scale[k]
                        } else {
                            v[k] * self.scale[k]
                        }
                })
                .sum()
        })
    }
    fn radius(&self) -> f32 {
        let [x, y, z] = self.scale;
        match self.shape.as_str() {
            "lathe" if self.profile.len() >= 2 => self
                .profile
                .iter()
                .map(|(h, r)| (y * h).hypot(x.max(z) * r))
                .fold(0., f32::max),
            "sphere" | "torus" => x.max(y).max(z),
            "cylinder" | "rod" | "cone" => (x.max(z) * 0.72).hypot(y * 0.7),
            _ => dot(self.scale, self.scale).sqrt() * 0.72,
        }
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct Scene {
    pub objects: Vec<Object>,
    pub angles: Xy,
    pub zoom: f32,
    pub ortho: bool,
    pub wire: bool,
}
impl Scene {
    fn frame(&self) -> (Point, f32) {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for o in &self.objects {
            let r = o.radius() + o.orbit;
            for i in 0..3 {
                lo[i] = lo[i].min(o.center[i] - r);
                hi[i] = hi[i].max(o.center[i] + r);
            }
        }
        let center = add(lo, hi).map(|v| v * 0.5);
        let extent = self
            .objects
            .iter()
            .map(|o| {
                let offset = sub(o.center, center);
                dot(offset, offset).sqrt() + o.orbit + o.radius()
            })
            .fold(0.001, f32::max);
        (center, extent)
    }
}

struct Camera {
    center: Xy,
    focal: f32,
    yaw: (f32, f32),
    pitch: (f32, f32),
    origin: Point,
    extent: f32,
    ortho: bool,
}
impl Camera {
    fn new(scene: &Scene, w: f32, h: f32) -> Self {
        let (origin, extent) = scene.frame();
        Self {
            center: (w / 2., h / 2.),
            focal: 1.60 * w.min(h) * scene.zoom,
            yaw: scene.angles.0.to_radians().sin_cos(),
            pitch: scene.angles.1.to_radians().sin_cos(),
            origin,
            extent,
            ortho: scene.ortho,
        }
    }
    fn rotate(&self, [x, y, z]: Point) -> Point {
        let (s, c) = self.yaw;
        let (x, z) = (c * x + s * z, c * z - s * x);
        let (s, c) = self.pitch;
        [x, c * y - s * z, s * y + c * z]
    }
    fn view(&self, v: Point) -> Point {
        self.rotate(sub(v, self.origin).map(|n| n / self.extent))
    }
    fn project(&self, [x, y, z]: Point) -> Xy {
        let factor = self.focal / if self.ortho { 4. } else { 4. - z };
        (self.center.0 + x * factor, self.center.1 - y * factor)
    }
    fn vertex(&self, o: &Object, p: Point, normal: Point) -> Vertex {
        let pos = self.view(add(o.position(o.theta), o.transform(p, false)));
        let n = unit(self.rotate(o.transform(normal, true)));
        let eye = if self.ortho {
            [0., 0., 1.]
        } else {
            unit(sub([0., 0., 4.], pos))
        };
        let light = [-0.44, 0.72, 0.53];
        let diffuse = dot(n, light).max(0.);
        let edge = (1. - dot(n, eye).clamp(0., 1.)).powi(3);
        let spec = dot(n, unit(add(light, eye))).max(0.).powi(32);
        let brightness = 0.56 + 0.12 * n[1] + 0.43 * diffuse;
        let color = std::array::from_fn(|i| {
            let base = o.color[i] * brightness;
            base + (255. - base) * (spec * o.gloss + 0.21 * edge + 0.10 * diffuse)
        });
        Vertex {
            xy: self.project(pos),
            depth: if self.ortho {
                pos[2] + 2.
            } else {
                (4. - pos[2]).recip()
            },
            color,
        }
    }
}

fn mesh(o: &Object, camera: &Camera, raster: &mut Raster, wire: bool) {
    let vertex = |p, n| camera.vertex(o, p, n);
    let mut quad = |a, b, c, d| {
        raster.triangle([a, b, c], wire);
        raster.triangle([a, c, d], wire);
    };
    if o.shape == "lathe" && o.profile.len() >= 2 {
        // Revolve the ordered [height, radius] cross-section. Reversing the path
        // down the inside of a vessel produces inward-facing normals.
        let steps = if wire { 24 } else { 56 };
        for section in o.profile.windows(2) {
            let (y0, r0) = section[0];
            let (y1, r1) = section[1];
            let ring = |i| {
                let (s, c) = (i as f32 * TAU / steps as f32).sin_cos();
                let n = [c * (y1 - y0), r0 - r1, s * (y1 - y0)];
                (
                    vertex([r0 * c, y0, r0 * s], n),
                    vertex([r1 * c, y1, r1 * s], n),
                )
            };
            let (mut a, mut b) = ring(0);
            for i in 1..=steps {
                let (d, c) = ring(i);
                quad(a, b, c, d);
                (a, b) = (d, c);
            }
        }
        return;
    }
    let torus = o.shape == "torus";
    if torus || o.shape == "sphere" {
        let steps = if wire { 24 } else { 48 };
        let rings = steps / 2;
        let at = |i: usize, j: usize| {
            let (su, cu) = (i as f32 * TAU / steps as f32).sin_cos();
            let t = j as f32 / rings as f32;
            let (sv, cv) = (if torus { t * TAU } else { (t - 0.5) * TAU / 2. }).sin_cos();
            let (r, y) = if torus {
                (0.72 + 0.26 * cv, 0.26 * sv)
            } else {
                (cv, sv)
            };
            vertex([cu * r, y, su * r], [cu * cv, sv, su * cv])
        };
        let mut prev: Vec<_> = (0..=rings).map(|j| at(0, j)).collect();
        for i in 1..=steps {
            let mut a = prev[0];
            prev[0] = at(i, 0);
            for j in 1..=rings {
                let b = prev[j];
                prev[j] = at(i, j);
                quad(a, b, prev[j], prev[j - 1]);
                a = b;
            }
        }
        return;
    }
    let round = matches!(o.shape.as_str(), "rod" | "cylinder" | "cone");
    let pointy = matches!(o.shape.as_str(), "pyramid" | "cone");
    let sides = if round { 48 } else { 4 };
    let at = |i: usize| {
        let (z, x) = ((i as f32 + 0.5) * TAU / sides as f32).sin_cos();
        let r = if round { 0.72 } else { 1. };
        let bottom = [r * x, -0.7, r * z];
        let top = if pointy {
            [0., 0.7, 0.]
        } else {
            [r * x, 0.7, r * z]
        };
        (bottom, top, [x, if pointy { r / 1.4 } else { 0. }, z])
    };
    for i in 0..sides {
        let (a, b, mut n) = at(i);
        let (d, c, mut m) = at(i + 1);
        if !round {
            n = cross(sub(b, a), sub(d, a));
            m = n;
        }
        quad(vertex(a, n), vertex(b, n), vertex(c, m), vertex(d, m));
    }
    for i in 1..sides - 1 {
        let bottom = [0., -1., 0.];
        let top = [0., 1., 0.];
        raster.triangle([0, i, i + 1].map(|j| vertex(at(j).0, bottom)), wire);
        if !pointy {
            raster.triangle([0, i + 1, i].map(|j| vertex(at(j).1, top)), wire);
        }
    }
}

// Keep the last raster for static blocks, including when another scene is animating.
pub(super) struct Cached {
    scene: Scene,
    resolution: (usize, usize),
    image: Arc<RenderImage>,
    floor: f32,
}
impl Scene {
    fn draw(&self, w: usize, h: usize) -> Arc<RenderImage> {
        let camera = Camera::new(self, w as f32, h as f32);
        let mut raster = Raster::new(w, h);
        for o in &self.objects {
            mesh(o, &camera, &mut raster, self.wire);
        }
        raster.image()
    }

    pub(super) fn targets(&self, w: f32, h: f32) -> Vec<(Xy, f32, String)> {
        let camera = Camera::new(self, w, h);
        self.objects
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let pos = camera.view(o.position(o.theta));
                (
                    camera.project(pos),
                    (camera.focal * o.radius() / camera.extent).max(15.),
                    format!("objects[{i}] {}", o.label),
                )
            })
            .collect()
    }
    pub fn paint(&self, pen: &mut Pen, w: f32, h: f32, cache: &mut Option<Cached>) {
        if w <= 0. || h <= 0. {
            return;
        }
        // Limit CPU load and atlas usage independently of canvas or desktop scaling.
        let factor = (pen.window.scale_factor() * 1.5)
            .min((950_000. / (w * h)).sqrt())
            .min(2048. / w.max(h));
        let resolution = (
            (w * factor).round().max(1.) as usize,
            (h * factor).round().max(1.) as usize,
        );
        if cache
            .as_ref()
            .is_none_or(|c| c.resolution != resolution || c.scene != *self)
        {
            let image = self.draw(resolution.0, resolution.1);
            // Use the silhouette so the shadow touches even a long or tilted assembly.
            let floor = image
                .as_bytes(0)
                .and_then(|bytes| bytes.as_chunks::<4>().0.iter().rposition(|p| p[3] != 0))
                .map_or(0., |i| (i / resolution.0 + 1) as f32 / resolution.1 as f32);
            if let Some(old) = cache.replace(Cached {
                floor,
                scene: self.clone(),
                resolution,
                image,
            }) {
                pen.cx.drop_image(old.image, Some(pen.window));
            }
        }
        let camera = Camera::new(self, w, h);
        // Soft contact on the neutral studio floor for static assemblies.
        if !self.wire
            && self.objects.iter().all(|o| o.orbit == 0.)
            && let Some(cache) = cache
            && cache.floor > 0.
            && cache.floor < 1.
        {
            let floor = cache.floor * h;
            let radius = (camera.focal * 0.18).min(w / 2.);
            for i in 1..=15 {
                let rx = radius * i as f32 / 15.;
                let ry = rx * 0.11;
                pen.rounded(
                    (w * 0.5 - rx, floor - ry),
                    (rx * 2., ry * 2.),
                    [ry; 4],
                    theme::text().opacity(0.008),
                );
            }
        }
        for o in &self.objects {
            if o.orbit > 0. {
                let path: Vec<_> = (0..=96)
                    .map(|i| camera.project(camera.view(o.position(TAU * i as f32 / 96.))))
                    .collect();
                pen.line(&path, pen.hair(), theme::border());
            }
        }
        let bounds = pen.bounds(0., 0., w, h);
        if let Some(c) = cache {
            pen.window
                .paint_image(
                    bounds,
                    bounds,
                    Corners::default(),
                    c.image.clone(),
                    0,
                    false,
                )
                .ok();
        }

        let mut used: Vec<(f32, f32, f32)> = vec![];
        let s = pen.s;
        for o in &self.objects {
            if o.label.is_empty() {
                continue;
            }
            let pos = camera.view(o.position(o.theta));
            let (x, y) = camera.project(pos);
            if x < 0. || x > w || y < 0. || y > h {
                continue;
            }
            let label = pen.fit(&o.label, w * 0.44, |txt| pen.small(txt));
            let text_width = width(&label);
            let left = (x - text_width / 2.).clamp(6. * s, (w - text_width - 6. * s).max(6. * s));
            let right = left + text_width;
            let radius = camera.focal * o.radius()
                / camera.extent
                / if self.ortho { 4. } else { 4. - pos[2] };
            let base = (y + radius + 13. * s).min(h - 12. * s);
            let Some(top) = [base, y - radius - 13. * s, base - 23. * s, base + 23. * s]
                .into_iter()
                .find(|ty| {
                    *ty >= 10. * s
                        && *ty <= h - 10. * s
                        && !used.iter().any(|&(a, b, c)| {
                            left < b + 12. * s && right > a - 12. * s && (*ty - c).abs() < 21. * s
                        })
                })
            else {
                continue;
            };
            used.push((left, right, top));
            pen.rounded(
                (left - 5. * s, top - 9. * s),
                (text_width + 10. * s, 18. * s),
                [5. * s; 4],
                theme::surface().opacity(0.94),
            );
            pen.text(&label, left, top);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn scene(o: Value) -> Scene {
        Scene {
            objects: vec![Object::parse(&o, 0., true)],
            angles: (25., 17.),
            zoom: 1.,
            ortho: false,
            wire: false,
        }
    }
    #[test]
    fn every_shape_has_a_solid_silhouette() {
        for name in [
            "cube", "pyramid", "torus", "cylinder", "cone", "sphere", "rod",
        ] {
            let s = scene(json!({"shape":name,"from":[0.,-1.,0.],"to":[0.,1.,0.]}));
            let img = s.draw(120, 120);
            let covered = img
                .as_bytes(0)
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 0)
                .count();
            assert!(covered > 300, "{name}: {covered}");
        }
    }
    #[test]
    fn lathe_preserves_the_open_neck_of_a_vessel() {
        let mut s = scene(json!({"shape":"lathe","profile":[[-1,0.8],[1,0.8],[1,0.6],[-1,0.6]]}));
        s.angles = (0., 90.);
        s.ortho = true;
        let img = s.draw(200, 200);
        let pixels = img.as_bytes(0).unwrap().as_chunks::<4>().0;
        assert_eq!(pixels[200 * 100 + 100][3], 0);
        assert_eq!(pixels[200 * 100 + 144][3], 255);
    }

    #[test]
    fn sphere_has_no_holes_and_is_smooth() {
        let img = scene(json!({"shape":"sphere"})).draw(200, 200);
        let pixels = img.as_bytes(0).unwrap().as_chunks::<4>().0;
        let row = &pixels[200 * 100 + 25..200 * 100 + 175];
        assert!(row.iter().all(|p| p[3] == 255));
        assert!(row.windows(2).filter(|p| p[0] != p[1]).count() > 70);
    }
    #[test]
    fn scene_recenters_and_orthographic_view_removes_foreshortening() {
        let mut s = scene(json!({"position":[1000,10,30]}));
        let c = Camera::new(&s, 100., 100.);
        assert_eq!(c.project(c.view([1000., 10., 30.])), (50., 50.));
        assert!(c.project([1., 0., 1.]).0 > c.project([1., 0., -1.]).0);
        s.ortho = true;
        let c = Camera::new(&s, 100., 100.);
        assert_eq!(c.project([1., 0., 1.]), c.project([1., 0., -1.]));
    }
    #[test]
    fn tilted_orbit_and_rods() {
        let obj = Object::parse(&json!({"period":8,"orbit":3,"inclination":90}), 2., true);
        let p = obj.position(obj.theta);
        assert!(p[0].abs() < 0.0001 && (p[1] - 3.).abs() < 0.0001);
        let o = Object::parse(
            &json!({"shape":"rod","from":[0,1,3],"to":[3,2,1]}),
            0.,
            false,
        );
        let end = add(o.center, o.transform([0., 0.7, 0.], false));
        assert!(sub(end, [3., 2., 1.]).iter().all(|v| v.abs() < 1e-5));
    }
}

#[cfg(test)]
#[test]
fn documented_examples() {
    let docs = include_str!("../../../../docs/science.md");
    for s in docs.split("```json").skip(1) {
        let v: Value = serde_json::from_str(s.split("```").next().unwrap()).unwrap();
        let objects = v["objects"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, o)| Object::parse(o, 0., i == 0))
            .collect();
        let scene = Scene {
            objects,
            angles: (25., 17.),
            zoom: 1.,
            ortho: false,
            wire: false,
        };
        let img = scene.draw(540, 320);
        assert!(
            img.as_bytes(0)
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 0)
                .count()
                > 10_000
        );
    }
}

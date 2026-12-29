//! Small, bounded software depth buffer. Interpolate reciprocal depth so intersecting
//! solids occlude each other correctly even when their centres are at the same depth.
use super::geometry::Point;
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) struct Vertex {
    pub xy: (f32, f32),
    pub depth: f32,
    pub color: Point,
}

pub(super) struct Raster {
    width: usize,
    height: usize,
    depth: Vec<f32>,
    pixels: Vec<u8>,
}
impl Raster {
    pub fn new(w: usize, h: usize) -> Self {
        Self {
            width: w,
            height: h,
            depth: vec![0.; w * h],
            pixels: vec![0; 4 * w * h],
        }
    }
    pub fn image(self) -> Arc<RenderImage> {
        let pixels =
            RgbaImage::from_raw(self.width as u32, self.height as u32, self.pixels).unwrap();
        Arc::new(RenderImage::new(vec![Frame::new(pixels)]))
    }

    pub fn triangle(&mut self, [a, b, c]: [Vertex; 3], wire: bool) {
        let (x, y) = a.xy;
        let (bx, by) = (b.xy.0 - x, b.xy.1 - y);
        let (cx, cy) = (c.xy.0 - x, c.xy.1 - y);
        let det = bx * cy - cx * by;
        // Front faces wind clockwise in world coordinates after the screen Y flip.
        if det >= -1e-6 {
            return;
        }
        let left = x.min(b.xy.0).min(c.xy.0) as usize;
        let top = y.min(b.xy.1).min(c.xy.1) as usize;
        let right = self.width.min(x.max(b.xy.0).max(c.xy.0).ceil() as usize);
        let bottom = self.height.min(y.max(b.xy.1).max(c.xy.1).ceil() as usize);
        if left >= right || top >= bottom {
            return;
        }
        let inv = det.recip();
        let thickness = if wire { 1.25 * inv.abs() } else { 0. };
        let edges = [
            (bx - cx).hypot(by - cy) * thickness,
            cx.hypot(cy) * thickness,
            bx.hypot(by) * thickness,
        ];
        for row in top..bottom {
            let dy = row as f32 + 0.5 - y;
            for col in left..right {
                let dx = col as f32 + 0.5 - x;
                let v = (dx * cy - dy * cx) * inv;
                let w = (dy * bx - dx * by) * inv;
                let u = 1. - v - w;
                if u < -1e-5 || v < -1e-5 || w < -1e-5 {
                    continue;
                }
                let i = row * self.width + col;
                let z = u * a.depth + v * b.depth + w * c.depth;
                if z <= self.depth[i] {
                    continue;
                }
                self.depth[i] = z;
                let ink = if wire && (u < edges[0] || v < edges[1] || w < edges[2]) {
                    0.56
                } else {
                    1.
                };
                for k in 0..3 {
                    let value = u * a.color[k] + v * b.color[k] + w * c.color[k];
                    self.pixels[4 * i + 2 - k] = (value * ink + 0.5) as u8;
                }
                self.pixels[4 * i + 3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intersecting_triangles_are_order_independent() {
        let tri = |color, depth: [f32; 3]| {
            std::array::from_fn(|i| Vertex {
                xy: [(1., 1.), (1., 12.), (12., 1.)][i],
                depth: depth[i],
                color,
            })
        };
        let red = tri([255., 0., 0.], [1., 1., 3.]);
        let blue = tri([0., 0., 255.], [2.03; 3]);
        let mut buf = Raster::new(12, 12);
        buf.triangle(red, false);
        buf.triangle(blue, false);
        let mut other = Raster::new(12, 12);
        other.triangle(blue, false);
        other.triangle(red, false);
        assert_eq!(buf.pixels, other.pixels);
        assert_eq!(buf.pixels[4 * (2 * 12 + 2)], 255);
        assert_eq!(buf.pixels[4 * (2 * 12 + 9) + 2], 255);
    }
}

//! Which part of the canvas the window shows.

use crate::layout::{COLUMN, Rect};
use std::time::Instant;

const PAN_DECAY: f32 = 12.;

pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 3.;
/// The automatic zoom never makes text smaller than this.
const MIN_FIT: f32 = 0.7;
const SIDE: f32 = 48.;
/// Free space above the first block, in window pixels.
pub const TOP: f32 = 28.;

#[derive(Clone, Debug)]
pub struct Camera {
    /// Canvas position of the top left corner of the view.
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
    /// Size of the view in window pixels.
    pub size: (f32, f32),
    /// Where a smooth scroll is heading.
    target: Option<(f32, f32)>,
    /// The user has not chosen a zoom, so it adapts to the window.
    fitted: bool,
    destination: Option<f32>,
    /// Cursor in window pixels and accumulated scale for discrete zoom input.
    wheel_zoom: Option<((f32, f32), f32)>,
    /// Last pointer sample and low-pass velocity in screen pixels/second.
    pan_sample: Option<(Instant, f32, f32)>,
}

impl Camera {
    pub fn new(size: (f32, f32)) -> Self {
        let mut camera = Self {
            x: 0.,
            y: 0.,
            zoom: 1.,
            size,
            target: None,
            fitted: true,
            destination: None,
            wheel_zoom: None,
            pan_sample: None,
        };
        camera.fit();
        camera.y = -TOP / camera.zoom;
        camera
    }

    /// Centres the column at the zoom that suits the window.
    pub fn fit(&mut self) {
        self.wheel_zoom = None;
        let top = self.y * self.zoom;
        let width = self.size.0;
        self.zoom = ((width - 2. * SIDE) / COLUMN).clamp(MIN_FIT, 1.);
        let visible = width / self.zoom;
        // A window too narrow for the column shows its left edge instead of its middle.
        self.x = ((COLUMN - visible) / 2.).min(-SIDE / 2. / self.zoom);
        self.y = top / self.zoom;
        self.target = None;
        self.destination = None;
        self.fitted = true;
    }

    pub fn restore(&mut self, [x, y, z]: [f32; 3]) {
        if x.is_finite() && y.is_finite() && (MIN_ZOOM..=MAX_ZOOM).contains(&z) {
            self.wheel_zoom = None;
            self.zoom = z;
            self.x = x - self.size.0 / (2. * z);
            self.y = y;
            self.fitted = false;
            self.destination = None;
            self.target = None;
        }
    }

    pub fn resize(&mut self, size: (f32, f32)) {
        let change = size.0 - self.size.0;
        self.size = size;
        if self.fitted {
            self.fit();
        } else {
            self.x -= change / 2. / self.zoom;
        }
    }

    pub fn to_canvas(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x / self.zoom, self.y + y / self.zoom)
    }

    pub fn to_view(&self, x: f32, y: f32) -> (f32, f32) {
        ((x - self.x) * self.zoom, (y - self.y) * self.zoom)
    }

    pub fn visible(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            w: self.size.0 / self.zoom,
            h: self.size.1 / self.zoom,
        }
    }

    /// Exclude window chrome and the composer, in canvas coordinates.
    pub fn placement_space(&self, covered: f32) -> agentix_core::model::Space {
        let view = self.visible();
        let side = 24. / self.zoom;
        agentix_core::model::Space {
            left: view.x + side,
            top: view.y + TOP / self.zoom,
            right: view.right() - side,
            bottom: view.bottom() - covered / self.zoom,
        }
    }

    /// Zooms while the canvas point under `at` stays where it is.
    pub fn zoom_at(&mut self, at: (f32, f32), zoom: f32) {
        self.wheel_zoom = None;
        let (x, y) = self.to_canvas(at.0, at.1);
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.x = x - at.0 / self.zoom;
        self.y = y - at.1 / self.zoom;
        self.target = None;
        self.destination = None;
        self.fitted = false;
    }

    pub fn glide_zoom(&mut self, at: (f32, f32), factor: f32) {
        let base = self.wheel_zoom.map_or(self.zoom, |(_, z)| z);
        self.wheel_zoom = Some((at, (base * factor).clamp(MIN_ZOOM, MAX_ZOOM)));
        self.target = None;
        self.destination = None;
        self.fitted = false;
    }

    pub fn zoom_pending(&self) -> bool {
        self.wheel_zoom.is_some()
    }

    pub fn step_zoom(&mut self, seconds: f32, animate: bool) {
        let Some((at, target)) = self.wheel_zoom else {
            return;
        };
        let remaining = (self.zoom - target) * (-seconds * 26.).exp();
        if animate && remaining.abs() > 0.0005 * target {
            self.zoom_at(at, target + remaining);
            self.wheel_zoom = Some((at, target));
        } else {
            self.zoom_at(at, target);
        }
    }

    /// Moves the view by window pixels.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        self.pan_sample = None;
        self.wheel_zoom = None;
        self.x -= dx / self.zoom;
        self.y -= dy / self.zoom;
        self.target = None;
        self.destination = None;
        self.fitted &= dx == 0.;
    }

    pub fn begin_pan(&mut self, now: Instant) {
        // A new press must catch moving content without changing its position.
        self.pan_sample = Some((now, 0., 0.));
        self.target = None;
        self.destination = None;
        self.wheel_zoom = None;
    }

    pub fn drag_pan(&mut self, dx: f32, dy: f32, now: Instant) {
        let (last, vx, vy) = self.pan_sample.unwrap_or((now, 0., 0.));
        self.pan(dx, dy);
        let dt = now.duration_since(last).as_secs_f32().max(0.001);
        let weight = 1. - (-dt / 0.035).exp();
        let vx = vx + (dx / dt - vx) * weight;
        let vy = vy + (dy / dt - vy) * weight;
        self.pan_sample = Some((now, vx, vy));
    }

    pub fn release_pan(&mut self, now: Instant) {
        let Some((last, vx, vy)) = self.pan_sample.take() else {
            return;
        };
        let speed = vx.hypot(vy);
        let pause = now.duration_since(last).as_secs_f32();
        if pause >= 0.08 || speed < 80. {
            return;
        }
        // Distance under exponential friction. A short hold before release
        // brakes the throw, and a single large pointer jump stays bounded.
        let distance = speed.min(3200.) * (1. - pause / 0.08) / PAN_DECAY;
        self.glide(distance * vx / speed, distance * vy / speed);
    }

    /// Like `pan`, but glides there. Wheel notches add up.
    pub fn glide(&mut self, dx: f32, dy: f32) {
        self.wheel_zoom = None;
        if self.destination.take().is_some() {
            self.target = None;
        }
        let (x, y) = self.target.unwrap_or((self.x, self.y));
        self.target = Some((x - dx / self.zoom, y - dy / self.zoom));
        self.fitted &= dx == 0.;
    }

    pub fn focus(&mut self, r: Rect, covered: f32, max: f32) {
        self.wheel_zoom = None;
        let height = (self.size.1 - covered).max(1.);
        let z = ((self.size.0 - 64.) / r.w.max(1.))
            .min((height - 56.) / r.h.max(1.))
            .clamp(MIN_ZOOM, max);
        self.destination = Some(z);
        self.target = Some((
            r.x + (r.w - self.size.0 / z) * 0.5,
            r.y + ((r.h - height / z) * 0.5).min(-TOP / z),
        ));
        self.fitted = false;
    }

    /// Scrolls so that `block` is visible above whatever covers the lowest
    /// `covered` window pixels. The start of a block that is too tall wins.
    pub fn reveal(&mut self, block: &Rect, covered: f32) {
        self.wheel_zoom = None;
        let space = self.placement_space(covered);
        if block.x < space.left - 1.
            || block.right() > space.right + 1.
            || (block.h > space.bottom - space.top
                && block.h * MIN_FIT <= self.size.1 - covered - 56.
                && self.zoom > MIN_FIT)
        {
            let z = ((self.size.0 - 64.) / block.w.max(1.))
                .min(((self.size.1 - covered - 56.) / block.h.max(1.)).max(MIN_FIT))
                .clamp(MIN_ZOOM, self.zoom);
            self.destination = Some(z);
            self.target = Some((
                block.x + (block.w - self.size.0 / z) * 0.5,
                (block.bottom() - (self.size.1 - covered) / z)
                    .max(self.y)
                    .min(block.y - TOP / z),
            ));
            self.fitted = false;
            return;
        }
        let view = self.size.1 / self.zoom;
        let top = block.y - TOP / self.zoom;
        let bottom = block.bottom() + covered / self.zoom - view;
        let y = self.y.max(bottom).min(top);
        if (y - self.y).abs() > 0.5 / self.zoom {
            self.target = Some((self.target.map_or(self.x, |t| t.0), y));
        }
    }

    /// Keeps part of `content` in the view.
    pub fn clamp(&mut self, content: &Rect, covered: f32) {
        if self.destination.is_some() {
            return;
        }
        let clamp = |value: f32, start: f32, end: f32, view: f32| {
            let slack = view * 0.35;
            let (a, b) = (start, end - view);
            value.clamp(a.min(b) - slack, a.max(b) + slack)
        };
        let (w, h) = (self.size.0 / self.zoom, self.size.1 / self.zoom);
        let end = content.bottom() + covered / self.zoom;
        let limit = |(x, y): (f32, f32)| {
            (
                clamp(x, content.x, content.right(), w),
                clamp(y, content.y - TOP / self.zoom, end, h),
            )
        };
        let target = self.target.map(limit);
        (self.x, self.y) = limit((self.x, self.y));
        self.target = target;
    }

    /// Advances a smooth scroll and says whether it needs another frame.
    pub fn step(&mut self, seconds: f32, animate: bool) -> bool {
        let Some((x, y)) = self.target else {
            return false;
        };
        let z = self.destination.unwrap_or(self.zoom);
        let near = 0.5 / self.zoom;
        if !animate
            || ((z - self.zoom).abs() < 0.001
                && (x - self.x).abs() < near
                && (y - self.y).abs() < near)
        {
            self.zoom = z;
            (self.x, self.y) = (x, y);
            self.target = None;
            self.destination = None;
            return false;
        }
        let rate = if self.destination.is_some() {
            16.
        } else {
            PAN_DECAY
        };
        let t = 1. - (-seconds * rate).exp();
        // Interpolate the projected translation along with scale. A distant
        // focus point then follows a straight line instead of swinging wide.
        self.zoom += (z - self.zoom) * t;
        let shift = t * z / self.zoom;
        self.x += (x - self.x) * shift;
        self.y += (y - self.y) * shift;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flick_coasts_until_braked_or_interrupted() {
        let mut c = Camera::new((1300., 700.));
        let start = Instant::now();
        let at = |ms| start + std::time::Duration::from_millis(ms);
        c.begin_pan(start);
        c.drag_pan(50., 0., at(16));
        let x = c.x;
        c.release_pan(at(16));
        assert!(c.step(0.016, true));
        assert!(c.x < x && c.x > x - 270.);
        c.begin_pan(at(50));
        assert!(!c.step(0.016, true));
        c.drag_pan(30., 0., at(66));
        c.release_pan(at(200));
        assert!(!c.step(0.016, true));
    }

    #[test]
    fn discrete_zoom_accumulates_and_tracks_the_pointer_until_interrupted() {
        let mut c = Camera::new((1500., 900.));
        let at = (245., 411.);
        let anchor = c.to_canvas(at.0, at.1);
        c.glide_zoom(at, 1.2);
        c.step_zoom(0.016, true);
        assert!(c.zoom > 1. && c.zoom < 1.2);
        c.glide_zoom(at, 1.2);
        for _ in 0..60 {
            c.step_zoom(0.016, true);
            let p = c.to_canvas(at.0, at.1);
            assert!((p.0 - anchor.0).abs() < 0.01 && (p.1 - anchor.1).abs() < 0.01);
        }
        assert!(!c.zoom_pending());
        assert!((c.zoom - 1.44).abs() < 0.0001);
        c.glide_zoom(at, 3.);
        c.pan(10., 0.);
        assert!(!c.zoom_pending());
        c.glide_zoom(at, 3.);
        c.step_zoom(0., false);
        assert_eq!(c.zoom, MAX_ZOOM);
        assert!(!c.zoom_pending());
    }

    #[test]
    fn focus_fits_and_pan_interrupts() {
        let r = Rect {
            x: 3000.,
            y: 100.,
            w: 1250.,
            h: 800.,
        };
        let mut c = Camera::new((900., 700.));
        c.focus(r, 150., 2.);
        assert!(c.step(0.016, true));
        c.step(0., false);
        assert!(c.to_view(r.right(), r.bottom()).1 < 550.);
        assert!(c.to_view(r.x, r.y).0 > 0.);
        c.focus(r, 0., 1.);
        c.pan(1., 1.);
        assert!(!c.step(1., true));
    }
    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let mut camera = Camera::new((1400., 900.));
        let before = camera.to_canvas(300., 200.);
        camera.zoom_at((300., 200.), 2.);
        let after = camera.to_canvas(300., 200.);
        assert!((before.0 - after.0).abs() < 0.01 && (before.1 - after.1).abs() < 0.01);
        camera.zoom_at((0., 0.), 99.);
        assert_eq!(camera.zoom, MAX_ZOOM);
    }

    #[test]
    fn fits_the_column_but_not_too_small() {
        assert_eq!(Camera::new((1600., 900.)).zoom, 1.);
        assert_eq!(Camera::new((1600., 900.)).x, -200.);
        let narrow = Camera::new((700., 900.));
        assert_eq!(narrow.zoom, 0.7);
        assert!(narrow.x < 0.);
    }

    #[test]
    fn reveals_the_end_or_the_start_of_a_block() {
        let mut camera = Camera::new((1600., 800.));
        let block = |y, h| Rect {
            x: 0.,
            y,
            w: 100.,
            h,
        };
        camera.reveal(&block(0., 100.), 150.);
        assert!(!camera.step(1., false));
        assert_eq!(camera.y, -TOP);
        camera.reveal(&block(900., 200.), 150.);
        camera.step(1., false);
        assert_eq!(camera.y, 1100. + 150. - 800.);
        camera.reveal(&block(2000., 5000.), 150.);
        camera.step(1., false);
        assert_eq!(camera.y, 2000. - TOP);
    }
}

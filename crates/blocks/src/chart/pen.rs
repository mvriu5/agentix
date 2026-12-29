//! Drawing in plain f32 pixels relative to the chart, on top of GPUI's paint calls.

use crate::theme;
use gpui::{
    App, Background, Bounds, BoxShadow, Corners, FontFeatures, FontWeight, Hsla, LineCap, LineJoin,
    PathBuilder, PathStyle, Pixels, Point, ShapedLine, StrokeOptions, TextAlign, TextRun, Window,
    fill, font, point, px, quad, size,
};
use std::sync::{Arc, LazyLock};

pub type Xy = (f32, f32);

pub struct Pen<'a> {
    pub origin: Point<Pixels>,
    /// Canvas zoom.
    pub s: f32,
    pub window: &'a mut Window,
    pub cx: &'a mut App,
}

/// Digits of equal width, for everything that stands in columns.
pub fn tabular() -> FontFeatures {
    static FEATURES: LazyLock<FontFeatures> =
        LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".into(), 1)])));
    FEATURES.clone()
}

impl Pen<'_> {
    fn at(&self, (x, y): Xy) -> Point<Pixels> {
        self.origin + point(px(x), px(y))
    }

    pub fn bounds(&self, x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(self.at((x, y)), size(px(w.max(0.)), px(h.max(0.))))
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Hsla) {
        let bounds = self.bounds(x, y, w, h);
        self.window.paint_quad(fill(bounds, color));
    }

    /// `radii` run clockwise from the top left.
    pub fn rounded(&mut self, (x, y): Xy, (w, h): Xy, radii: [f32; 4], color: Hsla) {
        let [a, b, c, d] = radii.map(px);
        let corners = Corners {
            top_left: a,
            top_right: b,
            bottom_right: c,
            bottom_left: d,
        };
        let bounds = self.bounds(x, y, w, h);
        self.window.paint_quad(fill(bounds, color).corner_radii(corners));
    }

    /// At least one pixel, however far the canvas is zoomed out.
    pub fn hair(&self) -> f32 {
        self.whole(self.s)
    }

    /// Rounds a length to device pixels. Otherwise equal marks come out one pixel wider or
    /// narrower, depending on where they are.
    pub fn whole(&self, length: f32) -> f32 {
        let factor = self.window.scale_factor();
        (length * factor).round().max(1.) / factor
    }

    pub fn dot(&mut self, (x, y): Xy, radius: f32, ring: f32, color: Hsla) {
        for (r, color) in [(radius + ring, theme::surface()), (radius, color)] {
            let r = self.whole(r * 2.) / 2.;
            self.rounded((x - r, y - r), (r * 2., r * 2.), [r; 4], color);
        }
    }

    pub fn line(&mut self, points: &[Xy], width: f32, color: Hsla) {
        let style = PathStyle::Stroke(StrokeOptions {
            line_width: width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        });
        self.path(PathBuilder::default().with_style(style), points, false, color.into());
    }

    pub fn dashed(&mut self, from: Xy, to: Xy, color: Hsla) {
        let dashes = [px(6. * self.s), px(4. * self.s)];
        let path = PathBuilder::stroke(px(1.5 * self.s)).dash_array(&dashes);
        self.path(path, &[from, to], false, color.into());
    }

    pub fn polygon(&mut self, points: &[Xy], color: impl Into<Background>) {
        self.path(PathBuilder::fill(), points, true, color.into());
    }

    fn path(&mut self, mut path: PathBuilder, points: &[Xy], close: bool, color: Background) {
        let mut points = points.iter();
        let Some(first) = points.next() else { return };
        path.move_to(self.at(*first));
        for point in points {
            path.line_to(self.at(*point));
        }
        if close {
            path.close();
        }
        if let Ok(path) = path.build() {
            self.window.paint_path(path, color);
        }
    }

    pub fn shape(&self, text: &str, size: f32, color: Hsla, weight: FontWeight) -> ShapedLine {
        let mut font = font(theme::FONT);
        font.weight = weight;
        font.features = tabular();
        let run = TextRun {
            len: text.len(),
            font,
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text = text.replace('\n', " ");
        self.window
            .text_system()
            .shape_line(text.into(), px(size * self.s), &[run], None)
    }

    pub fn small(&self, text: &str) -> ShapedLine {
        self.shape(text, 12., theme::muted(), FontWeight::NORMAL)
    }

    /// Shortens the text with an ellipsis until it fits.
    pub fn fit(&self, text: &str, max: f32, shape: impl Fn(&str) -> ShapedLine) -> ShapedLine {
        let full = shape(text);
        if width(&full) <= max {
            return full;
        }
        let chars: Vec<char> = text.chars().collect();
        let mut keep = (chars.len() as f32 * max / width(&full)) as usize;
        loop {
            let short: String = chars[..keep.min(chars.len())].iter().collect();
            let line = shape(&format!("{}…", short.trim_end()));
            if keep == 0 || width(&line) <= max {
                return line;
            }
            keep -= 1;
        }
    }

    /// Paints with the left edge at x and vertically centred on y.
    pub fn text(&mut self, line: &ShapedLine, x: f32, y: f32) {
        let height = line.ascent + line.descent;
        let origin = self.at((x, y - f32::from(height) / 2.));
        line.paint(origin, height, TextAlign::Left, None, self.window, self.cx)
            .ok();
    }

    pub fn card(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let s = self.s;
        let bounds = self.bounds(x, y, w, h);
        let radius = px(8. * s);
        let shadow = |alpha, y: f32, blur: f32| BoxShadow {
            color: gpui::hsla(0., 0., 0., alpha),
            offset: point(px(0.), px(y * s)),
            blur_radius: px(blur * s),
            spread_radius: px(0.),
            inset: false,
        };
        self.window.paint_drop_shadows(
            bounds,
            Corners::all(radius),
            &[shadow(0.08, 4., 16.), shadow(0.04, 1., 3.)],
        );
        self.window.paint_quad(quad(
            bounds,
            radius,
            theme::surface(),
            px(1.),
            theme::border(),
            Default::default(),
        ));
    }
}

pub fn width(line: &ShapedLine) -> f32 {
    f32::from(line.width())
}

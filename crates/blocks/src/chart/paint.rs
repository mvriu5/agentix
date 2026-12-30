//! Paints one frame of a chart.

use super::{
    frame::Frame,
    pen::{Pen, Xy, width},
    spec::{At, Chart, Kind, Point, Series},
};
use crate::{
    number::{self, Ticks, amount, with_unit},
    theme,
};
use gpui::{ContentMask, FontWeight, Hsla, ShapedLine, rgb};
use std::rc::Rc;

pub struct Scene {
    pub chart: Rc<Chart>,
    pub frame: Frame,
    /// What it is moving to. Labels take their place from here, or they would jump about.
    pub rest: Frame,
    /// The value axis the frame is moving to.
    pub ticks: Ticks,
    pub params: Vec<f64>,
    /// Growing from nothing, not from an earlier state.
    pub opening: bool,
}

const BAR: f32 = 24.;
/// Between touching bars.
const GAP: f32 = 2.;

/// The unit as it stands behind every number, or nothing if it is too long for that and
/// belongs next to the axis title.
pub fn short_unit(chart: &Chart) -> &str {
    let limit = if chart.labelled() { 10 } else { 4 };
    if chart.unit.chars().count() <= limit { &chart.unit } else { "" }
}

fn ink(color: u32) -> Hsla {
    rgb(color).into()
}

fn baseline_ink() -> Hsla {
    theme::baseline()
}

/// Bars that stand side by side in one category.
fn slots(chart: &Chart) -> usize {
    let bars = chart.series.iter().filter(|s| s.kind == Kind::Bar).count();
    if chart.stacked { bars.min(1) } else { bars }
}

/// Unscaled height of the drawing.
pub fn height(chart: &Chart) -> f32 {
    chart.height.unwrap_or_else(|| {
        if chart.horizontal {
            let rows = chart.cats.as_ref().map_or(1, Vec::len) as f32;
            let slots = slots(chart) as f32;
            let axis = if chart.labelled() { 4. } else { 28. };
            (rows * (slots * (20. + GAP) + 16.) + axis).clamp(60., 1600.)
        } else {
            320.
        }
    })
}

struct Tip {
    title: String,
    rows: Vec<(u32, String, String)>,
    at: Xy,
}

pub fn paint(scene: &Scene, w: f32, h: f32, mouse: Option<Xy>, pen: &mut Pen) -> Option<String> {
    if w < 40. * pen.s || h < 40. * pen.s {
        return None;
    }
    let tip = if scene.chart.kind.round() {
        pie(scene, w.min(h), mouse, pen)
    } else if scene.chart.horizontal {
        horizontal(scene, w, h, mouse, pen)
    } else {
        cartesian(scene, w, h, mouse, pen)
    };
    if let Some(tip) = tip {
        tooltip(&tip, w, h, pen);
        return Some(tip.title);
    }
    None
}

/// Where values are on screen.
struct Plot {
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    /// Free space before the first and after the last x.
    pad: f32,
    x: (f64, f64),
    y: (f64, f64),
}

impl Plot {
    fn right(&self) -> f32 {
        self.left + self.w
    }
    fn bottom(&self) -> f32 {
        self.top + self.h
    }
    fn x(&self, x: f64) -> f32 {
        let span = self.x.1 - self.x.0;
        let share = if span > 0. { (x - self.x.0) / span } else { 0.5 };
        self.left + self.pad + share.clamp(-10., 11.) as f32 * (self.w - 2. * self.pad)
    }
    /// Far outside values are cut off, because paths cannot hold them.
    fn y(&self, y: f64) -> f32 {
        let share = (y - self.y.0) / (self.y.1 - self.y.0);
        self.bottom() - share.clamp(-10., 11.) as f32 * self.h
    }
    fn x_at(&self, px: f32) -> f64 {
        let share = (px - self.left - self.pad) / (self.w - 2. * self.pad);
        self.x.0 + f64::from(share.clamp(0., 1.)) * (self.x.1 - self.x.0)
    }
    fn zero(&self) -> f32 {
        self.y(0f64.clamp(self.y.0, self.y.1))
    }
}

/// Category names below the axis: on one line, on two, or only every n-th.
fn category_labels(cats: &[String], space: f32, pen: &Pen) -> (Vec<(usize, Vec<ShapedLine>)>, usize) {
    let gap = 12. * pen.s;
    let single: Vec<ShapedLine> = cats.iter().map(|c| pen.small(c)).collect();
    let widest = single.iter().map(width).fold(0., f32::max);
    if widest + gap <= space {
        return (single.into_iter().map(|l| vec![l]).enumerate().collect(), 1);
    }
    let max = space - gap * 0.7;
    if cats.len() <= 16 && space >= 44. * pen.s {
        let broken: Option<Vec<_>> = cats
            .iter()
            .enumerate()
            .map(|(i, name)| Some((i, two_lines(name, max, pen)?)))
            .collect();
        // A few names are cut rather than left out, the tooltip has them in full.
        let cut = || {
            let cut = |c: &String| vec![pen.fit(c, max, |t| pen.small(t))];
            (cats.len() <= 10 && space >= 64. * pen.s)
                .then(|| cats.iter().map(cut).enumerate().collect())
        };
        if let Some(labels) = broken {
            return (labels, 2);
        }
        if let Some(labels) = cut() {
            return (labels, 1);
        }
    }
    let widest = widest.min(140. * pen.s);
    let every = ((widest + gap) / space.max(0.01)).ceil().max(1.) as usize;
    let labels = cats
        .iter()
        .enumerate()
        .step_by(every)
        .map(|(i, name)| (i, vec![pen.fit(name, widest, |t| pen.small(t))]))
        .collect();
    (labels, 1)
}

fn two_lines(name: &str, max: f32, pen: &Pen) -> Option<Vec<ShapedLine>> {
    let whole = pen.small(name);
    if width(&whole) <= max {
        return Some(vec![whole]);
    }
    name.match_indices([' ', '-', '/'])
        .filter_map(|(i, sign)| {
            let cut = if sign == " " { i } else { i + 1 };
            let lines = [pen.small(&name[..cut]), pen.small(name[cut..].trim_start())];
            let wider = width(&lines[0]).max(width(&lines[1]));
            (wider <= max).then_some((wider, lines))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, lines)| lines.into())
}

fn cartesian(scene: &Scene, w: f32, h: f32, mouse: Option<Xy>, pen: &mut Pen) -> Option<Tip> {
    let s = pen.s;
    let chart = &*scene.chart;
    let frame = &scene.frame;
    let bars = chart.has(Kind::Bar);
    let functions = chart.functions();
    let bare = chart.labelled();
    let unit = short_unit(chart);

    let values: Vec<(f64, ShapedLine)> = scene
        .ticks
        .values()
        .into_iter()
        .map(|v| (v, pen.small(&with_unit(scene.ticks.label(v), unit))))
        .collect();
    let widest = values.iter().map(|v| width(&v.1)).fold(0., f32::max);
    let left = if bare { 0. } else { widest + 10. * s };
    let ends = end_labels(scene, pen);
    let end = ends.iter().map(|e| e.room).fold(0., f32::max);
    let mut right = if end > 0. { end + 12. * s } else { 0. };

    // Labels at both ends of the x axis stick out by half their width.
    let numeric = chart.cats.is_none().then(|| {
        let count = ((w - left) / (64. * s)).clamp(2., 12.) as usize;
        let ticks = Ticks::nice(frame.x.0, frame.x.1, count, (Some(frame.x.0), Some(frame.x.1)));
        let whole = ticks.step >= 1. && frame.x.0 >= 1000. && frame.x.1 <= 3000.;
        let label = |v: f64| if whole { format!("{v:.0}") } else { ticks.label(v) };
        let labels: Vec<(f64, ShapedLine)> =
            ticks.values().into_iter().map(|v| (v, pen.small(&label(v)))).collect();
        labels
    });
    if let Some(last) = numeric.as_ref().and_then(|l| l.last()) {
        right = right.max(width(&last.1) / 2.);
    }

    let count = chart.cats.as_ref().map_or(0, Vec::len);
    let pad = if bars { 0. } else { 6. * s };
    let plot_w = w - left - right;
    let band = if bars || count < 2 {
        plot_w / count.max(1) as f32
    } else {
        (plot_w - 2. * pad) / (count - 1) as f32
    };
    let (names, rows) = match &chart.cats {
        Some(cats) => category_labels(cats, band, pen),
        None => (Vec::new(), 1),
    };
    let top = if bare { 24. * s } else { 8. * s };
    // Values of negative bars stand below them.
    let under = if bare && frame.y.0 < 0. { 18. } else { 0. };
    let plot = Plot {
        left,
        top,
        w: plot_w,
        h: h - top - (12. + 16. * rows as f32 + under) * s,
        pad: if bars { band / 2. } else { pad },
        x: frame.x,
        y: frame.y,
    };
    if plot.w < 20. * s || plot.h < 20. * s {
        return None;
    }
    let hair = pen.hair();

    // Grid and axis labels.
    if !bare {
        for (v, label) in &values {
            let y = plot.y(*v);
            if y < plot.top - 1. || y > plot.bottom() + 1. {
                continue;
            }
            pen.rect(plot.left, y - hair / 2., plot.w, hair, theme::border());
            pen.text(label, plot.left - 10. * s - width(label), y);
        }
    }
    let label_y = plot.bottom() + (16. + under) * s;
    for (i, lines) in &names {
        for (row, line) in lines.iter().enumerate() {
            let x = (plot.x(*i as f64) - width(line) / 2.).clamp(0., (w - width(line)).max(0.));
            pen.text(line, x, label_y + 16. * s * row as f32);
        }
    }
    for (v, label) in numeric.iter().flatten() {
        let x = plot.x(*v);
        if functions || chart.has(Kind::Scatter) {
            let color = if *v == 0. { baseline_ink() } else { theme::border() };
            pen.rect(x - hair / 2., plot.top, hair, plot.h, color);
        }
        pen.text(label, x - width(label) / 2., label_y);
    }

    let inside = mouse.filter(|(x, y)| {
        *x >= plot.left - 8. * s && *x <= plot.right() + 8. * s && *y >= 0. && *y <= h
    });
    let hover = inside.and_then(|mouse| hover(scene, &plot, mouse));
    if let Some(Hover { x, .. }) = &hover
        && bars
    {
        pen.rounded(
            (plot.x(*x) - band / 2., plot.top - 4. * s),
            (band, plot.h + 4. * s),
            [4. * s, 4. * s, 0., 0.],
            theme::subtle(),
        );
        // The highlight covers the grid, so draw its lines again on top.
        for (v, _) in values.iter().filter(|_| !bare) {
            let y = plot.y(*v);
            pen.rect(plot.x(*x) - band / 2., y - hair / 2., band, hair, theme::border());
        }
    }

    let mask = ContentMask {
        bounds: pen.bounds(plot.left - 6. * s, plot.top - 6. * s, plot.w + 12. * s, plot.h + 7. * s),
    };
    // The pen borrows the window, so it is rebuilt inside the clipped part.
    let (origin, cx) = (pen.origin, &mut *pen.cx);
    pen.window.with_content_mask(Some(mask), |window| {
        let pen = &mut Pen { origin, s, window, cx };
        areas(scene, &plot, pen);
        columns(scene, &plot, band, pen);
    });
    if (frame.y.0..=frame.y.1).contains(&0.) {
        pen.rect(plot.left, plot.zero() - hair / 2., plot.w, hair, baseline_ink());
    }
    let mut marks = Vec::new();
    for marker in &chart.markers {
        marks.extend(reference(marker, chart, &plot, pen));
    }
    let mask = ContentMask {
        bounds: pen.bounds(plot.left - 6. * s, plot.top - 6. * s, plot.w + 12. * s, plot.h + 12. * s),
    };
    let (origin, cx) = (pen.origin, &mut *pen.cx);
    pen.window.with_content_mask(Some(mask), |window| {
        let pen = &mut Pen { origin, s, window, cx };
        lines(scene, &plot, pen);
        dots(scene, &plot, pen);
    });
    for (label, x, y) in marks {
        let back = theme::surface().opacity(0.85);
        let (w, h) = (width(&label), 16. * s);
        pen.rounded((x - 4. * s, y - h / 2.), (w + 8. * s, h), [3. * s; 4], back);
        pen.text(&label, x, y);
    }
    if bare {
        cap_labels(scene, &plot, band, pen);
    }
    for end in &ends {
        let y = plot.y(end.y);
        pen.dot((plot.x(frame.x.1), y), 4. * s, 2. * s, ink(end.color));
        pen.text(&end.label, plot.right() + 8. * s, y);
    }

    let hover = hover?;
    let x = plot.x(hover.x);
    if !bars && !chart.has(Kind::Scatter) {
        pen.rect(x - hair / 2., plot.top, hair, plot.h, theme::faint());
    }
    for (y, color) in &hover.dots {
        if (frame.y.0..=frame.y.1).contains(y) {
            pen.dot((x, plot.y(*y)), 4.5 * s, 2. * s, ink(*color));
        }
    }
    Some(Tip {
        at: (if bars { x + band / 2. - 8. * s } else { x }, mouse?.1),
        ..hover.tip
    })
}

struct Hover {
    x: f64,
    dots: Vec<(f64, u32)>,
    tip: Tip,
}

fn x_name(chart: &Chart, x: f64) -> String {
    match &chart.cats {
        Some(cats) => cats.get(x as usize).cloned().unwrap_or_default(),
        None if x.fract() == 0. && (1000. ..3000.).contains(&x) => format!("{x:.0}"),
        None => number::value(x),
    }
}

/// Finds the data position closest to the mouse.
fn hover(scene: &Scene, plot: &Plot, mouse: Xy) -> Option<Hover> {
    let chart = &*scene.chart;
    let series = || chart.series.iter().zip(&scene.frame.series);
    let row = |s: &Series, y: f64| (s.color.resolve(), amount(y, &chart.unit), s.name.clone());

    if chart.functions() {
        // Snap to round x values so that the numbers can be read.
        let step = Ticks::nice(0., (plot.x.1 - plot.x.0) / 200., 1, (None, None)).step;
        let x = ((plot.x_at(mouse.0) / step).round() * step).clamp(plot.x.0, plot.x.1);
        let round = 10f64.powi(number::decimals(step) as i32);
        let x = (x * round).round() / round;
        let mut dots = Vec::new();
        let mut rows = Vec::new();
        for one in &chart.series {
            let y = one.formula.as_ref().map(|f| f.eval(x, &scene.params));
            if let Some(y) = y.filter(|y| y.is_finite()) {
                dots.push((y, one.color.resolve()));
                rows.push(row(one, y));
            }
        }
        let title = format!("x = {}", number::value(x));
        return Some(Hover { x, dots, tip: Tip { title, rows, at: mouse } });
    }

    if chart.has(Kind::Scatter) {
        let distance = |p: &Point| {
            let y = p.1.map_or(f32::INFINITY, |y| plot.y(y));
            (plot.x(p.0) - mouse.0).hypot(y - mouse.1)
        };
        let (one, point) = series()
            .flat_map(|(s, points)| points.iter().map(move |p| (s, p)))
            .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))?;
        if distance(point) > 28. * (plot.pad / 6.) {
            return None;
        }
        let y = point.1?;
        let axis = if chart.x_title.is_empty() { "x" } else { &chart.x_title };
        let title = match chart.cats {
            Some(_) => x_name(chart, point.0),
            None => format!("{axis}: {}", number::value(point.0)),
        };
        return Some(Hover {
            x: point.0,
            dots: vec![(y, one.color.resolve())],
            tip: Tip { title, rows: vec![row(one, y)], at: mouse },
        });
    }

    let near = |x: &f64| (plot.x(*x) - mouse.0).abs();
    let x = series()
        .flat_map(|(_, points)| points.iter().map(|p| p.0))
        .min_by(|a, b| near(a).total_cmp(&near(b)))?;
    let mut dots = Vec::new();
    let mut rows = Vec::new();
    let mut sum = 0.;
    for (one, points) in series() {
        let Some(y) = points.iter().find(|p| p.0 == x).and_then(|p| p.1) else {
            continue;
        };
        rows.push(row(one, y));
        match one.kind {
            Kind::Bar => {}
            Kind::Area if chart.stacked => {
                sum += y;
                dots.push((sum, one.color.resolve()));
            }
            _ => dots.push((y, one.color.resolve())),
        }
    }
    if rows.is_empty() {
        return None;
    }
    let title = x_name(chart, x);
    Some(Hover { x, dots, tip: Tip { title, rows, at: mouse } })
}

struct End {
    y: f64,
    label: ShapedLine,
    /// Width the label has at rest.
    room: f32,
    color: u32,
}

/// The last value of each line, if the lines end far enough apart to tell which is which.
fn end_labels(scene: &Scene, pen: &Pen) -> Vec<End> {
    let chart = &*scene.chart;
    if chart.functions() || chart.series.len() > 4 || chart.series.iter().any(|s| s.kind != Kind::Line) {
        return Vec::new();
    }
    let mut ends = Vec::new();
    let mut ys = Vec::new();
    for ((one, points), rest) in chart.series.iter().zip(&scene.frame.series).zip(&scene.rest.series) {
        if points.len() < 2 {
            return Vec::new();
        }
        let (Some(&(x, Some(end))), Some(&(_, Some(y)))) = (rest.last(), points.last()) else {
            continue;
        };
        if (x - scene.rest.x.1).abs() > 1e-9 {
            continue;
        }
        let shape = |y| value_label(y, end, chart, pen);
        ys.push(end);
        ends.push(End { y, label: shape(y), room: width(&shape(end)), color: one.color.resolve() });
    }
    let span = scene.rest.y.1 - scene.rest.y.0;
    let room = f64::from(16. / (height(chart) - 36.)) * span;
    ys.sort_by(f64::total_cmp);
    if ys.windows(2).any(|w| w[1] - w[0] < room) {
        return Vec::new();
    }
    ends
}

/// A value on its way to `rest`, with no more decimals than it will have there.
fn value_label(y: f64, rest: f64, chart: &Chart, pen: &Pen) -> ShapedLine {
    let factor = 10f64.powi(number::decimals(rest) as i32);
    let y = if y == rest { y } else { (y * factor).round() / factor };
    let text = amount(y, short_unit(chart));
    pen.shape(&text, 12., theme::text(), FontWeight::MEDIUM)
}

/// The parts of a line between its gaps, as positions on screen.
fn runs(points: &[Point], plot: &Plot) -> Vec<Vec<Xy>> {
    points
        .split(|p| p.1.is_none())
        .filter(|run| !run.is_empty())
        .map(|run| {
            run.iter()
                .map(|(x, y)| (plot.x(*x), plot.y(y.unwrap_or(0.))))
                .collect()
        })
        .collect()
}

fn areas(scene: &Scene, plot: &Plot, pen: &mut Pen) {
    let chart = &*scene.chart;
    let mut below: Vec<f64> = Vec::new();
    for (one, points) in chart.series.iter().zip(&scene.frame.series) {
        if one.kind != Kind::Area {
            continue;
        }
        let color = ink(one.color.resolve());
        if !chart.stacked {
            for run in runs(points, plot) {
                let mut shape = run.clone();
                shape.push((run[run.len() - 1].0, plot.zero()));
                shape.push((run[0].0, plot.zero()));
                pen.polygon(&shape, color.opacity(0.1));
            }
            continue;
        }
        let (mut upper, mut lower) = (Vec::new(), Vec::new());
        for (i, (x, y)) in points.iter().enumerate() {
            let slot = if chart.cats.is_some() { *x as usize } else { i };
            if slot >= below.len() {
                below.resize(slot + 1, 0.);
            }
            lower.push((plot.x(*x), plot.y(below[slot])));
            below[slot] += y.unwrap_or(0.);
            upper.push((plot.x(*x), plot.y(below[slot])));
        }
        let mut shape = upper.clone();
        shape.extend(lower.into_iter().rev());
        pen.polygon(&shape, color.opacity(0.18));
        pen.line(&upper, 2. * pen.s, color);
    }
}

fn lines(scene: &Scene, plot: &Plot, pen: &mut Pen) {
    let chart = &*scene.chart;
    for (one, points) in chart.series.iter().zip(&scene.frame.series) {
        let line = one.kind == Kind::Line || (one.kind == Kind::Area && !chart.stacked);
        if !line && one.formula.is_none() {
            continue;
        }
        let color = ink(one.color.resolve());
        for run in runs(points, plot) {
            if run.len() == 1 {
                // A single value between two gaps would otherwise be invisible.
                pen.dot(run[0], 3. * pen.s, 0., color);
            } else {
                pen.line(&run, 2. * pen.s, color);
            }
        }
    }
}

fn dots(scene: &Scene, plot: &Plot, pen: &mut Pen) {
    let total: usize = scene.frame.series.iter().map(Vec::len).sum();
    let (radius, ring) = match total {
        0..=200 => (4.5, 1.5),
        201..=1000 => (3.5, 1.),
        _ => (2.5, 0.),
    };
    for (one, points) in scene.chart.series.iter().zip(&scene.frame.series) {
        if one.kind != Kind::Scatter || one.formula.is_some() {
            continue;
        }
        let color = ink(one.color.resolve()).opacity(0.9);
        for (x, y) in points {
            if let Some(y) = y {
                let at = (plot.x(*x), plot.y(*y));
                pen.dot(at, radius * pen.s, ring * pen.s, color);
            }
        }
    }
}

/// Position and size of every bar across the category axis, relative to the middle of its band.
fn bar_slot(slot: usize, slots: usize, band: f32, pen: &Pen) -> (f32, f32) {
    let s = pen.s;
    let n = slots as f32;
    let gap = if band / n > 6. * s { pen.whole(GAP * s) } else { 0. };
    let thick = pen.whole(((band * 0.72 - gap * (n - 1.)) / n).min(BAR * s));
    let total = thick * n + gap * (n - 1.);
    (slot as f32 * (thick + gap) - total / 2., thick)
}

/// One bar from `base` to `tip` along the value axis.
struct Piece {
    cat: f64,
    slot: usize,
    base: f64,
    tip: f64,
    /// At the free end of a stack.
    last: bool,
    color: Hsla,
}

fn pieces(scene: &Scene) -> Vec<Piece> {
    let chart = &*scene.chart;
    let mut out = Vec::new();
    let count = chart.cats.as_ref().map_or(0, Vec::len);
    let mut sums = vec![(0f64, 0f64); count];
    let bars = chart
        .series
        .iter()
        .zip(&scene.frame.series)
        .filter(|(s, _)| s.kind == Kind::Bar);
    for (slot, (one, points)) in bars.enumerate() {
        let color = ink(one.color.resolve());
        for (cat, y) in points {
            let (Some(y), Some(sum)) = (*y, sums.get_mut(*cat as usize)) else {
                continue;
            };
            let base = if !chart.stacked {
                0.
            } else if y < 0. {
                sum.0 += y;
                sum.0 - y
            } else {
                sum.1 += y;
                sum.1 - y
            };
            out.push(Piece {
                cat: *cat,
                slot: if chart.stacked { 0 } else { slot },
                base,
                tip: base + y,
                last: true,
                color,
            });
        }
    }
    if chart.stacked {
        for piece in &mut out {
            let (low, high) = sums[piece.cat as usize];
            piece.last = piece.tip == if piece.tip < piece.base { low } else { high };
        }
    }
    out
}

fn columns(scene: &Scene, plot: &Plot, band: f32, pen: &mut Pen) {
    let s = pen.s;
    let slots = slots(&scene.chart);
    for piece in pieces(scene) {
        let (offset, thick) = bar_slot(piece.slot, slots, band, pen);
        let (base, tip) = (plot.y(piece.base), plot.y(piece.tip));
        let (mut top, mut size) = (base.min(tip), (base - tip).abs());
        if size < 0.5 {
            continue;
        }
        let up = tip < base;
        // The gap goes to the side of the baseline, where the next piece touches.
        if piece.base != 0. && size > 2. * GAP * s {
            size -= GAP * s;
            if !up {
                top += GAP * s;
            }
        }
        let r = if piece.last { (4. * s).min(thick / 2.).min(size) } else { 0. };
        let radii = if up { [r, r, 0., 0.] } else { [0., 0., r, r] };
        pen.rounded((plot.x(piece.cat) + offset, top), (thick, size), radii, piece.color);
    }
}

fn cap_labels(scene: &Scene, plot: &Plot, band: f32, pen: &mut Pen) {
    let labels: Vec<(f64, f64, ShapedLine)> = scene.frame.series[0]
        .iter()
        .zip(&scene.rest.series[0])
        .filter_map(|((x, y), rest)| {
            let y = (*y)?;
            Some((*x, y, value_label(y, rest.1?, &scene.chart, pen)))
        })
        .collect();
    if labels.iter().any(|l| width(&l.2) > band - 4. * pen.s) {
        return;
    }
    for (x, y, label) in &labels {
        let side = if *y < 0. { 10. } else { -11. };
        pen.text(label, plot.x(*x) - width(label) / 2., plot.y(*y) + side * pen.s);
    }
}

/// "Ziel" gets its value, "Ziel 50 €" already has it.
fn marker_text(label: &str, value: &str) -> String {
    let plain = |text: &str| text.replace(['\u{a0}', '\u{202f}'], " ");
    if plain(label).contains(&plain(value)) {
        label.to_owned()
    } else {
        format!("{label} {value}").trim().to_owned()
    }
}

/// Draws a reference line and returns its label, which goes on top of the data.
fn reference(
    marker: &super::spec::Marker,
    chart: &Chart,
    plot: &Plot,
    pen: &mut Pen,
) -> Option<(ShapedLine, f32, f32)> {
    let s = pen.s;
    let text = |value: String| marker_text(&marker.label, &value);
    let shape = |text: &str| pen.shape(text, 12., theme::muted(), FontWeight::MEDIUM);
    match marker.at {
        At::Y(v) if (plot.y.0..=plot.y.1).contains(&v) => {
            let label = shape(&text(amount(v, short_unit(chart))));
            let y = plot.y(v);
            pen.dashed((plot.left, y), (plot.right(), y), theme::muted());
            let above = if y - plot.top > 18. * s { -11. } else { 11. };
            let x = plot.right() - width(&label) - 4. * s;
            Some((label, x, y + above * s))
        }
        At::X(v) if (plot.x.0..=plot.x.1).contains(&v) => {
            let name = if marker.label.is_empty() { x_name(chart, v) } else { marker.label.clone() };
            let label = shape(&name);
            let x = plot.x(v);
            pen.dashed((x, plot.top), (x, plot.bottom()), theme::muted());
            let fits = x + 8. * s + width(&label) <= plot.right();
            let at = if fits { x + 8. * s } else { x - 8. * s - width(&label) };
            Some((label, at, plot.top + 8. * s))
        }
        _ => None,
    }
}

fn horizontal(scene: &Scene, w: f32, h: f32, mouse: Option<Xy>, pen: &mut Pen) -> Option<Tip> {
    let s = pen.s;
    let chart = &*scene.chart;
    let cats = chart.cats.as_deref()?;
    let frame = &scene.frame;
    let bare = chart.labelled();
    let unit = short_unit(chart);

    let name = |text: &str| pen.shape(text, 13., theme::text(), FontWeight::NORMAL);
    let names: Vec<ShapedLine> = cats.iter().map(|c| pen.fit(c, w * 0.38, name)).collect();
    let left = names.iter().map(width).fold(0., f32::max) + 12. * s;
    let rest = scene.rest.series[0].iter().map(|p| p.1.unwrap_or(0.));
    let values: Vec<ShapedLine> = match bare {
        true => frame.series[0]
            .iter()
            .zip(rest.clone())
            .map(|(p, rest)| value_label(p.1.unwrap_or(0.), rest, chart, pen))
            .collect(),
        false => Vec::new(),
    };
    let ticks: Vec<(f64, ShapedLine)> = scene
        .ticks
        .values()
        .into_iter()
        .map(|v| (v, pen.small(&with_unit(scene.ticks.label(v), unit))))
        .collect();
    let widest = rest.map(|y| width(&value_label(y, y, chart, pen))).fold(0., f32::max);
    let last = ticks.last().map_or(0., |t| width(&t.1) / 2.);
    let right = if bare { widest + 10. * s } else { last };
    // Labels of negative bars need the same room on the other side.
    let near = if bare && frame.y.0 < 0. { widest + 10. * s } else { 0. };
    let plot_left = left + near;
    let plot_w = w - plot_left - right;
    let plot_h = if bare { h - 4. * s } else { h - 28. * s };
    if plot_w < 20. * s || plot_h < 10. * s {
        return None;
    }
    let (lo, hi) = frame.y;
    let x = |v: f64| plot_left + ((v - lo) / (hi - lo)).clamp(-1., 2.) as f32 * plot_w;
    let band = plot_h / cats.len() as f32;
    let middle = |cat: f64| band * (cat as f32 + 0.5);
    let hair = pen.hair();

    let hovered = mouse.filter(|m| m.1 >= 0. && m.1 < plot_h).map(|m| (m.1 / band) as usize);
    if let Some(row) = hovered.filter(|r| *r < cats.len()) {
        let y = band * row as f32;
        pen.rounded((0., y), (w, band), [4. * s; 4], theme::subtle());
    }
    if !bare {
        let every = (ticks.iter().map(|t| width(&t.1)).fold(0., f32::max) + 14. * s)
            / (plot_w / (ticks.len().max(2) - 1) as f32);
        for (i, (v, label)) in ticks.iter().enumerate() {
            pen.rect(x(*v) - hair / 2., 0., hair, plot_h, theme::border());
            if i % every.ceil().max(1.) as usize == 0 {
                pen.text(label, x(*v) - width(label) / 2., plot_h + 16. * s);
            }
        }
    }
    let every = (15. * s / band).ceil().max(1.) as usize;
    for (i, name) in names.iter().enumerate().step_by(every) {
        pen.text(name, left - 12. * s - width(name), middle(i as f64));
    }
    let slots = slots(chart);
    for piece in pieces(scene) {
        let (offset, thick) = bar_slot(piece.slot, slots, band, pen);
        let (base, tip) = (x(piece.base), x(piece.tip));
        let (mut start, mut size) = (base.min(tip), (base - tip).abs());
        if size < 0.5 {
            continue;
        }
        let forward = tip > base;
        if piece.base != 0. && size > 2. * GAP * s {
            size -= GAP * s;
            if forward {
                start += GAP * s;
            }
        }
        let r = if piece.last { (4. * s).min(thick / 2.).min(size) } else { 0. };
        let radii = if forward { [0., r, r, 0.] } else { [r, 0., 0., r] };
        pen.rounded((start, middle(piece.cat) + offset), (size, thick), radii, piece.color);
    }
    if (lo..=hi).contains(&0.) {
        pen.rect(x(0.) - hair / 2., 0., hair, plot_h, baseline_ink());
    }
    for ((cat, y), label) in frame.series[0].iter().zip(&values) {
        let Some(y) = y else { continue };
        let at = if *y < 0. { x(*y) - 8. * s - width(label) } else { x(*y) + 8. * s };
        pen.text(label, at, middle(*cat));
    }
    for marker in &chart.markers {
        if let At::Y(v) = marker.at
            && (lo..=hi).contains(&v)
        {
            pen.dashed((x(v), 0.), (x(v), plot_h), theme::muted());
            let text = marker_text(&marker.label, &amount(v, unit));
            let label = pen.shape(&text, 12., theme::muted(), FontWeight::MEDIUM);
            let fits = x(v) + 8. * s + width(&label) <= w;
            let at = if fits { x(v) + 6. * s } else { x(v) - 6. * s - width(&label) };
            let back = theme::surface().opacity(0.85);
            pen.rounded((at - 3. * s, 0.), (width(&label) + 6. * s, 16. * s), [3. * s; 4], back);
            pen.text(&label, at, 8. * s);
        }
    }

    let row = hovered?;
    let rows: Vec<_> = chart
        .series
        .iter()
        .zip(&frame.series)
        .filter_map(|(one, points)| {
            let y = points.iter().find(|p| p.0 as usize == row)?.1?;
            Some((one.color.resolve(), amount(y, &chart.unit), one.name.clone()))
        })
        .collect();
    let title = cats.get(row)?.clone();
    (!rows.is_empty()).then_some(Tip { title, rows, at: mouse? })
}

/// Start and end of every slice in turns, clockwise from the top.
fn slices(scene: &Scene) -> Vec<(f64, f64)> {
    let values: Vec<f64> = scene.frame.series[0].iter().map(|p| p.1.unwrap_or(0.)).collect();
    let sum: f64 = values.iter().sum();
    // While the circle first opens, the slices are measured against their sum at rest.
    let whole: f64 = scene.chart.series[0].points.iter().filter_map(|p| p.1).sum();
    let total = if scene.opening { whole.max(sum) } else { sum }.max(f64::MIN_POSITIVE);
    let mut at = 0.;
    values
        .iter()
        .map(|v| {
            let start = at;
            at += v / total;
            (start, at)
        })
        .collect()
}

fn pie(scene: &Scene, size: f32, mouse: Option<Xy>, pen: &mut Pen) -> Option<Tip> {
    let s = pen.s;
    let chart = &*scene.chart;
    let center = size / 2.;
    let outer = center - 4. * s;
    let inner = if chart.kind == Kind::Donut { outer * 0.64 } else { 0. };
    let on = |turn: f64, r: f32| -> Xy {
        let angle = (turn * std::f64::consts::TAU) as f32;
        (center + r * angle.sin(), center - r * angle.cos())
    };
    let slices = slices(scene);
    let hovered = mouse.and_then(|(x, y)| {
        let (dx, dy) = (x - center, y - center);
        let r = dx.hypot(dy);
        let turn = f64::from(dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.);
        (r <= outer + 3. * s && r >= inner)
            .then(|| slices.iter().position(|(a, b)| (*a..*b).contains(&turn)))?
    });
    for (i, (start, end)) in slices.iter().enumerate() {
        let steps = ((end - start) * 180.).ceil().max(1.) as usize;
        let turn = |k: usize| start + (end - start) * k as f64 / steps as f64;
        let r = if hovered == Some(i) { outer + 3. * s } else { outer };
        let mut shape: Vec<Xy> = (0..=steps).map(|k| on(turn(k), r)).collect();
        if inner > 0. {
            shape.extend((0..=steps).rev().map(|k| on(turn(k), inner)));
        } else {
            shape.push((center, center));
        }
        let color = chart.slices.get(i).map_or(theme::GRAY, |c| c.resolve());
        pen.polygon(&shape, ink(color));
    }
    if slices.iter().filter(|(a, b)| b > a).count() > 1 {
        for (start, _) in &slices {
            pen.line(&[on(*start, inner), on(*start, outer + 4. * s)], 2. * s, theme::surface());
        }
    }
    let values = &chart.series[0].points;
    if inner > 0. {
        // The hole has room for what a tooltip would say.
        let (value, caption) = match hovered {
            Some(i) => (values.get(i)?.1?, chart.cats.as_ref()?.get(i)?.as_str()),
            None if chart.unit == "%" => return None,
            None => (values.iter().filter_map(|p| p.1).sum(), "Gesamt"),
        };
        let text = amount(value, short_unit(chart));
        let big = |t: &str| pen.shape(t, 22., theme::text(), FontWeight::SEMIBOLD);
        let value = pen.fit(&text, inner * 1.7, big);
        let caption = pen.fit(caption, inner * 1.5, |t| pen.small(t));
        pen.text(&value, center - width(&value) / 2., center - 8. * s);
        pen.text(&caption, center - width(&caption) / 2., center + 14. * s);
        return None;
    }
    let i = hovered?;
    let value = values.get(i)?.1?;
    let color = chart.slices.get(i).map_or(theme::GRAY, |c| c.resolve());
    Some(Tip {
        title: chart.cats.as_ref()?.get(i)?.clone(),
        rows: vec![(color, amount(value, &chart.unit), share(chart, value))],
        at: mouse?,
    })
}

/// "23,4 %" of the whole pie, or nothing if the values are percentages already.
pub fn share(chart: &Chart, value: f64) -> String {
    let sum: f64 = chart.series[0].points.iter().filter_map(|p| p.1).sum();
    if chart.unit == "%" || sum <= 0. {
        return String::new();
    }
    with_unit(number::fixed(value / sum * 100., 1), "%")
}

fn tooltip(tip: &Tip, w: f32, h: f32, pen: &mut Pen) {
    let s = pen.s;
    let shown = 12;
    let title = pen.fit(&tip.title, 280. * s, |t| pen.small(t));
    let rows: Vec<(u32, ShapedLine, ShapedLine)> = tip
        .rows
        .iter()
        .take(shown)
        .map(|(color, value, name)| {
            let value = pen.shape(value, 13., theme::text(), FontWeight::SEMIBOLD);
            let name = pen.fit(name, 180. * s, |t| {
                pen.shape(t, 13., theme::muted(), FontWeight::NORMAL)
            });
            (*color, value, name)
        })
        .collect();
    let values = rows.iter().map(|r| width(&r.1)).fold(0., f32::max);
    let names = rows.iter().map(|r| width(&r.2)).fold(0., f32::max);
    let (pad, key, line) = (12. * s, 20. * s, 20. * s);
    let inner = (key + values + if names > 0. { 10. * s + names } else { 0. }).max(width(&title));
    let head = if tip.title.is_empty() { 0. } else { 20. * s };
    let (cw, ch) = (inner + 2. * pad, head + line * rows.len() as f32 + 18. * s);
    let mut x = tip.at.0 + 14. * s;
    if x + cw > w {
        x = tip.at.0 - 14. * s - cw;
    }
    // Narrow charts have room on neither side.
    let x = x.clamp(0., (w - cw).max(0.));
    let y = (tip.at.1 - ch / 2.).clamp(0., (h - ch).max(0.));
    pen.card(x, y, cw, ch);
    if head > 0. {
        pen.text(&title, x + pad, y + 9. * s + line / 2.);
    }
    for (i, (color, value, name)) in rows.iter().enumerate() {
        let cy = y + 9. * s + head + line * (i as f32 + 0.5);
        pen.rounded((x + pad, cy - 1.5 * s), (12. * s, 3. * s), [1.5 * s; 4], ink(*color));
        // Values right-aligned, so that the digits line up.
        pen.text(value, x + pad + key + values - width(value), cy);
        pen.text(name, x + pad + key + values + 10. * s, cy);
    }
}

#[cfg(test)]
mod marker_tests {
    #[test]
    fn a_value_is_not_repeated() {
        let text = super::marker_text;
        assert_eq!(text("Ziel", "50\u{a0}€"), "Ziel 50\u{a0}€");
        assert_eq!(text("Ziel 50 €", "50\u{a0}€"), "Ziel 50 €");
        assert_eq!(text("", "50"), "50");
    }
}

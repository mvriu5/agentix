//! What a chart shows at one moment: its values and axis ranges as plain numbers.
//! Animating means mixing two of them.

use super::spec::{At, Chart, Kind, Point};
use crate::{expr::Expr, number::Ticks};

/// Samples of a formula before curved parts get more.
const SAMPLES: usize = 300;
const MAX_SAMPLES: usize = 8000;

#[derive(Clone, Debug)]
pub struct Frame {
    pub x: (f64, f64),
    pub y: (f64, f64),
    /// Parallel to the series of the chart.
    pub series: Vec<Vec<Point>>,
}

impl Frame {
    /// The chart at rest. `keep` is a value range that should stay visible, so that the axis
    /// holds still while a slider moves the curve.
    pub fn of(chart: &Chart, params: &[f64], keep: Option<(f64, f64)>) -> (Self, Ticks) {
        let series: Vec<Vec<Point>> = chart
            .series
            .iter()
            .map(|s| match &s.formula {
                Some(formula) => sample(formula, params, chart.domain),
                None => s.points.clone(),
            })
            .collect();
        let mut range = value_range(chart, &series);
        if let Some(keep) = keep
            && range.1 - range.0 > (keep.1 - keep.0) * 0.2
        {
            range = (range.0.min(keep.0), range.1.max(keep.1));
        }
        let count = if chart.horizontal {
            6
        } else {
            (chart.height.unwrap_or(320.) / 60.).clamp(2., 7.) as usize
        };
        let ticks = Ticks::nice(range.0, range.1, count, (chart.y_min, chart.y_max));
        let frame = Self {
            x: x_range(chart, &series),
            // Without an axis there is no need to end at a round value.
            y: if chart.labelled() && range.0 < range.1 { range } else { (ticks.min, ticks.max) },
            series,
        };
        (frame, ticks)
    }

    /// Where this chart starts growing from if there is nothing to start from.
    fn baseline(&self) -> f64 {
        0f64.clamp(self.y.0, self.y.1)
    }

    /// The old picture in the shape of the new one: every point begins where the same
    /// category or x was, new ones begin at the baseline.
    pub fn start(&self, chart: &Chart, old: Option<(&Chart, &Frame)>) -> Self {
        let old = old.filter(|(before, _)| {
            before.kind == chart.kind && before.horizontal == chart.horizontal
        });
        let Some((before, shown)) = old else {
            let base = self.baseline();
            let mut start = self.clone();
            for point in start.series.iter_mut().flatten() {
                point.1 = point.1.map(|_| base);
            }
            return start;
        };
        let base = 0f64.clamp(shown.y.0, shown.y.1);
        let series = chart
            .series
            .iter()
            .zip(&self.series)
            .enumerate()
            .map(|(i, (series, points))| {
                let same_name = before.series.iter().position(|s| s.name == series.name);
                // A renamed series is still the same one if it kept its place.
                let index = same_name.or_else(|| {
                    let taken = |s: &super::spec::Series| chart.series.iter().any(|n| n.name == s.name);
                    before.series.get(i).filter(|s| !taken(s)).map(|_| i)
                });
                let from = index.and_then(|i| shown.series.get(i));
                let line = matches!(series.kind, Kind::Line | Kind::Area);
                let mut last = None;
                points
                    .iter()
                    .map(|(x, y)| {
                        let start = from.and_then(|from| match (&chart.cats, &before.cats) {
                            (Some(now), Some(then)) => {
                                let name = now.get(*x as usize)?;
                                let at = if then.get(*x as usize) == Some(name) {
                                    *x
                                } else {
                                    then.iter().position(|n| n == name)? as f64
                                };
                                from.iter().find(|p| p.0 == at)?.1
                            }
                            (None, None) => value_at(from, *x),
                            _ => None,
                        });
                        // A line grows on from its old end instead of dropping to zero.
                        let start = start.or(last);
                        last = start.filter(|_| line);
                        (*x, y.map(|_| start.unwrap_or(base)))
                    })
                    .collect()
            })
            .collect();
        Self {
            x: if chart.cats.is_none() && before.cats.is_none() { shown.x } else { self.x },
            y: shown.y,
            series,
        }
    }

    pub fn mix(from: &Self, to: &Self, t: f64) -> Self {
        let mix = |a: f64, b: f64| a + (b - a) * t;
        Self {
            x: (mix(from.x.0, to.x.0), mix(from.x.1, to.x.1)),
            y: (mix(from.y.0, to.y.0), mix(from.y.1, to.y.1)),
            series: to
                .series
                .iter()
                .zip(&from.series)
                .map(|(to, from)| {
                    to.iter()
                        .zip(from)
                        .map(|(b, a)| (b.0, b.1.map(|b| mix(a.1.unwrap_or(b), b))))
                        .collect()
                })
                .collect(),
        }
    }
}

/// Reads a polyline between its points.
fn value_at(points: &[Point], x: f64) -> Option<f64> {
    let next = points.partition_point(|p| p.0 < x);
    let b = points.get(next).or(points.last())?;
    let a = points.get(next.saturating_sub(1)).unwrap_or(b);
    let (y0, y1) = (a.1.or(b.1)?, b.1.or(a.1)?);
    if b.0 <= a.0 {
        return Some(y1);
    }
    Some(y0 + (y1 - y0) * ((x - a.0) / (b.0 - a.0)).clamp(0., 1.))
}

/// Lowest and highest sum per category, positive and negative values stacked apart.
fn stacked_range(chart: &Chart, series: &[Vec<Point>], kind: Kind) -> (f64, f64) {
    let count = chart.cats.as_ref().map_or(0, Vec::len);
    let mut sums = vec![(0f64, 0f64); count.max(1)];
    for (_, points) in chart.series.iter().zip(series).filter(|(s, _)| s.kind == kind) {
        for (i, (x, y)) in points.iter().enumerate() {
            let slot = if count > 0 { *x as usize } else { i };
            if slot >= sums.len() {
                sums.resize(slot + 1, (0., 0.));
            }
            let y = y.unwrap_or(0.);
            if y < 0. {
                sums[slot].0 += y;
            } else {
                sums[slot].1 += y;
            }
        }
    }
    sums.iter().fold((0., 0.), |r, s| (r.0.min(s.0), r.1.max(s.1)))
}

fn value_range(chart: &Chart, series: &[Vec<Point>]) -> (f64, f64) {
    let mut range = (f64::INFINITY, f64::NEG_INFINITY);
    let mut add = |lo: f64, hi: f64| range = (range.0.min(lo), range.1.max(hi));
    for kind in [Kind::Bar, Kind::Area] {
        if chart.stacked && chart.has(kind) {
            let (lo, hi) = stacked_range(chart, series, kind);
            add(lo, hi);
        }
    }
    for (one, points) in chart.series.iter().zip(series) {
        if chart.stacked && matches!(one.kind, Kind::Bar | Kind::Area) {
            continue;
        }
        if one.formula.is_some() {
            let (lo, hi) = function_range(points);
            add(lo, hi);
        } else {
            for y in points.iter().filter_map(|p| p.1) {
                add(y, y);
            }
        }
    }
    for marker in &chart.markers {
        if let At::Y(y) = marker.at {
            add(y, y);
        }
    }
    let (mut lo, mut hi) = range;
    // The length of a bar and the size of an area only mean something from zero.
    let filled = chart.series.iter().any(|s| matches!(s.kind, Kind::Bar | Kind::Area));
    let lines = !filled && chart.has(Kind::Line);
    if filled || (lines && lo > 0. && lo < hi * 0.5) {
        lo = lo.min(0.);
    }
    if filled || (lines && hi < 0. && hi > lo * 0.5) {
        hi = hi.max(0.);
    }
    (lo, hi)
}

fn x_range(chart: &Chart, series: &[Vec<Point>]) -> (f64, f64) {
    if let Some(cats) = &chart.cats {
        return (0., cats.len().saturating_sub(1) as f64);
    }
    if chart.functions() {
        return chart.domain;
    }
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let markers = chart.markers.iter().filter_map(|m| match m.at {
        At::X(x) => Some(x),
        At::Y(_) => None,
    });
    for x in series.iter().flatten().map(|p| p.0).chain(markers) {
        (lo, hi) = (lo.min(x), hi.max(x));
    }
    if chart.has(Kind::Scatter) || lo >= hi {
        // Dots should not sit on the frame.
        let ticks = Ticks::nice(lo, hi, 8, (None, None));
        return (ticks.min, ticks.max);
    }
    (lo, hi)
}

/// The range worth showing. Next to a pole the values explode, and showing all of them
/// would flatten everything else.
fn function_range(points: &[Point]) -> (f64, f64) {
    let all = points.iter().filter_map(|p| p.1);
    let (lo, hi) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |r, y| (r.0.min(y), r.1.max(y)));
    if lo > hi {
        return (0., 1.);
    }
    // Curved parts have more points, which must not make them count more.
    let step = (points[points.len() - 1].0 - points[0].0) / SAMPLES as f64 * 0.99;
    let mut next = f64::NEG_INFINITY;
    let mut values = Vec::with_capacity(SAMPLES + 1);
    for (x, y) in points {
        if let Some(y) = y
            && *x >= next
        {
            values.push(*y);
            next = x + step;
        }
    }
    values.sort_by(f64::total_cmp);
    let at = |share: f64| values[((values.len() - 1) as f64 * share) as usize];
    // A gap between two values is a pole or the end of the domain.
    let broken = points.windows(3).any(|w| w[1].1.is_none() && (w[0].1.is_some() || w[2].1.is_some()));
    let (low, high) = (at(0.05), at(0.95));
    if broken && hi - lo > 6. * (high - low) {
        let pad = (high - low) * 0.25;
        return ((low - pad).max(lo), (high + pad).min(hi));
    }
    (lo, hi)
}

fn sample(formula: &Expr, params: &[f64], (from, to): (f64, f64)) -> Vec<Point> {
    let f = |x: f64| Some(formula.eval(x, params)).filter(|y| y.is_finite());
    let step = (to - from) / SAMPLES as f64;
    let base: Vec<Point> = (0..=SAMPLES)
        .map(|i| {
            let x = if i == SAMPLES { to } else { from + step * i as f64 };
            (x, f(x))
        })
        .collect();
    let mut sizes: Vec<f64> = base.iter().filter_map(|p| p.1).collect();
    if sizes.is_empty() {
        return base;
    }
    sizes.sort_by(f64::total_cmp);
    let at = |share: f64| sizes[((sizes.len() - 1) as f64 * share) as usize];
    let height = (at(0.95) - at(0.05)).max((at(1.) - at(0.)) * 1e-6).max(1e-300);

    let mut out = vec![base[0]];
    for pair in base.windows(2) {
        refine(&f, pair[0], pair[1], height, 6, &mut out);
    }
    // Two neighbours this close cannot be this far apart unless the curve jumps.
    let close = step / 32.;
    let mut split = Vec::with_capacity(out.len() + 8);
    for (i, point) in out.iter().enumerate() {
        if i > 0
            && let (a, Some(ya), Some(yb)) = (out[i - 1], out[i - 1].1, point.1)
            && point.0 - a.0 < close
            && (yb - ya).abs() > height * 0.25
        {
            split.push(((a.0 + point.0) / 2., None));
        }
        split.push(*point);
    }
    split
}

/// Adds points between `a` and `b` where a straight line would be visibly wrong, then `b`.
fn refine(
    f: &impl Fn(f64) -> Option<f64>,
    a: Point,
    b: Point,
    height: f64,
    depth: u32,
    out: &mut Vec<Point>,
) {
    let x = (a.0 + b.0) / 2.;
    let middle = (x, f(x));
    let straight = match (a.1, middle.1, b.1) {
        (Some(a), Some(m), Some(b)) => (m - (a + b) / 2.).abs() < height * 0.002,
        (None, None, None) => true,
        // Find the edge of the domain exactly.
        _ => false,
    };
    if depth == 0 || straight || out.len() > MAX_SAMPLES {
        out.push(b);
        return;
    }
    refine(f, a, middle, height, depth - 1, out);
    refine(f, middle, b, height, depth - 1, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chart(source: &str) -> Chart {
        Chart::parse(&serde_json::from_str(source).unwrap(), source).unwrap()
    }

    fn frame(source: &str) -> Frame {
        Frame::of(&chart(source), &[], None).0
    }

    #[test]
    fn bars_start_at_zero_and_lines_only_if_close() {
        let y = |kind, data| frame(&format!(r#"{{"kind":"{kind}","series":[{{"data":{data}}}]}}"#)).y;
        assert_eq!(y("bar", "[90,97]").0, 0.);
        assert!(y("line", "[90,97]").0 >= 85.);
        assert_eq!(y("line", "[10,97]").0, 0.);
        assert!(y("bar", "[-5,-9]").1 == 0.);
    }

    #[test]
    fn stacks_add_up() {
        let frame = frame(r#"{"kind":"bar","stacked":true,"series":[{"data":[40,-10]},{"data":[50,-15]}]}"#);
        assert!(frame.y.1 >= 90. && frame.y.0 <= -25.);
    }

    #[test]
    fn poles_become_gaps_and_do_not_flatten_the_curve() {
        for formula in ["1/x", "tan(x)", "1/(x-0.123)"] {
            let frame = frame(&format!(r#"{{"domain":[-10,10],"series":[{{"formula":"{formula}"}}]}}"#));
            assert!(frame.series[0].iter().any(|p| p.1.is_none()), "{formula}");
            assert!(frame.y.1 < 30., "{formula} {:?}", frame.y);
        }
        for formula in ["x^3", "sin(5*x)", "exp(x)", "abs(x)", "20*tanh(9*x)"] {
            let frame = frame(&format!(r#"{{"domain":[-10,10],"series":[{{"formula":"{formula}"}}]}}"#));
            assert!(frame.series[0].iter().all(|p| p.1.is_some()), "{formula}");
        }
        assert!(frame(r#"{"domain":[-10,10],"series":[{"formula":"exp(x)"}]}"#).y.1 > 22_000.);
    }

    #[test]
    fn animation_starts_from_the_same_category() {
        let old = chart(r#"{"kind":"bar","x":["A","B"],"series":[{"name":"s","data":[1,2]}]}"#);
        let new = chart(r#"{"kind":"bar","x":["B","C"],"series":[{"name":"s","data":[5,6]}]}"#);
        let (from, _) = Frame::of(&old, &[], None);
        let (to, _) = Frame::of(&new, &[], None);
        let start = to.start(&new, Some((&old, &from)));
        assert_eq!(start.series[0], [(0., Some(2.)), (1., Some(0.))]);
        let half = Frame::mix(&start, &to, 0.5);
        assert_eq!(half.series[0], [(0., Some(3.5)), (1., Some(3.))]);
        assert_eq!(Frame::mix(&start, &to, 1.).y, to.y);
    }
}

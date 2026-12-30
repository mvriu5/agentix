//! Reads the chart JSON of `guide.md`. Agents make mistakes, so everything that can be
//! guessed is guessed, and only a chart without any data is an error.

use crate::{
    expr::Expr,
    number::{self, lenient},
    theme,
};
use serde_json::Value;

const MAX_SERIES: usize = 40;
const MAX_POINTS: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Line,
    Area,
    Bar,
    Scatter,
    Pie,
    Donut,
}

impl Kind {
    fn parse(value: &Value) -> Option<Self> {
        Some(match value.as_str()?.trim().to_lowercase().as_str() {
            "line" | "spline" => Kind::Line,
            "area" => Kind::Area,
            "bar" | "column" | "histogram" => Kind::Bar,
            "scatter" | "point" | "points" => Kind::Scatter,
            "pie" => Kind::Pie,
            "donut" | "doughnut" => Kind::Donut,
            _ => return None,
        })
    }

    pub fn round(self) -> bool {
        matches!(self, Kind::Pie | Kind::Donut)
    }
}

pub type Point = (f64, Option<f64>);

#[derive(Debug)]
pub struct Series {
    pub name: String,
    pub kind: Kind,
    pub color: ChartColor,
    /// With categories, x is their index.
    pub points: Vec<Point>,
    pub formula: Option<Expr>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChartColor {
    Automatic,
    Palette(usize),
    Fixed(u32),
}

impl ChartColor {
    pub fn resolve(self) -> u32 {
        match self {
            Self::Palette(index) => theme::series_color(index),
            Self::Fixed(color) => color,
            Self::Automatic => theme::GRAY,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum At {
    X(f64),
    Y(f64),
}

#[derive(Debug)]
pub struct Marker {
    pub at: At,
    pub label: String,
}

#[derive(Debug)]
pub struct Param {
    pub name: String,
    pub label: String,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

#[derive(Debug)]
pub struct Chart {
    pub kind: Kind,
    /// Names along the category axis, or None for a numeric x axis.
    pub cats: Option<Vec<String>>,
    /// Pie palette indices. The combined "other" slice is always grey.
    pub slices: Vec<ChartColor>,
    pub series: Vec<Series>,
    pub unit: String,
    pub stacked: bool,
    pub horizontal: bool,
    pub y_min: Option<f64>,
    pub y_max: Option<f64>,
    pub x_title: String,
    pub y_title: String,
    pub height: Option<f32>,
    pub markers: Vec<Marker>,
    pub domain: (f64, f64),
    pub params: Vec<Param>,
}

impl Chart {
    /// `source` is the text `json` came from; it still knows the order of the keys.
    pub fn parse(json: &Value, source: &str) -> Result<Self, String> {
        let root = json.as_object().ok_or("Das Diagramm ist nicht lesbar.")?;
        let get = |names: &[&str]| names.iter().find_map(|n| root.get(*n)).unwrap_or(&Value::Null);
        let text = |names: &[&str]| label(get(names));

        let kind_name = get(&["kind", "type"]);
        let kind = Kind::parse(kind_name).unwrap_or(Kind::Line);
        let params = params(get(&["params"]), source);

        let raw = raw_series(root);
        let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
        let xs = get(&["x", "labels", "categories"]).as_array();
        let mut problem = None;
        let mut functions = false;
        let mut series = Vec::new();
        // Categories that only appear inside the data: {"x":"Jan","y":3}.
        let mut inner = Vec::<String>::new();
        let mut paired = false;
        for (i, raw) in raw.iter().take(MAX_SERIES).enumerate() {
            let field = |names: &[&str]| names.iter().find_map(|n| raw.get(*n)).unwrap_or(&Value::Null);
            let own = Kind::parse(field(&["kind", "type"])).filter(|k| !k.round());
            let mut one = Series {
                name: label(field(&["name", "label"])),
                kind: own.filter(|_| !kind.round()).unwrap_or(kind),
                color: field(&["color"])
                    .as_str()
                    .and_then(theme::named)
                    .map_or(ChartColor::Automatic, ChartColor::Fixed),
                points: Vec::new(),
                formula: None,
            };
            if one.name.is_empty() && raw.get("formula").is_none() {
                one.name = format!("Reihe {}", i + 1);
            }
            if let Some(formula) = field(&["formula", "fn", "expr"]).as_str() {
                functions = true;
                if one.name.is_empty() {
                    one.name = formula.to_owned();
                }
                match Expr::parse(formula, &names) {
                    Ok(expr) => one.formula = Some(expr),
                    Err(reason) => {
                        problem = Some(format!("Formel „{formula}“ nicht lesbar: {reason}."));
                        continue;
                    }
                }
            } else {
                let data = match raw {
                    Value::Array(_) => raw,
                    _ => field(&["data", "values", "y", "points"]),
                };
                for (i, item) in data.as_array().into_iter().flatten().take(MAX_POINTS).enumerate() {
                    let (x, y) = datum(item);
                    let x = match x {
                        Some(Value::String(name)) if lenient_label(name).is_none() => {
                            paired = true;
                            Some(position(&mut inner, name))
                        }
                        Some(x) => {
                            paired = true;
                            lenient(x)
                        }
                        None => Some(i as f64),
                    };
                    if let Some(x) = x {
                        one.points.push((x, y));
                    }
                }
            }
            series.push(one);
        }

        let bars = series.iter().any(|s| s.kind == Kind::Bar);
        let numeric_x = xs.is_some_and(|xs| !xs.is_empty() && xs.iter().all(Value::is_number));
        let cats = if functions || (paired && inner.is_empty() && !bars) {
            None
        } else if !inner.is_empty() {
            Some(inner)
        } else if paired {
            // Bars at numbers: the numbers become categories.
            Some(categorise(&mut series))
        } else if numeric_x && !bars && !kind.round() {
            let xs: Vec<f64> = xs.into_iter().flatten().filter_map(Value::as_f64).collect();
            for one in &mut series {
                one.points.truncate(xs.len());
                for point in &mut one.points {
                    point.0 = xs[point.0 as usize];
                }
            }
            None
        } else {
            let longest = series.iter().map(|s| s.points.len()).max().unwrap_or(0);
            let mut names: Vec<String> = xs.into_iter().flatten().take(MAX_POINTS).map(label).collect();
            let given = names.len();
            for i in given..longest {
                // Without any labels count, with too few leave the rest blank.
                names.push(if given == 0 { (i + 1).to_string() } else { String::new() });
            }
            (kind != Kind::Scatter || given > 0).then_some(names)
        };

        colour(&mut series);
        let mut chart = Chart {
            kind,
            cats,
            slices: Vec::new(),
            unit: root
                .get("unit")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .chars()
                .take(16)
                .collect(),
            stacked: truthy(get(&["stacked"])),
            horizontal: truthy(get(&["horizontal"])) && series.iter().all(|s| s.kind == Kind::Bar),
            series,
            y_min: lenient(get(&["y_min"])),
            y_max: lenient(get(&["y_max"])),
            x_title: text(&["x_title"]),
            y_title: text(&["y_title"]),
            height: lenient(get(&["height"])).map(|h| (h as f32).clamp(120., 1200.)),
            markers: Vec::new(),
            domain: domain(get(&["domain"])),
            params,
        };
        if let (Some(lo), Some(hi)) = (chart.y_min, chart.y_max)
            && lo >= hi
        {
            (chart.y_min, chart.y_max) = (None, None);
        }
        chart.markers = markers(get(&["markers"]), chart.cats.as_deref());
        if kind.round() {
            chart.fold_slices();
        }
        let empty = chart
            .series
            .iter()
            .all(|s| s.formula.is_none() && s.points.iter().all(|p| p.1.is_none()));
        if empty {
            return Err(problem.unwrap_or_else(|| "Das Diagramm enthält keine Daten.".into()));
        }
        Ok(chart)
    }

    pub fn functions(&self) -> bool {
        self.series.iter().any(|s| s.formula.is_some())
    }

    pub fn has(&self, kind: Kind) -> bool {
        self.series.iter().any(|s| s.kind == kind)
    }

    /// A single row of few bars carries its values itself and needs no value axis.
    pub fn labelled(&self) -> bool {
        let count = self.cats.as_ref().map_or(0, Vec::len);
        self.series.len() == 1
            && self.has(Kind::Bar)
            && count <= if self.horizontal { 30 } else { 12 }
            && self.y_min.is_none()
            && self.y_max.is_none()
    }

    /// Beyond eight slices nobody can tell the colours apart, so the small ones are joined.
    fn fold_slices(&mut self) {
        let names = self.cats.take().unwrap_or_default();
        self.series.truncate(1);
        let Some(series) = self.series.first_mut() else {
            return;
        };
        let mut slices: Vec<(String, f64)> = series
            .points
            .iter()
            .filter_map(|(x, y)| {
                let name = names.get(*x as usize).cloned().unwrap_or_default();
                y.filter(|y| *y > 0.).map(|y| (name, y))
            })
            .collect();
        self.slices = (0..slices.len().min(8)).map(ChartColor::Palette).collect();
        if slices.len() > 8 {
            let mut sizes: Vec<f64> = slices.iter().map(|s| s.1).collect();
            sizes.sort_by(|a, b| b.total_cmp(a));
            let limit = sizes[7];
            let mut kept = Vec::new();
            let mut rest = 0.;
            for slice in slices {
                if slice.1 > limit && kept.len() < 7 {
                    kept.push(slice);
                } else {
                    rest += slice.1;
                }
            }
            kept.push(("Andere".into(), rest));
            slices = kept;
            self.slices.truncate(slices.len());
            if let Some(last) = self.slices.last_mut() {
                *last = ChartColor::Fixed(theme::GRAY);
            }
        }
        series.points = slices.iter().enumerate().map(|(i, s)| (i as f64, Some(s.1))).collect();
        self.cats = Some(slices.into_iter().map(|s| s.0).collect());
    }
}

fn truthy(value: &Value) -> bool {
    value.as_bool().unwrap_or(value.as_str() == Some("true"))
}

/// One line of text. Numbers are names here: the year 2026 gets no separator.
fn label(value: &Value) -> String {
    let text = match value {
        Value::String(text) => text.split_whitespace().collect::<Vec<_>>().join(" "),
        Value::Number(n) => match n.as_f64() {
            Some(n) if n.fract() == 0. && n.abs() < 1e15 => format!("{n:.0}"),
            Some(n) => number::value(n),
            None => String::new(),
        },
        _ => String::new(),
    };
    text.chars().take(200).collect()
}

/// A number written as text, but not "3 Eier".
fn lenient_label(name: &str) -> Option<f64> {
    name.trim().parse().ok()
}

fn position(names: &mut Vec<String>, name: &str) -> f64 {
    let at = names.iter().position(|n| n == name).unwrap_or_else(|| {
        names.push(name.to_owned());
        names.len() - 1
    });
    at as f64
}

/// `series` may be a list, a single object, a list of plain lists, or missing.
fn raw_series(root: &serde_json::Map<String, Value>) -> Vec<Value> {
    match root.get("series") {
        Some(Value::Array(list)) if list.iter().any(|v| v.is_object()) => {
            // Slices written as objects are one series, not many.
            if list.iter().all(|v| v.get("value").is_some()) {
                return vec![Value::Array(list.clone())];
            }
            list.iter().filter(|v| v.is_object()).cloned().collect()
        }
        Some(Value::Array(list)) if list.iter().any(Value::is_array) => list.clone(),
        Some(Value::Array(list)) => vec![Value::Array(list.clone())],
        Some(one @ Value::Object(_)) => vec![one.clone()],
        _ => vec![Value::Object(root.clone())],
    }
}

/// A plain value, an [x, y] pair or {"x", "y"}.
fn datum(item: &Value) -> (Option<&Value>, Option<f64>) {
    match item {
        Value::Array(pair) if pair.len() >= 2 => (Some(&pair[0]), lenient(&pair[1])),
        Value::Array(one) => (None, one.first().and_then(lenient)),
        Value::Object(map) => {
            let find = |names: &[&str]| names.iter().find_map(|n| map.get(*n));
            (
                find(&["x", "name", "label"]),
                find(&["y", "value"]).and_then(lenient),
            )
        }
        plain => (None, lenient(plain)),
    }
}

fn categorise(series: &mut [Series]) -> Vec<String> {
    let mut xs: Vec<f64> = series.iter().flat_map(|s| s.points.iter().map(|p| p.0)).collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    for point in series.iter_mut().flat_map(|s| &mut s.points) {
        point.0 = xs.iter().position(|x| *x == point.0).unwrap_or(0) as f64;
    }
    xs.iter().map(|x| label(&Value::from(*x))).collect()
}

/// Gives every series without a colour the next free one.
fn colour(series: &mut [Series]) {
    let taken: Vec<_> = series.iter().map(|s| s.color).collect();
    let free = (0..theme::SERIES.len()).filter(|&i| !taken.contains(&ChartColor::Fixed(theme::SERIES[i])));
    for (one, index) in series.iter_mut().filter(|s| s.color == ChartColor::Automatic).zip(free) {
        one.color = ChartColor::Palette(index);
    }
}

fn domain(value: &Value) -> (f64, f64) {
    let ends = value.as_array().map(|ends| ends.iter().filter_map(lenient).collect::<Vec<_>>());
    match ends.as_deref() {
        Some([a, b, ..]) if a < b => (*a, *b),
        Some([a, b, ..]) if b < a => (*b, *a),
        _ => (-10., 10.),
    }
}

fn markers(value: &Value, cats: Option<&[String]>) -> Vec<Marker> {
    let mut out = Vec::new();
    for item in value.as_array().into_iter().flatten().take(20) {
        let at = if let Some(y) = item.get("y").and_then(lenient) {
            At::Y(y)
        } else {
            let Some(x) = item.get("x") else { continue };
            let found = match cats {
                Some(cats) => {
                    let name = label(x);
                    cats.iter().position(|c| *c == name).map(|i| i as f64)
                }
                None => lenient(x),
            };
            let Some(x) = found else { continue };
            At::X(x)
        };
        out.push(Marker {
            at,
            label: item.get("label").map(label).unwrap_or_default(),
        });
    }
    out
}

fn params(value: &Value, source: &str) -> Vec<Param> {
    let mut out: Vec<Param> = value
        .as_object()
        .into_iter()
        .flatten()
        .take(12)
        .filter_map(|(name, spec)| {
            let get = |key: &str| spec.get(key).and_then(lenient);
            let value = lenient(spec).or(get("value")).or(get("min"))?;
            let mut min = get("min").unwrap_or(if value < 0. { value * 2. } else { 0. });
            let mut max = get("max").unwrap_or(if value > 0. { value * 2. } else { 1. });
            if min > max {
                (min, max) = (max, min);
            }
            if min == max {
                max = min + 1.;
            }
            let step = get("step")
                .filter(|s| *s > 0. && *s <= max - min)
                .unwrap_or_else(|| number::Ticks::nice(min, max, 100, (None, None)).step);
            Some(Param {
                label: spec
                    .get("label")
                    .map(label)
                    .filter(|l| !l.is_empty())
                    .unwrap_or_else(|| name.clone()),
                name: name.clone(),
                value: value.clamp(min, max),
                min,
                max,
                step,
            })
        })
        .collect();
    // serde_json sorts keys by name, the agent put them in a sensible order.
    let from = source.find("\"params\"").unwrap_or(0);
    out.sort_by_key(|p| source[from..].find(&format!("\"{}\"", p.name)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(source: &str) -> Result<Chart, String> {
        Chart::parse(&serde_json::from_str(source).unwrap(), source)
    }

    #[test]
    fn reads_the_examples_of_the_guide() {
        let chart = parse(r#"{"kind":"line","x":["Jan","Feb","Mär"],"series":[{"name":"2026","data":[12,18.5,null]}],"unit":"€"}"#).unwrap();
        assert_eq!(chart.cats.as_deref().unwrap(), ["Jan", "Feb", "Mär"]);
        assert_eq!(chart.series[0].points, [(0., Some(12.)), (1., Some(18.5)), (2., None)]);
        let chart = parse(r#"{"kind":"line","domain":[-10,10],"params":{"b":{"value":2,"min":0,"max":5},"a":{"value":1,"min":0,"max":5,"step":0.1,"label":"Amplitude"}},"series":[{"name":"f(x)","formula":"a*sin(b*x)"}]}"#).unwrap();
        assert!(chart.functions());
        assert_eq!(chart.params[0].name, "b", "order of the text");
        assert_eq!(chart.params[1].label, "Amplitude");
        let chart = parse(r#"{"kind":"scatter","series":[{"data":[[1,2],[3,4]]}]}"#).unwrap();
        assert!(chart.cats.is_none());
        assert_eq!(chart.series[0].points, [(1., Some(2.)), (3., Some(4.))]);
    }

    #[test]
    fn forgives_mistakes() {
        // Numbers as text and lists of different lengths.
        let chart = parse(r#"{"kind":"bar","x":["A"],"series":[{"data":["1.200,5","7 €","-"]}]}"#).unwrap();
        assert_eq!(chart.cats.as_ref().unwrap().len(), 3);
        assert_eq!(chart.series[0].points[0].1, Some(1200.5));
        assert_eq!(chart.series[0].points[2].1, None);
        // Data without series, unknown kind, no x.
        let chart = parse(r#"{"kind":"sparkle","data":[1,2]}"#).unwrap();
        assert_eq!((chart.kind, chart.cats.unwrap().join(" ")), (Kind::Line, "1 2".into()));
        // Bars at numbers are categories, years keep their look.
        let chart = parse(r#"{"kind":"bar","x":[2024,2025],"series":{"data":[1,2]}}"#).unwrap();
        assert_eq!(chart.cats.unwrap(), ["2024", "2025"]);
        let chart = parse(r#"{"kind":"bar","series":[{"data":[[2025,1],[2024,2]]}]}"#).unwrap();
        assert_eq!(chart.cats.unwrap(), ["2024", "2025"]);
        // Slices as objects.
        let chart = parse(r#"{"kind":"pie","series":[{"name":"A","value":3},{"name":"B","value":"4"}]}"#).unwrap();
        assert_eq!(chart.cats.unwrap(), ["A", "B"]);
        // More x than data, for a numeric axis.
        let chart = parse(r#"{"kind":"line","x":[1,2],"series":[{"data":[1,2,3,4]}]}"#).unwrap();
        assert_eq!(chart.series[0].points.len(), 2);
    }

    #[test]
    fn empty_or_wrong_input_is_an_error() {
        for source in ["[]", "3", "{}", r#"{"kind":"bar","series":[]}"#, r#"{"series":[{"data":[null]}]}"#, r#"{"kind":"pie","series":[{"data":[0,-1]}]}"#, r#"{"series":[{"formula":"foo("}]}"#] {
            assert!(parse(source).is_err(), "{source}");
        }
        assert!(parse(r#"{"series":[{"formula":"q*x"}]}"#).unwrap_err().contains("q"));
    }

    #[test]
    fn many_slices_are_folded() {
        let data: Vec<String> = (1..=12).map(|i| i.to_string()).collect();
        let chart = parse(&format!(r#"{{"kind":"donut","series":[{{"data":[{}]}}]}}"#, data.join(","))).unwrap();
        let cats = chart.cats.unwrap();
        assert_eq!((cats.len(), cats[7].as_str()), (8, "Andere"));
        assert_eq!(chart.slices[0], ChartColor::Palette(0));
        assert_eq!(chart.slices[7], ChartColor::Fixed(theme::GRAY));
        let sum: f64 = chart.series[0].points.iter().filter_map(|p| p.1).sum();
        assert_eq!(sum, 78.);
    }

    #[test]
    fn colours_are_given_in_order_and_stay_free() {
        let chart = parse(r##"{"series":[{"data":[1]},{"data":[1],"color":"blue"},{"data":[1],"color":"#abc"}]}"##).unwrap();
        let colors: Vec<_> = chart.series.iter().map(|s| s.color).collect();
        assert_eq!(colors, [
            ChartColor::Palette(1),
            ChartColor::Fixed(theme::SERIES[0]),
            ChartColor::Fixed(0xaabbcc),
        ]);
        assert_eq!(colors[0].resolve(), theme::series_color(1));
        assert_eq!(colors[2].resolve(), 0xaabbcc);
    }
}

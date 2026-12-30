//! Resolve a snapshot for display. Storage, edits and agent requests keep the
//! original expressions. Paths are followed lazily so cells on the same grid
//! can depend on one another without creating a cycle through the whole grid.

use crate::{
    expr::Expr,
    model::{Block, Canvas, Kind},
};
use serde_json::Value;
use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
};

const DEPTH: usize = 32;
const POINTS: usize = 10_000;
const MAX_SOURCE: usize = 1 << 20;
const BUDGET: usize = 8 << 20;
const OPERATORS: [&str; 8] = [
    "$ref", "$expr", "$sum", "$avg", "$min", "$max", "$count", "$range",
];

pub fn has_bindings(block: &Block) -> bool {
    match block.kind {
        Kind::Svg => false,
        Kind::Text => block.body.contains("{{"),
        _ => block.body.match_indices("\"$").any(|(i, _)| {
            let candidate = &block.body[i + 1..];
            OPERATORS.iter().any(|op| {
                candidate
                    .strip_prefix(op)
                    .is_some_and(|s| s.starts_with('"'))
            })
        }),
    }
}

struct Source<'a> {
    body: &'a str,
    parsed: OnceCell<Option<Value>>,
}

fn json(body: &str) -> Option<Value> {
    let body = body.trim();
    let source = if body.starts_with("```") {
        body.split_once('\n')?.1.trim_end_matches('`')
    } else {
        body
    };
    serde_json::from_str(source).ok()
}

/// Return blocks in canvas order without mutating their source.
pub fn resolve(canvas: &Canvas) -> Vec<Block> {
    Dependencies::default()
        .refresh(canvas, &[])
        .into_iter()
        .map(|(_, block)| block)
        .collect()
}

/// Record actual reads (including nested and missing references) while resolving.
/// A fresh index evaluates all blocks. Callers must report removals as changes.
#[derive(Default)]
pub struct Dependencies {
    reads: HashMap<String, HashSet<String>>,
}

impl Dependencies {
    pub fn refresh(&mut self, canvas: &Canvas, changed: &[String]) -> Vec<(usize, Block)> {
        let ids: HashSet<_> = canvas.blocks.iter().map(|b| b.id.as_str()).collect();
        self.reads.retain(|id, _| ids.contains(id.as_str()));
        let changed: HashSet<_> = changed.iter().collect();
        let mut result: Vec<_> = canvas
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                changed.contains(&b.id)
                    || self
                        .reads
                        .get(&b.id)
                        .is_none_or(|reads| reads.iter().any(|id| changed.contains(id)))
            })
            .map(|(i, b)| (i, b.clone()))
            .collect();
        if !result.iter().any(|(_, b)| has_bindings(b)) {
            for (_, block) in &result {
                self.reads.insert(block.id.clone(), HashSet::new());
            }
            return result;
        }
        let sources: HashMap<_, _> = canvas
            .blocks
            .iter()
            .filter(|b| b.kind.is_json() && b.body.len() <= MAX_SOURCE)
            .map(|b| {
                (
                    b.id.as_str(),
                    Source {
                        body: &b.body,
                        parsed: OnceCell::new(),
                    },
                )
            })
            .collect();
        // Shared budget for projections, repeated references and vector arithmetic.
        let mut eval = Eval {
            sources: &sources,
            active: Vec::new(),
            budget: BUDGET,
            reads: HashSet::new(),
        };
        for (_, block) in &mut result {
            if !has_bindings(block) {
                self.reads.insert(block.id.clone(), HashSet::new());
                continue;
            }
            if eval.budget == 0 {
                self.reads.remove(&block.id);
                continue;
            }
            if block.kind == Kind::Text {
                let view = eval.markdown(&block.body);
                if eval.budget != 0 {
                    block.body = view;
                }
            } else if let Some(raw) = eval.source(&block.id)
            && let Some(view) = eval.value(raw, 0)
            // Never display an aggregate of a partially expanded column.
            && eval.budget != 0
            {
                block.body = view.to_string();
            }
            let reads = std::mem::take(&mut eval.reads);
            if eval.budget != 0 {
                self.reads.insert(block.id.clone(), reads);
            } else {
                self.reads.remove(&block.id);
            }
        }
        result
    }
}

struct Eval<'a> {
    sources: &'a HashMap<&'a str, Source<'a>>,
    active: Vec<String>,
    budget: usize,
    reads: HashSet<String>,
}

impl<'a> Eval<'a> {
    // Reserve capacity before expanding vectors or copying strings. Each
    // emitted scalar needs <= 32 JSON bytes, each escaped UTF-8 byte <= 6.
    fn charge(&mut self, cost: usize) -> Option<()> {
        self.budget = self.budget.saturating_sub(cost);
        (self.budget > 0).then_some(())
    }

    fn source(&mut self, id: &str) -> Option<&'a Value> {
        let source = self.sources.get(id)?;
        // Avoid parsing unrelated grids and charts on every slider movement.
        if source.parsed.get().is_none() {
            self.charge(source.body.len() * 4)?;
            // A compact array or object can cost much more to parse than its
            // source byte length suggests. Count separators conservatively.
            let nodes = source
                .body
                .bytes()
                .filter(|b| matches!(b, b'[' | b'{' | b','))
                .count();
            self.charge(nodes * 32)?;
        }
        source.parsed.get_or_init(|| json(source.body)).as_ref()
    }

    fn reference(&mut self, path: &str, depth: usize) -> Option<Value> {
        if path.len() > 512 || self.active.iter().any(|key| key == path) {
            return None;
        }
        self.charge(path.len() + 1)?;
        let mut parts = path.split('.');
        let id = parts.next()?;
        if !self.reads.contains(id) {
            self.reads.insert(id.to_owned());
        }
        let source = self.source(id)?;
        self.active.push(path.to_owned());
        let result = self.lookup(source, &parts.collect::<Vec<_>>(), depth);
        self.active.pop();
        result
    }

    fn lookup(&mut self, value: &Value, path: &[&str], depth: usize) -> Option<Value> {
        if depth > DEPTH {
            return None;
        }
        self.charge(1)?;
        let Some((&key, rest)) = path.split_first() else {
            return self.value(value, depth);
        };
        if let Some(rows) = value.as_array() {
            if key == "*" {
                self.charge(rows.len() * 32)?;
                let values = rows
                    .iter()
                    .map(|row| self.lookup(row, rest, depth + 1).unwrap_or(Value::Null))
                    .collect();
                return Some(Value::Array(values));
            }
            return self.lookup(rows.get(key.parse::<usize>().ok()?)?, rest, depth + 1);
        }
        if operator(value).is_some() {
            let resolved = self.value(value, depth + 1)?;
            return self.lookup(&resolved, path, depth + 1);
        }
        self.lookup(value.get(key)?, rest, depth + 1)
    }

    fn value(&mut self, raw: &Value, depth: usize) -> Option<Value> {
        if depth > DEPTH {
            return None;
        }
        self.charge(32)?;
        if let Some(op) = operator(raw) {
            return self
                .binding(op, raw, depth + 1)
                .filter(|value| !value.is_null())
                .or_else(|| self.value(raw.get("fallback")?, depth + 1));
        }
        match raw {
            Value::Object(object) => {
                let mut out = serde_json::Map::new();
                for (key, item) in object {
                    self.charge(6 * key.len() + 32)?;
                    out.insert(
                        key.clone(),
                        self.value(item, depth + 1).unwrap_or(Value::Null),
                    );
                }
                Some(Value::Object(out))
            }
            Value::Array(values) => {
                self.charge(values.len() * 32)?;
                let out = values
                    .iter()
                    .map(|v| self.value(v, depth + 1).unwrap_or(Value::Null))
                    .collect();
                Some(Value::Array(out))
            }
            Value::String(s) => {
                self.charge(6 * s.len())?;
                Some(raw.clone())
            }
            _ => Some(raw.clone()),
        }
    }

    fn binding(&mut self, op: &str, raw: &Value, depth: usize) -> Option<Value> {
        let arg = &raw[op];
        match op {
            "$ref" => self.reference(arg.as_str()?, depth),
            "$expr" => {
                let vars = match raw.get("vars") {
                    Some(args) => self.value(args, depth)?,
                    None => Value::Object(Default::default()),
                };
                self.formula(arg.as_str()?, vars.as_object()?)
            }
            "$range" => {
                let values = self.value(arg, depth)?;
                let list = values.as_array()?;
                if !(2..=3).contains(&list.len()) {
                    return None;
                }
                let start = number(&list[0])?;
                let end = number(&list[1])?;
                let step = if list.len() == 3 {
                    number(&list[2])?
                } else {
                    1.
                };
                let len = ((end - start) / step).ceil();
                if !(0.0..=POINTS as f64).contains(&len) {
                    return None;
                }
                self.charge(len as usize * 32)?;
                Some(Value::Array(
                    (0..len as usize)
                        .map(|i| Value::from(start + i as f64 * step))
                        .collect(),
                ))
            }
            _ => {
                let array = self.value(arg, depth)?;
                let list = array.as_array()?;
                if op == "$count" {
                    return Some(Value::from(list.len()));
                }
                let mut values = list.iter().filter(|v| !v.is_null()).map(number);
                let mut result = values.next()??;
                let mut n = 1;
                for value in values {
                    n += 1;
                    result = match op {
                        "$min" => result.min(value?),
                        "$max" => result.max(value?),
                        _ => result + value?,
                    };
                }
                Some(Value::from(if op == "$avg" {
                    result / n as f64
                } else {
                    result
                }))
            }
        }
    }

    fn formula(&mut self, source: &str, vars: &serde_json::Map<String, Value>) -> Option<Value> {
        if vars.len() > 64 || source.len() > 1000 || source.contains('=') {
            return None;
        }
        let mut size = None;
        for array in vars.values().filter_map(Value::as_array) {
            if array.len() > POINTS || size.is_some_and(|n| n != array.len()) {
                return None;
            }
            size = Some(array.len());
        }
        self.charge((source.len() + vars.len() + 32) * size.unwrap_or(1).max(1))?;
        let names = vars.keys().map(String::as_str).collect::<Vec<_>>();
        let expr = Expr::parse(source, &names).ok()?;
        let mut params = Vec::with_capacity(names.len());
        let mut eval = |i: usize| {
            params.clear();
            for value in vars.values() {
                let Some(n) = number(value.get(i).unwrap_or(value)) else {
                    return Value::Null;
                };
                params.push(n);
            }
            Value::from(expr.eval(f64::NAN, &params))
        };
        Some(match size {
            Some(n) => Value::Array((0..n).map(eval).collect()),
            None => eval(0),
        })
    }

    fn markdown(&mut self, mut text: &str) -> String {
        let mut out = String::new();
        while let Some((before, right)) = text.split_once("{{")
            && let Some((key, after)) = right.split_once("}}")
        {
            out.push_str(before);
            match self.reference(key.trim(), 0) {
                Some(Value::Number(n)) => {
                    let label = n.to_string();
                    out.push_str(label.strip_suffix(".0").unwrap_or(&label));
                }
                Some(Value::Bool(b)) => out.push_str(if b { "true" } else { "false" }),
                Some(Value::String(s)) => {
                    for c in s.chars() {
                        if c.is_ascii_punctuation() {
                            out.push('\\');
                        }
                        out.push(if c.is_control() { ' ' } else { c });
                    }
                }
                _ => out.push_str(&text[before.len()..text.len() - after.len()]),
            }
            text = after;
        }
        out.push_str(text);
        out
    }
}

fn operator(value: &Value) -> Option<&'static str> {
    value.as_object()?;
    OPERATORS.into_iter().find(|key| value.get(*key).is_some())
}

fn number(value: &Value) -> Option<f64> {
    let n = match value {
        Value::Bool(b) => u8::from(*b) as f64,
        Value::String(s) if s.len() <= 128 => s.trim().parse().ok()?,
        _ => value.as_f64()?,
    };
    n.is_finite().then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn block(id: &str, data: Value) -> Block {
        Block {
            id: id.into(),
            kind: Kind::Chart,
            body: data.to_string(),
            ..Default::default()
        }
    }

    fn data(canvas: &Canvas, at: usize) -> Value {
        serde_json::from_str(&resolve(canvas)[at].body).unwrap()
    }

    #[test]
    fn updates_projected_same_block_formulas_without_mutating_sources() {
        let mut canvas = Canvas {
            title: None,
            blocks: vec![
                block(
                    "plot",
                    json!({
                        "series":[{"data":{"$ref":"table.rows.*.total"}}],
                        "sum":{"$sum":{"$ref":"plot.series.0.data"}},
                        "first":{"$ref":"plot.series.0.data.0"}
                    }),
                ),
                block(
                    "table",
                    json!({"rows":[
                        {"n":"4","total":{"$expr":"n*rate","vars":{"n":{"$ref":"table.rows.0.n"},"rate":{"$ref":"tax-rate.value"}}}},
                        {"total":3}, {}
                    ]}),
                ),
                block("tax-rate", json!({"value": 2})),
            ],
        };
        let source = canvas.clone();
        let plot = data(&canvas, 0);
        assert_eq!(plot["series"][0]["data"], json!([8.0, 3, null]));
        assert_eq!(plot["sum"], 11.);
        assert_eq!(plot["first"], 8.);
        assert_eq!(canvas, source);
        canvas.blocks[2].body = r#"{"value":3}"#.into();
        assert_eq!(data(&canvas, 0)["sum"], 15.);
    }

    #[test]
    fn projects_numeric_paths_and_calculates_derived_series() {
        let canvas = Canvas {
            title: None,
            blocks: vec![block(
                "a",
                json!({
                    "x":{"$range":[0,3]},
                    "rows":[[5,3],[2,4],[4,2]],
                    "y":{"$expr":"x^2 + n*k", "vars":{
                        "x":{"$ref":"a.x"}, "n":{"$ref":"a.rows.*.1"}, "k":2
                    }},
                    "avg":{"$avg":{"$ref":"a.y"}},
                    "min":{"$min":{"$ref":"a.y"}},
                    "max":{"$max":{"$ref":"a.y"}},
                    "count":{"$count":{"$ref":"a.y"}}
                }),
            )],
        };
        let a = data(&canvas, 0);
        assert_eq!(a["y"], json!([6.0, 9.0, 8.0]));
        assert_eq!(a["avg"], 23. / 3.);
        assert_eq!(a["min"], 6.);
        assert_eq!(a["max"], 9.);
        assert_eq!(a["count"], 3);
    }

    #[test]
    fn invalid_inputs_and_cycles_are_local_failures() {
        let canvas = Canvas {
            title: None,
            blocks: vec![
                block(
                    "a",
                    json!({
                        "cycle":{"$ref":"b.value"}, "missing":{"$ref":"c.no","fallback":"n/a"},
                        "mismatch":{"$expr":"a+b","vars":{"a":[1],"b":[1,2]}},
                        "zero":{"$expr":"1/0"}, "code":{"$expr":"alert()"},
                        "huge":{"$range":[0,1000000000]}, "ok":{"$expr":"2+2"}
                    }),
                ),
                block("b", json!({"value":{"$ref":"a.cycle"}})),
            ],
        };
        let a = data(&canvas, 0);
        for field in ["cycle", "mismatch", "zero", "code", "huge"] {
            assert!(a[field].is_null(), "{field}");
        }
        assert_eq!(a["missing"], "n/a");
        assert_eq!(a["ok"], 4.);
    }

    #[test]
    fn a_summary_and_note_follow_grid_edits() {
        let mut canvas = Canvas {
            title: None,
            blocks: vec![
                Block {
                    kind: Kind::Grid,
                    body: r#"{"rows":[{"sales":40},{"sales":25},{"sales":50}]}"#.into(),
                    id: "sales".into(),
                    ..Default::default()
                },
                Block {
                    kind: Kind::Stats,
                    id: "summary".into(),
                    body: r#"{"items":[{"value":{"$sum":{"$ref":"sales.rows.*.sales"}}}]}"#.into(),
                    ..Default::default()
                },
                Block {
                    body: "Total: **{{summary.items.0.value}}**".into(),
                    ..Default::default()
                },
            ],
        };
        assert_eq!(resolve(&canvas)[2].body, "Total: **115**");
        canvas.blocks[0].body = canvas.blocks[0].body.replace("25", "30");
        assert_eq!(resolve(&canvas)[2].body, "Total: **120**");
    }

    #[test]
    fn preserves_literal_currency_and_limits_long_chains() {
        let mut canvas = Canvas::default();
        for i in 0..100 {
            canvas.blocks.push(block(
                &format!("field-{i}"),
                json!({
                    "value": {"$ref": format!("field-{}.value", i+1)}
                }),
            ));
        }
        let mut price = block("price", Value::Null);
        price.body = r#"{ "prefix": "$", "value": "$summary" }"#.to_string();
        canvas.blocks.push(price.clone());
        let out = resolve(&canvas);
        assert_eq!(out[0].body, r#"{"value":null}"#);
        assert_eq!(out.last(), Some(&price));
    }

    #[test]
    fn refuses_oversized_sources_and_exponential_expansion() {
        let mut canvas = Canvas::default();
        canvas
            .blocks
            .push(block("data", json!({"large":"x".repeat(MAX_SOURCE)})));
        canvas.blocks.push(block(
            "consumer",
            json!({"value":{"$ref":"data.large","fallback":0}}),
        ));
        assert_eq!(data(&canvas, 1)["value"], 0);

        canvas.blocks.clear();
        canvas
            .blocks
            .push(block("v0", json!({"s":"\n".repeat(8192)})));
        for i in 1..16 {
            let previous = json!({"$ref":format!("v{}.s",i-1)});
            canvas
                .blocks
                .push(block(&format!("v{i}"), json!({"s":[previous,previous]})));
        }
        let view = resolve(&canvas);
        assert_eq!(view.last(), canvas.blocks.last());
        assert!(view.iter().map(|b| b.body.len()).sum::<usize>() < BUDGET);
    }

    #[test]
    fn preserves_non_json_and_escapes_inserted_markdown() {
        let canvas = Canvas {
            title: None,
            blocks: vec![
                block("inputs", json!({"name":"**A**","n":2})),
                Block {
                    kind: Kind::Text,
                    body: "{{ inputs.name }}: {{inputs.n}} {{unknown}}".into(),
                    ..Default::default()
                },
                Block {
                    kind: Kind::Svg,
                    body: "<svg>{{inputs.n}}</svg>".into(),
                    ..Default::default()
                },
                Block {
                    kind: Kind::Stats,
                    body: r#"{"$ref":"inp"#.into(),
                    streaming: true,
                    ..Default::default()
                },
            ],
        };
        let view = resolve(&canvas);
        assert_eq!(view[1].body, r#"\*\*A\*\*: 2 {{unknown}}"#);
        assert_eq!(view[2..], canvas.blocks[2..]);
    }

    #[test]
    fn refresh_tracks_nested_missing_and_replaced_references() {
        let mut canvas = Canvas {
            title: None,
            blocks: vec![
                block("a", json!({"value": 7})),
                block("b", json!({"value": {"$ref":"a.value"}})),
                Block {
                    id: "c".into(),
                    body: "{{b.value}}".into(),
                    ..Default::default()
                },
                block("other", json!({"value": 2})),
            ],
        };
        let mut deps = Dependencies::default();
        assert_eq!(deps.refresh(&canvas, &[]).len(), 4);
        assert!(deps.refresh(&canvas, &[]).is_empty());
        canvas.blocks[0].body = json!({"value": 9}).to_string();
        let updated = deps.refresh(&canvas, &["a".into()]);
        assert_eq!(updated.len(), 3);
        assert_eq!(updated[2].1.body, "9");
        let a = canvas.blocks.remove(0);
        let updated = deps.refresh(&canvas, &["a".into()]);
        assert_eq!(updated.len(), 2);
        assert_eq!(updated[1].1.body, "{{b.value}}");
        canvas.blocks.push(a);
        assert_eq!(deps.refresh(&canvas, &["a".into()])[1].1.body, "9");
        canvas.blocks[0].body = json!({"value": {"$ref":"other.value"}}).to_string();
        assert_eq!(deps.refresh(&canvas, &["b".into()])[1].1.body, "2");
        assert_eq!(deps.refresh(&canvas, &["a".into()]).len(), 1);
    }
}

//! Decisions are retained as binding sources. Only visible designs need live views.
use agentix_core::model::{Canvas, Kind};
use serde_json::Value;
use std::collections::HashSet;

fn members(option: &Value) -> impl Iterator<Item = &str> {
    option["blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn parse_visibility(body: &str) -> Option<bool> {
    serde_json::from_str::<Value>(agentix_blocks::unfenced(body)).ok()?["visible"].as_bool()
}

pub fn hidden(canvas: &Canvas) -> HashSet<String> {
    let mut hidden = HashSet::new();
    hidden.extend(
        canvas
            .blocks
            .iter()
            .filter(|b| {
                b.kind.is_json()
                    && b.body.contains("\"visible\"")
                    && parse_visibility(&b.body) == Some(false)
            })
            .map(|b| b.id.clone()),
    );
    for block in canvas
        .blocks
        .iter()
        .filter(|b| b.kind == Kind::Variants && !b.streaming)
    {
        let Ok(value) = serde_json::from_str::<Value>(agentix_blocks::unfenced(&block.body)) else {
            continue;
        };
        let Some(options) = value["options"].as_array() else {
            continue;
        };
        let selected = &value["selected"];
        let Some(chosen) = options
            .iter()
            .find(|o| !selected.is_null() && &o["value"] == selected)
        else {
            continue;
        };
        hidden.insert(block.id.clone());
        let keep: HashSet<_> = members(chosen).collect();
        for other in options.iter().filter(|o| &o["value"] != selected) {
            hidden.extend(
                members(other)
                    .filter(|id| !keep.contains(id))
                    .map(str::to_owned),
            );
        }
    }
    hidden
}

pub fn chosen(body: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(agentix_blocks::unfenced(body)) else {
        return vec![];
    };
    value["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| o["value"] == value["selected"])
        .flat_map(members)
        .map(str::to_owned)
        .collect()
}

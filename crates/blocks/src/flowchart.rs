//! Layer directed graphs from top to bottom. Feedback and long edges use
//! outside lanes so links never cross the contents of an intervening node.

use crate::{
    BlockView,
    chart::pen::{Pen, width},
    mindmap::graph::{self, Diagram, HEIGHT, Node, Position},
    note, theme,
};
use gpui::{AnyElement, Context, Window};
use serde_json::Value;

struct Edge {
    from: usize,
    to: usize,
    label: String,
}

fn edges(json: &Value, nodes: &[Node<'_>]) -> Result<Vec<Edge>, &'static str> {
    let rows = json["edges"].as_array().ok_or("Das Flussdiagramm braucht Verbindungen.")?;
    if rows.len() > 256 {
        return Err("Bitte höchstens 256 Verbindungen angeben.");
    }
    let index = |id: &Value| {
        nodes
            .iter()
            .position(|node| id == node.id)
            .ok_or("Eine Verbindung hat keinen gültigen Knoten.")
    };
    rows.iter()
        .map(|edge| {
            Ok(Edge {
                from: index(&edge["from"])?,
                to: index(&edge["to"])?,
                label: edge["label"].as_str().unwrap_or("").chars().take(100).collect(),
            })
        })
        .collect()
}

fn layout(count: usize, edges: &[Edge]) -> Diagram {
    let mut incoming = vec![0; count];
    let mut level = vec![0; count];
    let mut placed = vec![false; count];
    for edge in edges {
        incoming[edge.to] += 1;
    }
    for _ in 0..count {
        // If only cycles remain, resume at a node already reached by a branch.
        // A link to an earlier node becomes a return arrow instead of a new row.
        let next = (0..count)
            .filter(|&i| !placed[i])
            .min_by_key(|&i| (incoming[i] != 0, level[i] == 0, incoming[i]))
            .unwrap();
        placed[next] = true;
        for e in edges.iter().filter(|e| e.from == next) {
            if !placed[e.to] {
                incoming[e.to] -= 1;
                level[e.to] = level[e.to].max(level[next] + 1);
            }
        }
    }
    let rows = 1 + level.iter().copied().max().unwrap_or(0);
    let mut layers = vec![vec![]; rows];
    for (i, &rank) in level.iter().enumerate() {
        layers[rank].push(i);
    }
    let columns = layers.iter().map(Vec::len).max().unwrap_or(1);
    let mut spots = vec![None; count];
    for (rank, row) in layers.iter().enumerate() {
        let first = (columns - row.len()) as f32 * 0.5 + 0.5;
        for (i, &at) in row.iter().enumerate() {
            spots[at] = Some(Position { col: first + i as f32, y: 54. + rank as f32 * 110. });
        }
    }
    Diagram { columns, height: rows as f32 * 110., spots }
}

fn draw(pen: &mut Pen<'_>, unit: f32, diagram: &Diagram, edges: &[Edge], selected: Option<usize>) {
    let scale = pen.s;
    let mut labels = vec![];
    let w = unit * diagram.columns as f32;
    for edge in edges {
        let start = diagram.spots[edge.from].unwrap();
        let end = diagram.spots[edge.to].unwrap();
        let active = Some(edge.from) == selected || Some(edge.to) == selected;
        let color = if active { theme::accent() } else { theme::faint() };
        let from = (start.col * unit, (start.y + HEIGHT / 2.) * scale);
        let to = (end.col * unit, (end.y - HEIGHT / 2.) * scale);
        let stroke = (1.5 * scale).max(pen.hair());
        let mid = (from.1 + to.1) / 2.;
        let label = if end.y - start.y == 110. {
            pen.line(&[from, (from.0, mid), (to.0, mid), to], stroke, color);
            ((from.0 + to.0) / 2., mid)
        } else {
            let lane = if end.y > start.y { 7. * scale } else { w - 7. * scale };
            let y1 = from.1 + 20. * scale;
            let y2 = to.1 - 20. * scale;
            pen.line(&[from, (from.0, y1), (lane, y1), (lane, y2), (to.0, y2), to], stroke, color);
            ((from.0 + lane) / 2., y1)
        };
        let a = 4.5 * scale;
        pen.polygon(&[to, (to.0 - a, to.1 - a * 1.65), (to.0 + a, to.1 - a * 1.65)], color);
        if !edge.label.is_empty() {
            labels.push((label, &edge.label));
        }
    }
    for ((x, y), label) in labels {
        let line = pen.fit(label, 0.55 * unit, |text| pen.small(text));
        let left = x - width(&line) / 2.;
        pen.rounded(
            (left - 4. * scale, y - 9. * scale),
            (width(&line) + 8. * scale, 18. * scale),
            [4. * scale; 4],
            theme::surface(),
        );
        pen.text(&line, left, y);
    }
}

pub(super) fn render(
    json: &Value,
    scale: f32,
    _: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let nodes = match graph::nodes(json) {
        Ok(nodes) => nodes,
        Err(msg) => return note(msg, scale),
    };
    let mut edges = match edges(json, &nodes) {
        Ok(edges) => edges,
        Err(msg) => return note(msg, scale),
    };
    let diagram = layout(nodes.len(), &edges);
    let selected = nodes.iter().position(|n| json["selected"] == n.id);
    edges.sort_by_key(|e| selected == Some(e.from) || selected == Some(e.to));
    let links = diagram.clone();
    diagram.render(&nodes, json, scale, cx, &[], move |pen, unit| {
        draw(pen, unit, &links, &edges, selected);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn chart(pairs: &[(usize, usize)]) -> Diagram {
        let links = pairs
            .iter()
            .map(|&(from, to)| Edge { from, to, label: String::new() })
            .collect::<Vec<_>>();
        layout(4, &links)
    }

    #[test]
    fn forks_are_centred_and_joins_follow_the_longest_branch() {
        let graph = chart(&[(0, 1), (0, 2), (1, 3), (2, 3)]);
        assert_eq!(graph.columns, 2);
        let node = |i: usize| graph.spots[i].unwrap();
        assert_eq!(node(0).col, 1.);
        assert_eq!(node(1).col, 0.5);
        assert_eq!(node(2).col, 1.5);
        assert_eq!(node(3).y, node(0).y + 220.);
        let graph = chart(&[(0, 1), (1, 2), (2, 3), (0, 3)]);
        assert_eq!(graph.height, 440.);
    }

    #[test]
    fn cycles_and_self_loops_are_laid_out_once() {
        let graph = chart(&[(0, 1), (1, 2), (2, 1), (2, 3), (3, 3)]);
        assert_eq!(graph.columns, 1);
        assert_eq!(graph.height, 440.);
    }

    #[test]
    fn unknown_edge_targets_are_rejected() {
        let data = json!({"nodes":[{"id":"a"}],"edges":[{"from":"a","to":"b"}]});
        assert!(edges(&data, &graph::nodes(&data).unwrap()).is_err());
    }
}

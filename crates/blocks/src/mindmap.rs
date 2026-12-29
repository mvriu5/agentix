//! Place branches by leaf order and centre each parent between its children.

pub(super) mod graph;

use crate::{BlockView, note, theme};
use gpui::{AnyElement, Context, Window};
use graph::{Diagram, HALF, Node, Position};
use serde_json::Value;

struct Tree {
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
}

impl Tree {
    fn parse(nodes: &[Node<'_>]) -> Result<Self, &'static str> {
        let mut children = vec![vec![]; nodes.len()];
        let mut roots = vec![];
        for (i, node) in nodes.iter().enumerate() {
            if let Some(id) = node.raw["parent"].as_str().filter(|s| !s.is_empty()) {
                let parent = nodes
                    .iter()
                    .position(|n| n.id == id)
                    .ok_or("Ein übergeordneter Knoten fehlt.")?;
                children[parent].push(i);
            } else {
                roots.push(i);
            }
        }
        // Every node has at most one parent, so no cycle can be reached from a root.
        let mut pending = roots.clone();
        let mut count = 0;
        while let Some(i) = pending.pop() {
            count += 1;
            pending.extend_from_slice(&children[i]);
        }
        if count != nodes.len() {
            return Err("Diese Mindmap enthält einen Kreis.");
        }
        Ok(Self { children, roots })
    }

    fn layout(&self, closed: &[bool]) -> Diagram {
        let mut diagram =
            Diagram { columns: 1, height: 0., spots: vec![None; self.children.len()] };
        for &i in &self.roots {
            self.branch(i, 0, closed, &mut diagram);
        }
        diagram
    }

    fn branch(&self, i: usize, depth: usize, closed: &[bool], diagram: &mut Diagram) -> f32 {
        let children = &self.children[i];
        let y = if closed[i] || children.is_empty() {
            diagram.height += 64.;
            diagram.height - 32.
        } else {
            let first = self.branch(children[0], depth + 1, closed, diagram);
            let mut last = first;
            for &child in &children[1..] {
                last = self.branch(child, depth + 1, closed, diagram);
            }
            (first + last) / 2.
        };
        diagram.columns = diagram.columns.max(depth + 1);
        diagram.spots[i] = Some(Position { col: depth as f32 + 0.5, y });
        y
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
    let tree = match Tree::parse(&nodes) {
        Ok(tree) => tree,
        Err(msg) => return note(msg, scale),
    };
    let closed = nodes
        .iter()
        .map(|n| json["collapsed"].as_array().is_some_and(|ids| ids.iter().any(|id| id == n.id)))
        .collect::<Vec<_>>();
    let diagram = tree.layout(&closed);
    let active = nodes.iter().position(|n| json["selected"] == n.id);
    let mut links = vec![];
    for (i, children) in tree.children.iter().enumerate() {
        for &j in children {
            if let (Some(a), Some(b)) = (diagram.spots[i], diagram.spots[j]) {
                links.push((a, b, active == Some(i) || active == Some(j)));
            }
        }
    }
    links.sort_by_key(|link| link.2);
    let branches = tree
        .children
        .iter()
        .zip(closed)
        .map(|(children, collapsed)| (!children.is_empty()).then_some(collapsed))
        .collect::<Vec<_>>();
    diagram.render(&nodes, json, scale, cx, &branches, move |pen, unit| {
        for (a, b, selected) in links {
            let start = (a.col + HALF) * unit;
            let end = (b.col - HALF) * unit;
            let points = std::array::from_fn::<_, 25, _>(|i| {
                let t = i as f32 / 24.;
                let k = t * t * (3. - 2. * t);
                (start + (end - start) * t, (a.y + (b.y - a.y) * k) * scale)
            });
            let color = if selected { theme::accent() } else { theme::faint() };
            pen.line(&points, (1.5 * scale).max(pen.hair()), color);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parents_center_on_children_and_collapsing_reclaims_their_space() {
        let data = json!({"nodes":[
            {"id":"top"}, {"id":"a","parent":"top"}, {"id":"b","parent":"top"},
            {"id":"a1","parent":"a"}, {"id":"a2","parent":"a"}
        ]});
        let tree = Tree::parse(&graph::nodes(&data).unwrap()).unwrap();
        let all = tree.layout(&[false; 5]);
        assert_eq!(all.columns, 3);
        assert_eq!(all.spots[1].unwrap().y, 64.);
        assert_eq!(all.spots[0].unwrap().y, 112.);
        let closed = tree.layout(&[false, true, false, false, false]);
        assert!(closed.spots[3].is_none());
        assert_eq!(closed.columns, 2);
        assert_eq!(closed.height, 128.);
    }

    #[test]
    fn invalid_trees_are_rejected_even_if_a_root_exists() {
        for nodes in
            [json!([{"id":"a"}, {"id":"b","parent":"b"}]), json!([{"id":"a","parent":"z"}])]
        {
            let data = json!({"nodes":nodes});
            assert!(Tree::parse(&graph::nodes(&data).unwrap()).is_err());
        }
        assert!(graph::nodes(&json!({"nodes":[{"id":"a"},{"id":"a"}]})).is_err());
    }
}

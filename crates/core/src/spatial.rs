//! Agent-directed geometry. Use live measurements for auto-flowed blocks, and
//! newer pins for commands referring to earlier commands in the same reply.
use crate::model::{Block, Canvas, DashboardRow, Kind, Pin, Space, Width};
use crate::protocol::{Op, Tag, sanitise};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const GAP: f32 = 32.;
const MIN_WIDTH: f32 = 180.;
const MAX_WIDTH: f32 = 8192.;
const LIMIT: f32 = 1_000_000.;

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    targets: Targets,
    action: Action,
}

#[derive(Clone, Debug, PartialEq)]
enum Targets {
    All,
    Group(String),
    Set(Vec<String>),
}

#[derive(Clone, Debug, PartialEq)]
enum Action {
    Move {
        x: Option<f32>,
        y: Option<f32>,
    },
    Beside {
        anchor: String,
        side: Side,
        gap: f32,
    },
    Resize {
        width: Option<f32>,
        factor: Option<f32>,
    },
    Align(Side),
    Dashboard {
        columns: usize,
        gap: f32,
    },
    Duplicate(String),
    Group(Option<String>),
    Link {
        to: String,
        remove: bool,
    },
    Unpin,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "top" | "above" => Some(Self::Top),
            "bottom" | "below" => Some(Self::Bottom),
            _ => None,
        }
    }
}

fn id(value: &str) -> Option<String> {
    let name = sanitise(value);
    (!name.is_empty()).then_some(name)
}

impl Layout {
    pub(crate) fn parse(tag: &Tag) -> Option<Self> {
        let ids = tag.get("ids").or_else(|| tag.get("id"))?.trim();
        let targets = match ids {
            "*" => Targets::All,
            _ if ids.starts_with('@') => Targets::Group(id(&ids[1..])?),
            _ => Targets::Set(ids.split(',').map(id).collect::<Option<_>>()?),
        };
        let number = |key| match tag.get(key) {
            None => Some(None),
            Some(raw) => {
                let n = raw.parse::<f32>().ok()?;
                (n.is_finite() && n.abs() <= LIMIT).then_some(Some(n))
            }
        };
        let gap = number("gap")?.unwrap_or(GAP).clamp(0., 1024.);
        let action = match tag.get("action")? {
            "move" => {
                if let Some(anchor) = tag.get("anchor") {
                    Action::Beside {
                        anchor: id(anchor)?,
                        side: Side::parse(tag.get("side")?)?,
                        gap,
                    }
                } else {
                    let x = number("x")?;
                    let y = number("y")?;
                    if x.is_none() && y.is_none() {
                        return None;
                    }
                    Action::Move { x, y }
                }
            }
            "resize" => {
                let width = number("w")?;
                let factor = number("factor")?;
                if width.is_some() == factor.is_some() || width.or(factor)? <= 0. {
                    return None;
                }
                Action::Resize { width, factor }
            }
            "align" => Action::Align(Side::parse(tag.get("edge")?)?),
            "dashboard" => Action::Dashboard {
                columns: tag
                    .get("columns")
                    .unwrap_or("2")
                    .parse::<usize>()
                    .ok()?
                    .clamp(1, 12),
                gap,
            },
            "duplicate" => Action::Duplicate(id(tag.get("new")?)?),
            "group" => Action::Group(Some(id(tag.get("name")?)?)),
            "ungroup" => Action::Group(None),
            "connect" | "disconnect" => Action::Link {
                to: id(tag.get("to")?)?,
                remove: tag.get("action") == Some("disconnect"),
            },
            "unpin" => Action::Unpin,
            _ => return None,
        };
        Some(Self { targets, action })
    }
}

impl Targets {
    fn resolve(&self, blocks: &[Block]) -> Vec<usize> {
        match self {
            Self::All => (0..blocks.len()).collect(),
            Self::Group(group) => blocks
                .iter()
                .enumerate()
                .filter_map(|(i, b)| (b.group.as_ref() == Some(group)).then_some(i))
                .collect(),
            Self::Set(ids) => {
                let mut seen = HashSet::new();
                ids.iter()
                    .filter(|id| seen.insert(id.as_str()))
                    .filter_map(|id| blocks.iter().position(|b| b.id == *id))
                    .collect()
            }
        }
    }
}

fn natural_width(block: &Block) -> f32 {
    let span = match block.width {
        Width::Third => 1. / 3.,
        Width::Half => 0.5,
        Width::TwoThirds => 2. / 3.,
        Width::Full => 1.,
    };
    let width: f32 = (1200. + GAP) * span - GAP;
    if block.kind == Kind::Text {
        width.min(760.)
    } else {
        width
    }
}

fn frame(block: &Block, frames: &HashMap<String, Space>) -> Space {
    let measured = frames.get(&block.id);
    let origin = measured.or(block.space.as_ref());
    let mut x = origin.map_or(0., |v| v.left);
    let mut y = origin.map_or(0., |v| v.top);
    let mut w = measured.map_or_else(|| natural_width(block), |v| v.right - v.left);
    // A block created during this reply might not have been measured yet.
    let h = measured.map_or(320., |v| v.bottom - v.top);
    if let Some(pin) = block.pin {
        x = pin.x;
        // Rows may have moved after a resize or an asynchronously loaded image.
        if block.dashboard.is_none() || measured.is_none() {
            y = pin.y;
        }
        w = pin.w.unwrap_or(w);
    }
    Space {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

fn pin(x: f32, y: f32, w: f32) -> Pin {
    Pin {
        x: x.clamp(-LIMIT, LIMIT),
        y: y.clamp(-LIMIT, LIMIT),
        w: Some(w.clamp(MIN_WIDTH, MAX_WIDTH)),
    }
}

/// A copied grid or widget must read its own editable cells, while keeping
/// references to external data sources shared between both variants.
fn retarget(value: &mut Value, old: &str, new: &str) {
    match value {
        Value::Array(values) => {
            for value in values {
                retarget(value, old, new);
            }
        }
        Value::Object(object) => {
            if let Some(Value::String(path)) = object.get_mut("$ref")
                && let Some(suffix) = path.strip_prefix(old)
                && (suffix.is_empty() || suffix.starts_with('.'))
            {
                path.replace_range(..old.len(), new);
            }
            for value in object.values_mut() {
                retarget(value, old, new);
            }
        }
        _ => {}
    }
}

impl Canvas {
    /// Returns every changed block in operation order, including the new ID for
    /// duplicates. Unknown layout actions never become stray canvas content.
    pub fn apply_spatial(
        &mut self,
        op: Op,
        frames: &HashMap<String, Space>,
        viewport: Option<Space>,
    ) -> Vec<String> {
        let Op::Layout(layout) = op else {
            return self.apply(op).into_iter().collect();
        };
        let indices = layout.targets.resolve(&self.blocks);
        let mut changed = Vec::new();
        if indices.is_empty() {
            return changed;
        }
        let bounds: Vec<_> = indices
            .iter()
            .map(|&i| frame(&self.blocks[i], frames))
            .collect();
        let first = bounds[0];
        let union = bounds.iter().fold(first, |a, b| Space {
            left: a.left.min(b.left),
            top: a.top.min(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
        });
        let delta = match &layout.action {
            Action::Move { x, y } => (
                x.unwrap_or(union.left) - union.left,
                y.unwrap_or(union.top) - union.top,
            ),
            Action::Beside { anchor, side, gap } => {
                let Some(other) = self.blocks.iter().position(|b| b.id == *anchor) else {
                    return changed;
                };
                if indices.contains(&other) {
                    return changed;
                }
                let a = frame(&self.blocks[other], frames);
                match side {
                    Side::Left => (a.left - gap - union.right, a.top - union.top),
                    Side::Right => (a.right + gap - union.left, a.top - union.top),
                    Side::Top => (a.left - union.left, a.top - gap - union.bottom),
                    Side::Bottom => (a.left - union.left, a.bottom + gap - union.top),
                }
            }
            Action::Duplicate(new) => {
                if indices.len() != 1 || self.blocks.iter().any(|b| b.id == *new) {
                    return changed;
                }
                let mut copy = self.blocks[indices[0]].clone();
                if copy.kind.is_json()
                    && copy.body.contains("\"$ref\"")
                    && let Ok(mut source) = serde_json::from_str::<Value>(&copy.body)
                {
                    retarget(&mut source, &copy.id, new);
                    copy.body = source.to_string();
                }
                copy.id.clone_from(new);
                copy.group = None;
                copy.dashboard = None;
                copy.connections.clear();
                copy.pin = Some(pin(first.right + GAP, first.top, first.right - first.left));
                self.blocks.push(copy);
                return vec![new.clone()];
            }
            Action::Link { to, .. } if !self.blocks.iter().any(|b| b.id == *to) => return changed,
            _ => (0., 0.),
        };

        let view = viewport.unwrap_or(Space {
            left: 0.,
            top: 0.,
            right: 1200.,
            bottom: 800.,
        });
        let mut y = view.top;
        let mut row_height: f32 = 0.;
        let dashboard_id = self
            .blocks
            .iter()
            .filter_map(|b| b.dashboard.map(|d| d.id))
            .max()
            .unwrap_or_default()
            .saturating_add(1);
        for (n, (&i, rect)) in indices.iter().zip(&bounds).enumerate() {
            let block = &mut self.blocks[i];
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            match &layout.action {
                Action::Move { .. } | Action::Beside { .. } => {
                    block.dashboard = None;
                    block.pin = Some(pin(rect.left + delta.0, rect.top + delta.1, w));
                }
                Action::Resize { width, factor } => {
                    block.pin = Some(pin(
                        rect.left,
                        rect.top,
                        width.unwrap_or(w * factor.unwrap_or(1.)),
                    ));
                }
                Action::Align(side) => {
                    block.dashboard = None;
                    let (x, y) = match side {
                        Side::Left => (first.left, rect.top),
                        Side::Right => (first.right - w, rect.top),
                        Side::Top => (rect.left, first.top),
                        Side::Bottom => (rect.left, first.bottom - h),
                    };
                    block.pin = Some(pin(x, y, w));
                }
                Action::Dashboard { columns, gap } => {
                    let available = (view.right - view.left).max(MIN_WIDTH);
                    let fit = ((available + gap) / (MIN_WIDTH + gap)).floor() as usize;
                    let cols = (*columns).min(fit.max(1)).min(indices.len());
                    let width = ((available + gap) / cols as f32 - gap).min(MAX_WIDTH);
                    if n > 0 && n % cols == 0 {
                        y += row_height + gap;
                        row_height = 0.;
                    }
                    row_height = row_height.max(h);
                    let x = view.left + (n % cols) as f32 * (width + gap);
                    block.pin = Some(pin(x, y, width));
                    block.dashboard = Some(DashboardRow {
                        id: dashboard_id,
                        row: n / cols,
                        gap: *gap,
                    });
                }
                Action::Group(name) => block.group.clone_from(name),
                Action::Link { to, remove } => {
                    if *to == block.id || block.connections.contains(to) != *remove {
                        continue;
                    }
                    if *remove {
                        block.connections.retain(|other| other != to);
                    } else {
                        block.connections.push(to.clone());
                    }
                }
                Action::Unpin => {
                    block.dashboard = None;
                    block.pin = None;
                    block.space = viewport;
                }
                Action::Duplicate(_) => unreachable!(),
            }
            changed.push(block.id.clone());
        }
        changed
    }
}

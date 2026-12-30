//! Consecutive history steps share unchanged blocks.
use agentix_core::model::{Block, Canvas};
use std::sync::Arc;

const LIMIT: usize = 100;

#[derive(Clone, PartialEq)]
struct Snapshot {
    title: Option<String>,
    blocks: Vec<Arc<Block>>,
}

impl Snapshot {
    fn capture(canvas: &Canvas, previous: Option<&Self>) -> Self {
        let blocks = canvas
            .blocks
            .iter()
            .enumerate()
            .map(|(i, block)| {
                previous
                    .and_then(|s| s.blocks.get(i))
                    .filter(|old| old.as_ref() == block)
                    .cloned()
                    .unwrap_or_else(|| Arc::new(block.clone()))
            })
            .collect();
        Self {
            title: canvas.title.clone(),
            blocks,
        }
    }

    fn matches(&self, canvas: &Canvas) -> bool {
        self.title == canvas.title && self.blocks.iter().map(Arc::as_ref).eq(&canvas.blocks)
    }

    fn restore(self) -> Canvas {
        Canvas {
            title: self.title,
            blocks: self.blocks.into_iter().map(Arc::unwrap_or_clone).collect(),
        }
    }
}

#[derive(Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl History {
    fn push(&mut self, step: Snapshot) {
        self.undo.push(step);
        self.redo.clear();
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
    }

    pub fn record(&mut self, before: &Canvas) {
        self.push(Snapshot::capture(before, self.undo.last()));
    }

    // The top snapshot during a reply represents the canvas without AI changes.
    // Insert manual gestures below it, then mirror only the edited fields.
    pub fn begin_manual(&mut self) {
        if let Some(step) = self.undo.last() {
            self.push(step.clone());
        }
    }

    pub fn manual_block(&mut self, id: &str, change: impl FnOnce(&mut Block)) {
        if let Some(block) = self
            .undo
            .last_mut()
            .and_then(|s| s.blocks.iter_mut().find(|b| b.id == id))
        {
            change(Arc::make_mut(block));
        }
    }

    pub fn manual_add(&mut self, block: &Block) {
        if let Some(s) = self.undo.last_mut() {
            s.blocks.push(Arc::new(block.clone()));
        }
    }

    pub fn manual_delete(&mut self, ids: &[String]) {
        if let Some(s) = self.undo.last_mut() {
            s.blocks.retain(|b| !ids.contains(&b.id));
            for b in &mut s.blocks {
                if b.connections.iter().any(|id| ids.contains(id)) {
                    Arc::make_mut(b).connections.retain(|id| !ids.contains(id));
                }
            }
        }
    }

    pub fn manual_title(&mut self, title: &Option<String>) {
        if let Some(s) = self.undo.last_mut() {
            s.title.clone_from(title);
        }
    }

    pub fn settle(&mut self, now: &Canvas) -> bool {
        self.undo.pop_if(|last| last.matches(now)).is_some()
    }

    pub fn undo(&mut self, now: &Canvas) -> Option<Canvas> {
        while self.undo.pop_if(|s| s.matches(now)).is_some() {}
        let step = self.undo.pop()?;
        self.redo.push(Snapshot::capture(now, Some(&step)));
        Some(step.restore())
    }

    pub fn redo(&mut self, now: &Canvas) -> Option<Canvas> {
        let step = self.redo.pop()?;
        self.undo.push(Snapshot::capture(now, Some(&step)));
        Some(step.restore())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(title: &str) -> Canvas {
        Canvas {
            title: Some(title.into()),
            blocks: vec![],
        }
    }

    #[test]
    fn walks_back_and_forth() {
        let mut history = History::default();
        history.record(&canvas("a"));
        history.record(&canvas("b"));
        let b = history.undo(&canvas("c")).unwrap();
        assert_eq!(b, canvas("b"));
        let a = history.undo(&b).unwrap();
        assert_eq!(a, canvas("a"));
        assert!(history.undo(&a).is_none());
        assert_eq!(history.redo(&a), Some(canvas("b")));
        assert_eq!(history.redo(&canvas("b")), Some(canvas("c")));
    }

    #[test]
    fn a_new_change_ends_redo_and_empty_steps_vanish() {
        let mut history = History::default();
        history.record(&canvas("a"));
        history.undo(&canvas("b"));
        history.record(&canvas("a"));
        assert!(history.redo(&canvas("c")).is_none());
        history.settle(&canvas("a"));
        assert!(history.undo(&canvas("a")).is_none());
    }

    #[test]
    fn unchanged_blocks_are_shared() {
        let mut history = History::default();
        let mut doc = canvas("first");
        doc.blocks.push(Block {
            body: "x".repeat(10000),
            ..Default::default()
        });
        history.record(&doc);
        doc.title = None;
        history.record(&doc);
        assert!(Arc::ptr_eq(
            &history.undo[0].blocks[0],
            &history.undo[1].blocks[0]
        ));
    }
}

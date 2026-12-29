//! Undo and redo as whole copies of the canvas, which is only text.

use agentix_core::model::Canvas;

const LIMIT: usize = 100;

#[derive(Default)]
pub struct History {
    undo: Vec<Canvas>,
    redo: Vec<Canvas>,
}

impl History {
    /// Call with the canvas as it is before a change.
    pub fn record(&mut self, before: Canvas) {
        self.undo.push(before);
        self.redo.clear();
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
    }

    /// Drops the last step if it changed nothing, and says whether it did.
    pub fn settle(&mut self, now: &Canvas) -> bool {
        self.undo.pop_if(|last| last == now).is_some()
    }

    pub fn undo(&mut self, now: &Canvas) -> Option<Canvas> {
        let canvas = self.undo.pop()?;
        self.redo.push(now.clone());
        Some(canvas)
    }

    pub fn redo(&mut self, now: &Canvas) -> Option<Canvas> {
        let canvas = self.redo.pop()?;
        self.undo.push(now.clone());
        Some(canvas)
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
        history.record(canvas("a"));
        history.record(canvas("b"));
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
        history.record(canvas("a"));
        history.undo(&canvas("b"));
        history.record(canvas("a"));
        assert!(history.redo(&canvas("c")).is_none());
        history.settle(&canvas("a"));
        assert!(history.undo(&canvas("a")).is_none());
    }
}

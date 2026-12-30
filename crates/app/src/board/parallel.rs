//! A pair owns two independent streams, with distinct block IDs and a shared undo boundary.
use super::*;
#[derive(Default)]
struct Lane {
    parser: Parser,
    status: String,
    focus: Option<String>,
    done: bool,
    error: Option<String>,
}
pub(super) struct Pair {
    lanes: [Lane; 2],
    prefix: String,
    _source: Source,
    _task: Task<()>,
}
impl Pair {
    fn scope(&mut self, lane: usize, ops: Vec<Op>) -> Vec<Op> {
        let prefix = format!("{}{lane}_", self.prefix);
        let qualify = |id: &mut String| {
            if !id.starts_with(&prefix) {
                id.insert_str(0, &prefix)
            }
        };
        ops.into_iter()
            .filter_map(|mut op| {
                let key = match &mut op {
                    Op::Open {
                        id, after, width, ..
                    } => {
                        if let Some(prev) = after {
                            qualify(prev)
                        }
                        *width = Some(agentix_core::model::Width::Half);
                        id
                    }
                    Op::Append { id, .. } | Op::Close { id } | Op::Patch { id, .. } => id,
                    _ => return None,
                };
                qualify(key);
                self.lanes[lane].focus = Some(key.clone());
                Some(op)
            })
            .collect()
    }
    pub(super) fn finish(&mut self, i: usize) -> Vec<Op> {
        let ops = self.lanes[i].parser.finish();
        self.scope(i, ops)
    }
}
/// A lane is active even before its first block has arrived.
pub(crate) struct WorkingAgent {
    pub lane: usize,
    pub provider: Provider,
    pub parallel: bool,
    pub focus: Option<String>,
    pub event: String,
    pub kind: Option<agentix_core::model::Kind>,
    pub editing: bool,
}

impl Board {
    pub fn working(&self) -> Vec<WorkingAgent> {
        let Some(reply) = &self.reply else {
            return vec![];
        };
        let agent = |lane, focus: &Option<String>, status: &str| {
            let block = focus.as_deref().and_then(|id| self.block(id));
            WorkingAgent {
                lane,
                provider: reply.provider,
                parallel: reply.pair.is_some(),
                focus: focus.clone(),
                event: status.to_owned(),
                kind: block.map(|b| b.kind),
                editing: focus.as_ref().is_some_and(|id| reply.before.contains(id)),
            }
        };
        if let Some(pair) = &reply.pair {
            return pair
                .lanes
                .iter()
                .enumerate()
                .filter(|(_, l)| !l.done)
                .map(|(i, l)| agent(i, &l.focus, &l.status))
                .collect();
        }
        vec![agent(
            0,
            &reply.focus,
            self.activity.as_deref().unwrap_or("Schreibt"),
        )]
    }
    pub(super) fn attach_lane(&mut self, source: Source, prefix: String, cx: &mut Context<Self>) {
        let events = source.events.clone();
        let turn = self.turn;
        let task = cx.spawn(async move |this, cx| {
            loop {
                let event = events
                    .recv()
                    .await
                    .unwrap_or_else(|_| Event::Failed("Verbindung beendet".into()));
                let done = matches!(event, Event::Failed(_) | Event::Done);
                let result = this.update(cx, |b, cx| {
                    if b.turn != turn || !b.busy() {
                        return false;
                    }
                    b.lane_event(1, event, cx);
                    true
                });
                if done || !matches!(result, Ok(true)) {
                    return;
                }
            }
        });
        let lanes = std::array::from_fn(|_| Lane {
            status: "Denkt nach".into(),
            ..Default::default()
        });
        self.reply.as_mut().unwrap().pair = Some(Pair {
            lanes,
            prefix,
            _source: source,
            _task: task,
        });
        self.activity = Some("Zwei Agenten arbeiten".into());
    }
    pub(super) fn lane_event(&mut self, i: usize, event: Event, cx: &mut Context<Self>) {
        let Some(pair) = self.reply.as_mut().and_then(|r| r.pair.as_mut()) else {
            return;
        };
        if pair.lanes[i].done {
            return;
        }
        let ops = match event {
            Event::ClaudeTokens(_) | Event::ClaudeWindow(_) => {
                self.prefs.update(cx, |p, _| p.record(&event));
                return;
            }
            Event::Text(text) => {
                pair.lanes[i].status = "Schreibt".into();
                let ops = pair.lanes[i].parser.feed(&text);
                pair.scope(i, ops)
            }
            Event::Activity(status) => {
                pair.lanes[i].status = status;
                vec![]
            }
            Event::Done | Event::Failed(_) => {
                if let Event::Failed(reason) = event {
                    pair.lanes[i].error = Some(format!("Agent {} · {reason}", i + 1));
                }
                pair.lanes[i].done = true;
                pair.finish(i)
            }
            _ => return,
        };
        let done = pair.lanes.iter().all(|l| l.done);
        let errors = pair
            .lanes
            .iter()
            .filter_map(|l| l.error.clone())
            .collect::<Vec<_>>();
        self.activity = Some(
            pair.lanes
                .iter()
                .enumerate()
                .filter(|(_, l)| !l.done)
                .map(|(i, l)| format!("{} · {}", i + 1, l.status))
                .collect::<Vec<_>>()
                .join("   "),
        );
        self.apply(ops, cx);
        if done {
            self.finish(cx);
            if !errors.is_empty() {
                self.failure = Some(Failure {
                    text: errors.join("\n"),
                    message: None,
                })
            }
        }
        cx.notify();
    }
}

//! Independent streams share a turn, ownership of existing blocks and one undo boundary.
use super::*;

pub(crate) const MAX_AGENTS: usize = 4;

pub(super) fn workload(text: &str, selected: usize) -> usize {
    let lower = text
        .split("\n\nContinue unfinished work")
        .next()
        .unwrap_or(text)
        .to_lowercase();
    let lower = lower
        .lines()
        .take_while(|line| !line.contains(" annotations (x,y percent"))
        .collect::<Vec<_>>()
        .join("\n");
    let items = lower
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            ["- ", "* ", "• "].iter().any(|p| line.starts_with(p))
                || line.starts_with(char::is_numeric)
                    && line
                        .trim_start_matches(char::is_numeric)
                        .starts_with(['.', ')'])
        })
        .count();
    let words = lower
        .split(|c: char| !c.is_alphanumeric())
        .collect::<HashSet<_>>();
    // These are usually two views of one editable source. One author must
    // know both the table ID and its column names to produce valid bindings.
    if ["grid", "table", "tabelle"]
        .iter()
        .any(|w| words.contains(w))
        && ["chart", "diagramm", "graph", "kennzahlen", "stats"]
            .iter()
            .any(|w| words.contains(w))
        && items < 2
    {
        return 1;
    }
    let outputs = [
        &["diagramm", "chart", "graph"][..],
        &["tabelle", "table", "grid"],
        &["zeitachse", "zeitstrahl", "timeline", "gantt"],
        &["kanban", "board"],
        &["karte", "map"],
        &["mindmap"],
        &["vergleich", "comparison"],
        &["analyse", "analysis"],
        &["übersicht", "overview"],
        &["plan", "roadmap"],
        &["kosten", "budget"],
        &["risiken", "risks"],
        &["beispiele", "examples"],
        &["zusammenfassung", "summary"],
        &["checkliste", "checklist"],
    ]
    .iter()
    .filter(|group| group.iter().any(|w| words.contains(w)))
    .count();
    // A single transformation often names both the input and the output.
    // Require an enumeration before treating multiple nouns as deliverables.
    let enumerated = lower.contains(',') || words.contains("und") || words.contains("and");
    let outputs = if enumerated { outputs } else { 1 };
    let items = if selected == 1 && outputs <= 1 {
        1
    } else {
        items
    };
    items.max(outputs).clamp(1, MAX_AGENTS)
}

pub(super) fn tasks(text: &str, selected: &[String], auto: bool) -> Option<(Vec<String>, bool)> {
    if let Some(args) = text.strip_prefix("/parallel ") {
        let (a, b) = args.split_once('|')?;
        return (!a.trim().is_empty() && !b.trim().is_empty())
            .then(|| (vec![a.trim().into(), b.trim().into()], false));
    }
    if !auto || text.trim_start().starts_with('/') {
        return None;
    }
    let count = workload(text, selected.len());
    if count == 1 {
        return None;
    }
    let roles = (0..count).map(|i| {
        let split = if selected.len() >= count {
            let ids = selected.iter().skip(i).step_by(count).collect::<Vec<_>>();
            format!("Apply the requested changes only to these assigned blocks: {}. Agent 1 handles any shared output.", serde_json::json!(ids))
        } else {
            format!("Number independent requested outputs in user order from 1. Take output {} and every {count}th after that. Keep a single connected output together for agent 1. For a broad overview with no list, divide into overview, supporting detail, examples and next steps in that order. Return <skip/> if there is no distinct work for you.", i+1)
        };
        format!("Agent {} of {count}. {split} Do not duplicate teammates' work.\nUser request:\n{text}", i+1)
    }).collect();
    Some((roles, true))
}
#[derive(Default)]
struct Lane {
    parser: Parser,
    status: String,
    focus: Option<String>,
    done: bool,
    error: Option<String>,
}
pub(super) struct Team {
    pub(super) automatic: bool,
    lanes: Vec<Lane>,
    prefix: String,
    workers: Vec<(Source, Task<()>)>,
    owners: HashMap<String, usize>,
    existing: HashSet<String>,
    /// One set per pending follow-up, in send order. Streams acknowledge FIFO.
    receipts: VecDeque<HashSet<usize>>,
}
impl Team {
    pub(super) fn count(&self) -> usize {
        self.lanes.len()
    }

    pub(super) fn can_steer(&self, needed: usize, selected: &[String]) -> bool {
        if selected.iter().any(|id| {
            self.owners
                .get(id)
                .is_some_and(|&owner| self.lanes[owner].done)
                || self
                    .lanes
                    .iter()
                    .enumerate()
                    .any(|(i, l)| l.done && id.starts_with(&format!("{}{i}_", self.prefix)))
        }) {
            return false;
        }
        !self.lanes[0].done && self.lanes.iter().filter(|l| !l.done).count() >= needed
    }

    pub(super) fn steer(&mut self, primary: &Source, prompt: &str, needed: usize) -> bool {
        let mut rank = 0;
        for (lane, source) in self
            .lanes
            .iter_mut()
            .zip(std::iter::once(primary).chain(self.workers.iter().map(|(source, _)| source)))
        {
            if lane.done {
                continue;
            }
            rank += 1;
            let role = if rank <= needed {
                format!(
                    "For new independent outputs in this follow-up, take number {rank} and every {needed} thereafter in user order. Agent 1 handles single new outputs."
                )
            } else {
                "Do not create new outputs for this follow-up.".to_owned()
            };
            if !source.steer(format!(
                "Update your own assigned blocks as requested. {role} {prompt}"
            )) {
                return false;
            }
            lane.status = "Übermittelt Nachricht".into();
        }
        self.receipts.push_back(
            self.lanes
                .iter()
                .enumerate()
                .filter_map(|(i, lane)| (!lane.done).then_some(i))
                .collect(),
        );
        true
    }

    fn acknowledge(&mut self, lane: usize) -> bool {
        for waiting in &mut self.receipts {
            if waiting.remove(&lane) {
                break;
            }
        }
        self.receipts
            .pop_front_if(|waiting| waiting.is_empty())
            .is_some()
    }

    fn scope(&mut self, lane: usize, ops: Vec<Op>) -> Vec<Op> {
        let prefix = format!("{}{lane}_", self.prefix);
        let qualify = |id: &mut String| {
            if !self.existing.contains(id)
                && !id.starts_with(&prefix)
                && !(self.automatic && id.starts_with(&self.prefix))
            {
                id.insert_str(0, &prefix)
            }
        };
        ops.into_iter()
            .filter_map(|mut op| {
                let key = match &mut op {
                    Op::Title(_) if self.automatic && lane == 0 => return Some(op),
                    Op::Open {
                        id, after, width, ..
                    } => {
                        if let Some(prev) = after {
                            qualify(prev)
                        }
                        if !self.existing.contains(id) {
                            *width = Some(agentix_core::model::Width::Half);
                        }
                        id
                    }
                    Op::Append { id, .. } | Op::Close { id } | Op::Patch { id, .. } => id,
                    Op::Remove { id }
                        if self.automatic
                            && (self.existing.contains(id) || id.starts_with(&prefix)) =>
                    {
                        id
                    }
                    _ => return None,
                };
                qualify(key);
                if self.automatic && !self.existing.contains(key) && !key.starts_with(&prefix) {
                    return None;
                }
                if self.existing.contains(key)
                    && *self.owners.entry(key.clone()).or_insert(lane) != lane
                {
                    return None;
                }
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
                parallel: reply.team.is_some(),
                focus: focus.clone(),
                event: status.to_owned(),
                kind: block.map(|b| b.kind),
                editing: focus.as_ref().is_some_and(|id| reply.before.contains(id)),
            }
        };
        if let Some(team) = &reply.team {
            return team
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
    pub(super) fn attach_team(
        &mut self,
        sources: Vec<Source>,
        prefix: String,
        automatic: bool,
        cx: &mut Context<Self>,
    ) {
        let count = sources.len() + 1;
        let workers = sources
            .into_iter()
            .enumerate()
            .map(|(index, source)| {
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
                            b.lane_event(index + 1, event, cx);
                            true
                        });
                        if done || !matches!(result, Ok(true)) {
                            return;
                        }
                    }
                });
                (source, task)
            })
            .collect();
        let reply = self.reply.as_mut().unwrap();
        let mut owners = HashMap::new();
        if automatic && reply.message.selected.len() >= count {
            for (index, id) in reply.message.selected.iter().enumerate() {
                owners.insert(id.clone(), index % count);
            }
        }
        let lanes = (0..count)
            .map(|_| Lane {
                status: "Denkt nach".into(),
                ..Default::default()
            })
            .collect();
        reply.team = Some(Team {
            automatic,
            lanes,
            prefix,
            workers,
            owners,
            receipts: VecDeque::new(),
            existing: if automatic {
                reply.before.iter().cloned().collect()
            } else {
                HashSet::new()
            },
        });
        self.activity = Some(format!("{count} Agenten arbeiten"));
    }
    pub(super) fn lane_event(&mut self, i: usize, event: Event, cx: &mut Context<Self>) {
        let Some(reply) = self.reply.as_mut() else {
            return;
        };
        let Some(team) = reply.team.as_mut() else {
            return;
        };
        if team.lanes[i].done {
            return;
        }
        let ops = match event {
            Event::ClaudeTokens(_) | Event::ClaudeWindow(_) => {
                self.prefs.update(cx, |p, _| p.record(&event));
                return;
            }
            Event::Text(text) => {
                team.lanes[i].status = "Schreibt".into();
                let ops = team.lanes[i].parser.feed(&text);
                team.scope(i, ops)
            }
            Event::Steered => {
                team.lanes[i].status = "Nachricht übermittelt".into();
                if team.acknowledge(i)
                    && let Some(sent) = reply.pending.pop_front()
                {
                    reply.message.text.push_str("\n\n");
                    reply.message.text.push_str(&sent.text);
                    reply.message.selected.extend(sent.selected);
                    reply.message.ink.extend(sent.ink);
                }
                vec![]
            }
            Event::Activity(status) => {
                team.lanes[i].status = status;
                vec![]
            }
            Event::Done | Event::Failed(_) => {
                if let Event::Failed(reason) = event {
                    team.lanes[i].error = Some(format!("Agent {} · {reason}", i + 1));
                }
                team.lanes[i].done = true;
                team.finish(i)
            }
            _ => return,
        };
        let done = team.lanes.iter().all(|l| l.done);
        let errors = team
            .lanes
            .iter()
            .filter_map(|l| l.error.clone())
            .collect::<Vec<_>>();
        self.activity = Some(
            team.lanes
                .iter()
                .enumerate()
                .filter(|(_, l)| !l.done)
                .map(|(i, l)| format!("{} · {}", i + 1, l.status))
                .collect::<Vec<_>>()
                .join("   "),
        );
        self.apply(ops, cx);
        if done {
            let reply = self.reply.as_mut().unwrap();
            reply.prepare_recovery(&self.canvas);
            reply.pending.append(&mut self.queue);
            self.queue = std::mem::take(&mut reply.pending);
            self.finish(errors.is_empty(), cx);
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

impl Reply {
    pub(super) fn prepare_recovery(&mut self, canvas: &Canvas) {
        let team = self.team.as_ref().unwrap();
        for (message, waiting) in self.pending.iter_mut().zip(&team.receipts) {
            let targets: Vec<_> = canvas
                .blocks
                .iter()
                .filter(|block| {
                    (message.selected.is_empty() || message.selected.contains(&block.id))
                        && waiting.iter().any(|lane| {
                            team.owners.get(&block.id) == Some(lane)
                                || block.id.starts_with(&format!("{}{lane}_", team.prefix))
                        })
                })
                .map(|block| block.id.clone())
                .collect();
            if !targets.is_empty() {
                message.ink.retain(|id, _| targets.contains(id));
                message.selected = targets;
            }
            message.text = format!(
                "Recover an unconfirmed follow-up. Complete only missing changes, preserving completed work.\n{}",
                message.text
            );
        }
    }
}

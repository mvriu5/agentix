//! One open canvas: its blocks, the conversation that writes it, undo and saving.
//! It works on without a view, so a reply can finish while another canvas is shown.

use crate::{
    history::History,
    prefs::Prefs,
    source::Source,
    store::{self, Document, Session, Store},
};
use agentix_blocks::{BlockEvent, BlockView};
use agentix_core::{
    agent::{Event, Provider, Request},
    model::{Block, Canvas, Pin, Space},
    protocol::{Op, Parser},
};
use gpui::{AppContext, Context, Entity, EventEmitter, Subscription, Task};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

const SAVE_DELAY: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub images: Vec<String>,
    pub target: Option<Pin>,
    pub text: String,
    /// Stroke counter for each marked block when this instruction was sent.
    pub ink: HashMap<String, usize>,
    /// Blocks the message is about.
    pub selected: Vec<String>,
}

pub struct Failure {
    pub text: String,
    /// The message to send again. Without one there is nothing to repeat.
    pub message: Option<Message>,
}

/// The view of a block. It outlives changes to the block, so charts can animate.
pub struct Slot {
    pub view: Entity<BlockView>,
    /// Scale applied on the last actual layout, which can lag behind the camera.
    pub rendered_scale: std::cell::Cell<f32>,
    /// Goes up whenever the height may have changed.
    pub revision: u64,
    /// When the block appeared, for the fade.
    pub born: Option<Instant>,
    _events: Subscription,
}

struct Reply {
    team: Option<parallel::Team>,
    focus: Option<String>,
    /// Ids of the blocks that existed when it began.
    before: Vec<String>,
    parser: Parser,
    provider: Provider,
    message: Message,
    source: Source,
    /// Retain the original message and selection until the agent confirms delivery.
    pending: VecDeque<Message>,
    _task: Task<()>,
}

pub(crate) mod actions;
mod interactions;
mod parallel;
pub(crate) use parallel::{MAX_AGENTS, WorkingAgent};
pub enum BoardEvent {
    OpenTool(String),
    FocusTool(String),
    Draft(String),
    Voice,
    Choice(Vec<String>),
    Preview {
        url: String,
        embed: bool,
        id: String,
    },
    /// A message went out: follow what the agent writes.
    Sent,
}

pub struct Board {
    pub attachments: Vec<Arc<gpui::Image>>,
    pub id: String,
    pub canvas: Canvas,
    /// Updated by the surface without triggering another render.
    pub viewport: std::cell::Cell<Option<Space>>,
    pub frames: std::cell::RefCell<HashMap<String, Space>>,
    pub slots: HashMap<String, Slot>,
    dependencies: agentix_core::bindings::Dependencies,
    hidden: HashSet<String>,
    pub highlighted: Vec<String>,
    pub selected: Vec<String>,
    pub target: Option<Pin>,
    pub ink_target: Option<String>,
    ink_versions: HashMap<String, usize>,
    pub queue: VecDeque<Message>,
    pub activity: Option<String>,
    pub failure: Option<Failure>,
    /// The block to keep in view: the newest one of this reply or, as long as
    /// the agent only edits, the first one it changed.
    pub touched: Option<String>,
    sessions: HashMap<Provider, Session>,
    history: History,
    last_input: Option<(String, Instant)>,
    reply: Option<Reply>,
    pub(crate) turn: usize,
    prefs: Entity<Prefs>,
    store: Arc<Store>,
    scale: f32,
    stored: bool,
    /// Something is not on disk yet, even if a write is under way.
    unsaved: bool,
    saving: Option<Task<()>>,
    // An earlier autosave may finish after a rename has started another write.
    pending_write: Option<u64>,
}

impl EventEmitter<BoardEvent> for Board {}

impl Board {
    pub fn new(
        id: String,
        document: Option<Document>,
        prefs: Entity<Prefs>,
        cx: &mut Context<Self>,
    ) -> Self {
        let stored = document.is_some();
        let document = document.unwrap_or_default();
        let mut board = Self {
            attachments: vec![],
            id,
            canvas: document.canvas,
            viewport: Default::default(),
            frames: Default::default(),
            slots: HashMap::new(),
            dependencies: Default::default(),
            hidden: Default::default(),
            highlighted: vec![],
            selected: vec![],
            target: None,
            ink_target: None,
            ink_versions: HashMap::new(),
            queue: VecDeque::new(),
            activity: None,
            failure: None,
            touched: None,
            sessions: document.sessions,
            history: History::default(),
            last_input: None,
            reply: None,
            turn: 0,
            store: prefs.read(cx).store.clone(),
            prefs,
            scale: 1.,
            stored,
            unsaved: false,
            saving: None,
            pending_write: None,
        };
        board.sync_all(false, cx);
        board
    }

    pub fn busy(&self) -> bool {
        self.reply.is_some()
    }

    pub fn block(&self, id: &str) -> Option<&Block> {
        self.canvas.blocks.iter().find(|block| block.id == id)
    }

    fn block_mut(&mut self, id: &str) -> Option<&mut Block> {
        self.canvas.blocks.iter_mut().find(|block| block.id == id)
    }

    // Views

    pub fn set_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if self.scale != scale {
            self.scale = scale;
            // Surface scales visible content lazily as it enters the viewport.
            // Notifying every offscreen entity here stalls smooth zoom.
            cx.notify();
        }
    }

    fn sync(&mut self, block: &Block, raw: &str, cx: &mut Context<Self>) {
        let id = &block.id;
        if self.hidden.contains(id) {
            return;
        }
        if let Some(slot) = self.slots.get_mut(id) {
            if slot
                .view
                .update(cx, |view, cx| view.set_resolved(block, raw, cx))
            {
                slot.revision += 1;
            }
            return;
        }
        let base = self.prefs.read(cx).cwd();
        let scale = self.scale;
        let view = cx.new(|cx| {
            let mut view = BlockView::new(block, base, cx);
            view.set_resolved(block, raw, cx);
            view.set_scale(scale, cx);
            view
        });
        let id = id.to_owned();
        let key = id.clone();
        let events = cx.subscribe(&view, move |board, _, event, cx| {
            if let BlockEvent::Preview(url) | BlockEvent::Embed(url) = event {
                cx.emit(BoardEvent::Preview {
                    id: id.clone(),
                    url: url.clone(),
                    embed: matches!(event, BlockEvent::Embed(_)),
                });
                return;
            }
            if let BlockEvent::Reference(part) = event {
                board.selected = vec![id.clone()];
                cx.emit(BoardEvent::Draft(format!("[{id} · {part}] ")));
                cx.notify();
                return;
            }
            if matches!(event, BlockEvent::OpenTool) {
                cx.emit(BoardEvent::OpenTool(id.clone()));
                return;
            }
            if let BlockEvent::Action(action) = event {
                board.action(&id, action, cx);
                return;
            }
            if let BlockEvent::Highlight(ids) = event {
                board.highlighted = ids.clone();
                cx.notify();
                return;
            }
            if let BlockEvent::Edited(body) = event {
                board.change_value(&id, body, cx);
            }
            if let Some(slot) = board.slots.get_mut(&id) {
                slot.revision += 1;
            }
            cx.notify();
        });
        self.slots.insert(
            key,
            Slot {
                view,
                rendered_scale: std::cell::Cell::new(scale),
                revision: 0,
                born: Some(Instant::now()),
                _events: events,
            },
        );
    }

    pub(crate) fn change_value(&mut self, id: &str, body: &str, cx: &mut Context<Self>) {
        if self.block(id).is_none_or(|b| b.streaming || b.body == body) {
            return;
        }
        // A slider drag or a burst of keystrokes is one history entry.
        if self
            .block(id)
            .is_some_and(|b| b.kind != agentix_core::model::Kind::Live)
        {
            let continuous = self.last_input.as_ref().is_some_and(|(key, time)| {
                key == id && time.elapsed() < Duration::from_millis(650)
            });
            if !continuous {
                self.begin_edit();
            }
            self.last_input = Some((id.to_owned(), Instant::now()));
        }
        let choice = self
            .block(id)
            .is_some_and(|b| b.kind == agentix_core::model::Kind::Variants);
        let actions = self.change_actions(id, body);
        body.clone_into(&mut self.block_mut(id).unwrap().body);
        if self.busy() {
            self.history
                .manual_block(id, |b| body.clone_into(&mut b.body));
        }
        if choice {
            self.highlighted.clear();
            self.prune();
            self.touched = None;
            cx.emit(BoardEvent::Choice(crate::choices::chosen(body)));
        }
        self.refresh(&[id.to_owned()], cx);
        for action in actions {
            self.apply_action(id, &action, cx);
        }
        self.save_soon(cx);
    }

    /// Keep expressions in the document. Only the block renderer receives
    /// the materialized values. An edit never starts another agent request.
    fn refresh(&mut self, touched: &[String], cx: &mut Context<Self>) {
        let mut changed = touched.to_vec();
        changed.extend(
            self.canvas
                .blocks
                .iter()
                .filter(|b| !self.hidden.contains(&b.id) && !self.slots.contains_key(&b.id))
                .map(|b| b.id.clone()),
        );
        for (index, block) in self.dependencies.refresh(&self.canvas, &changed) {
            let raw = self.canvas.blocks[index].body.clone();
            self.sync(&block, &raw, cx);
        }
    }

    /// Forgets views and selections of blocks that are gone.
    fn prune(&mut self) {
        self.hidden = crate::choices::hidden(&self.canvas);
        let ids: HashSet<_> = self
            .canvas
            .blocks
            .iter()
            .filter(|b| !self.hidden.contains(&b.id))
            .map(|b| b.id.as_str())
            .collect();
        self.slots.retain(|id, _| ids.contains(id.as_str()));
        self.selected.retain(|id| ids.contains(id.as_str()));
        self.ink_target.take_if(|id| !ids.contains(id.as_str()));
        self.frames
            .borrow_mut()
            .retain(|id, _| ids.contains(id.as_str()));
    }

    fn sync_all(&mut self, fade: bool, cx: &mut Context<Self>) {
        self.prune();
        let ids: Vec<_> = self.canvas.blocks.iter().map(|b| b.id.clone()).collect();
        self.refresh(&ids, cx);
        if !fade {
            for slot in self.slots.values_mut() {
                slot.born = None;
            }
        }
        cx.notify();
    }

    // Conversation

    pub fn send(&mut self, text: String, cx: &mut Context<Self>) {
        self.send_selected(text, false, cx)
    }

    fn send_selected(&mut self, text: String, include_images: bool, cx: &mut Context<Self>) {
        let mut text = format!("{text}{}", self.annotation_context());
        let mut images: Vec<_> = std::mem::take(&mut self.attachments)
            .iter()
            .map(|im| crate::smart::encode(im))
            .collect();
        for id in &self.selected {
            if let Some(block) = self.block(id)
                && block.kind == agentix_core::model::Kind::Image
                && (include_images || !block.marks.is_empty())
            {
                if images.len() < 4
                    && let Some(image) = self.selected_image(block, cx)
                {
                    images.push(image);
                    let region = if block.marks.is_empty() {
                        "whole image"
                    } else {
                        "last marked region"
                    };
                    text.push_str(&format!("\nAttachment {}: {id} ({region}).", images.len()));
                } else {
                    text.push_str(&format!(
                        "\nNo pixel data available for {id}. Do not infer unseen image details."
                    ));
                }
            }
        }
        self.ink_target = None;
        let target = self.target.take();
        if let Some(pin) = target {
            text.push_str(&format!("\nCreate the result as a new block at canvas position ({:.0}, {:.0}). The app pins the first new block there.",pin.x,pin.y));
        }
        let message = Message {
            ink: self.selected_ink(),
            target,
            images,
            text,
            selected: std::mem::take(&mut self.selected),
        };
        let Some(reply) = &mut self.reply else {
            self.start(message, cx);
            return;
        };
        let settings = &self.prefs.read(cx).settings;
        let needed = if settings.solo_start || message.text.trim_start().starts_with('/') {
            1
        } else {
            parallel::workload(&message.text, message.selected.len())
        };
        let prompt = format!(
            "Follow-up to this turn. Continue the current work and incorporate this request. Selected block IDs: {}\n\n{}",
            serde_json::json!(&message.selected),
            message.text
        );
        let same_provider = settings.provider == reply.provider;
        if same_provider
            && message.target.is_none()
            && message.images.is_empty()
            && !message.text.starts_with("/parallel ")
            && match &mut reply.team {
                Some(team) => {
                    team.can_steer(needed, &message.selected)
                        && team.steer(&reply.source, &prompt, needed)
                }
                None => needed == 1 && reply.source.steer(prompt),
            }
        {
            reply.pending.push_back(message);
            self.activity = Some("Übermittelt Nachricht".into());
            cx.notify();
            return;
        }
        if std::env::var_os("AGENTIX_DEMO").is_some() {
            self.queue.push_back(message);
            cx.notify();
            return;
        }
        // A live stream cannot take attachments, switch providers or grow a team.
        // Preserve the work so far and immediately hand off unfinished instructions.
        let mut next = message;
        if same_provider && !next.text.starts_with("/parallel ") {
            let previous = std::iter::once(&reply.message)
                .chain(&reply.pending)
                .map(|m| m.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            next.text.push_str(&format!("\n\nContinue unfinished work from these earlier instructions, respecting the new request above. Do not duplicate completed blocks:\n{previous}"));
            next.images.extend(reply.message.images.iter().cloned());
            for earlier in reply
                .pending
                .iter()
                .rev()
                .chain(std::iter::once(&reply.message))
            {
                for (id, version) in &earlier.ink {
                    next.ink.entry(id.clone()).or_insert(*version);
                }
            }
        }
        self.end_reply(false, cx);
        self.start(next, cx);
    }

    pub fn retry(&mut self, cx: &mut Context<Self>) {
        if let Some(message) = self.failure.take().and_then(|failure| failure.message) {
            self.start(message, cx);
        }
    }

    fn start(&mut self, message: Message, cx: &mut Context<Self>) {
        let prefs = self.prefs.read(cx);
        let provider = prefs.settings.provider;
        let cwd = prefs.cwd();
        let selected: Vec<_> = message
            .selected
            .iter()
            .filter(|id| self.block(id).is_some())
            .cloned()
            .collect();
        let session = self.sessions.get(&provider);
        let request = Request {
            images: message.images.clone(),
            provider,
            model: prefs.model().cloned(),
            effort: prefs.effort().map(str::to_owned),
            system: agentix_core::GUIDE.to_owned(),
            prompt: self.canvas.describe_spatial(
                &selected,
                &self.frames.borrow(),
                self.viewport.get(),
            ),
            session: session.filter(|s| s.fits(&cwd)).map(|s| s.id.clone()),
            cwd: cwd.clone(),
        };
        let auto = !prefs.settings.solo_start && std::env::var_os("AGENTIX_DEMO").is_none();
        if let Some((tasks, automatic)) = parallel::tasks(&message.text, &selected, auto) {
            let base = request;
            let prefix = format!("run{}_", store::now());
            let make = |lane: usize| {
                let mut req = base.clone();
                if !automatic || lane != 0 {
                    req.session = None;
                }
                let rules = if automatic {
                    "Edit assigned existing blocks using their exact IDs. Only agent 1 may set the canvas title. Use block, patch or remove for individual blocks, no global operations."
                } else {
                    "Create only NEW blocks. Use only <block> tags."
                };
                req.prompt.push_str(&format!("\nFor this turn only: {rules} Prefix NEW block IDs and references to them with {prefix}{lane}_. Task: {}", tasks[lane]));
                Source::start(req, self.turn, cx)
            };
            let one = make(0);
            let others = (1..tasks.len()).map(make).collect();
            self.listen(one, provider, cwd, message, cx);
            self.attach_team(others, prefix, automatic, cx);
            return;
        }
        let mut request = request;
        request.prompt.push_str("\n\n");
        request.prompt.push_str(&message.text);
        let source = Source::start(request, self.turn, cx);
        self.listen(source, provider, cwd, message, cx);
    }

    fn listen(
        &mut self,
        source: Source,
        provider: Provider,
        cwd: std::path::PathBuf,
        message: Message,
        cx: &mut Context<Self>,
    ) {
        self.turn += 1;
        let turn = self.turn;
        let events = source.events.clone();
        let task = cx.spawn(async move |this, cx| {
            while let Ok(first) = events.recv().await {
                // One update for everything that has arrived.
                let mut batch = vec![first];
                while let Ok(event) = events.try_recv() {
                    batch.push(event);
                }
                let more = this.update(cx, |board, cx| {
                    for event in batch {
                        if board.turn != turn || !board.busy() {
                            return false;
                        }
                        board.receive(event, &cwd, cx);
                    }
                    true
                });
                if !matches!(more, Ok(true)) {
                    return;
                }
            }
            let _ = this.update(cx, |board, cx| {
                if board.turn == turn && board.busy() {
                    let text = "Der Agent wurde unerwartet beendet.".to_owned();
                    board.receive(Event::Failed(text), &cwd, cx);
                }
            });
        });
        self.last_input = None;
        self.history.record(&self.canvas);
        self.failure = None;
        self.touched = None;
        self.activity = Some("Denkt nach".into());
        self.reply = Some(Reply {
            team: None,
            focus: None,
            parser: Parser::default(),
            provider,
            message,
            before: self.canvas.blocks.iter().map(|b| b.id.clone()).collect(),
            source,
            pending: VecDeque::new(),
            _task: task,
        });
        cx.emit(BoardEvent::Sent);
        cx.notify();
    }

    fn receive(&mut self, event: Event, cwd: &std::path::Path, cx: &mut Context<Self>) {
        let Some(reply) = &mut self.reply else {
            return;
        };
        if reply.team.is_none()
            && matches!(event, Event::Steered)
            && let Some(sent) = reply.pending.pop_front()
        {
            reply.message.text.push_str("\n\n");
            reply.message.text.push_str(&sent.text);
            reply.message.selected.extend(sent.selected);
            reply.message.ink.extend(sent.ink);
        }
        if let Some(team) = &reply.team
            && !(team.automatic && matches!(event, Event::Session(_)))
        {
            self.lane_event(0, event, cx);
            return;
        }
        match event {
            Event::ClaudeTokens(_) | Event::ClaudeWindow(_) => {
                self.prefs.update(cx, |p, _| p.record(&event))
            }
            Event::Session(id) => {
                let session = Session::new(id, cwd.to_owned());
                self.sessions.insert(reply.provider, session);
                self.save_soon(cx);
            }
            Event::Text(text) => {
                if matches!(
                    self.activity.as_deref(),
                    Some("Nachricht übermittelt" | "Übermittelt Nachricht")
                ) {
                    self.activity = Some("Schreibt".into());
                }
                let ops = reply.parser.feed(&text);
                self.apply(ops, cx);
            }
            Event::Activity(text) => self.activity = Some(text),
            Event::Steered => self.activity = Some("Nachricht übermittelt".into()),
            Event::Done => {
                // The end of a turn and a new send can cross. Only outstanding
                // messages need a new turn, in their original order.
                reply.pending.append(&mut self.queue);
                self.queue = std::mem::take(&mut reply.pending);
                self.finish(true, cx);
            }
            Event::Failed(text) => {
                reply.pending.append(&mut self.queue);
                self.queue = std::mem::take(&mut reply.pending);
                let message = Some(reply.message.clone());
                self.end_reply(false, cx);
                self.failure = Some(Failure { text, message });
            }
        }
        cx.notify();
    }

    fn apply(&mut self, ops: Vec<Op>, cx: &mut Context<Self>) {
        if ops.is_empty() {
            return;
        }
        let mut touched: Vec<String> = vec![];
        for op in ops {
            let count = self.canvas.blocks.len();
            let space = self.viewport.get();
            let changed = self.canvas.apply_spatial(op, &self.frames.borrow(), space);
            for id in changed {
                if self.canvas.blocks.len() > count && !self.slots.contains_key(&id) {
                    let target = self.reply.as_mut().and_then(|r| r.message.target.take());
                    if let Some(block) = self.block_mut(&id) {
                        block.space = space;
                        if let Some(pin) = target {
                            block.pin = Some(pin);
                        }
                    }
                }
                if !touched.contains(&id) {
                    touched.push(id);
                }
            }
        }
        self.prune();
        self.refresh(&touched, cx);
        touched.retain(|id| self.slots.contains_key(id));
        if let Some(reply) = &mut self.reply
            && reply.team.is_none()
            && let Some(last) = touched.last()
        {
            reply.focus = Some(last.clone());
        }
        let is_new = |id: &String| self.reply.as_ref().is_some_and(|r| !r.before.contains(id));
        if let Some(id) = touched.iter().rfind(|id| is_new(id)) {
            self.touched = Some(id.clone());
        } else if self.touched.is_none() {
            self.touched = touched.into_iter().next();
        }
        self.save_soon(cx);
        cx.notify();
    }

    /// Closes the reply and keeps what was written. Says whether it changed anything.
    fn end_reply(&mut self, completed: bool, cx: &mut Context<Self>) -> bool {
        let Some(mut reply) = self.reply.take() else {
            return true;
        };
        if let Some(mut team) = reply.team.take() {
            for lane in 0..team.count() {
                let ops = team.finish(lane);
                self.apply(ops, cx);
            }
        } else {
            let ops = reply.parser.finish();
            self.apply(ops, cx);
        }
        let bound = actions::bind_new_charts(&mut self.canvas, &reply);
        if !bound.is_empty() {
            self.refresh(&bound, cx);
        }
        self.last_input = None;
        self.activity = None;
        // Check before clearing ink so an empty reply never counts as an edit.
        let changed = !self.history.settle(&self.canvas);
        if completed && changed {
            self.clear_sent_ink(&reply.message);
        }
        self.save_soon(cx);
        changed
    }

    fn finish(&mut self, completed: bool, cx: &mut Context<Self>) {
        self.end_reply(completed, cx);
        if let Some(next) = self.queue.pop_front() {
            self.start(next, cx);
        }
        cx.notify();
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            self.finish(false, cx);
        }
    }

    // Changes by the user

    /// Runs `change` as one undo step.
    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Self)) {
        self.begin_edit();
        change(self);
        self.prune();
        self.save_soon(cx);
        cx.notify();
    }

    pub fn begin_edit(&mut self) {
        self.last_input = None;
        if self.busy() {
            self.history.begin_manual();
        } else {
            self.history.record(&self.canvas);
        }
    }

    pub fn delete(&mut self, ids: &[String], cx: &mut Context<Self>) {
        if !ids.is_empty() {
            self.edit(cx, |board| {
                board.canvas.blocks.retain(|b| !ids.contains(&b.id));
                for block in &mut board.canvas.blocks {
                    block.connections.retain(|target| !ids.contains(target));
                }
            });
            if self.busy() {
                self.history.manual_delete(ids);
            }
            self.refresh(ids, cx);
        }
    }

    pub fn auto_layout(&mut self, cx: &mut Context<Self>) {
        // Keep alternative variants untouched. Prefer the actual on-screen
        // width over the nominal span, especially for manually resized tools.
        let visible: Vec<_> = self
            .canvas
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| self.slots.contains_key(&b.id).then_some(i))
            .collect();
        let sizes = {
            let frames = self.frames.borrow();
            visible
                .iter()
                .map(|&i| {
                    let block = &self.canvas.blocks[i];
                    let frame = frames.get(&block.id);
                    let width = block
                        .pin
                        .and_then(|p| p.w)
                        .or_else(|| frame.map(|f| f.right - f.left))
                        .unwrap_or_else(|| crate::layout::Cell::of(block).width);
                    let height = frame.map_or(320., |f| f.bottom - f.top);
                    (width, height)
                })
                .collect::<Vec<_>>()
        };
        let aspect = self.viewport.get().map_or(1.65, |v| {
            ((v.right - v.left) / (v.bottom - v.top).max(1.)).clamp(0.5, 3.)
        });
        let plan = crate::layout::auto_rows(&sizes, aspect);
        if visible.iter().zip(&plan).all(|(&i, &(pin, row))| {
            let block = &self.canvas.blocks[i];
            // Only the first row's y is authoritative. Rounding at a new
            // zoom must not add another undo entry for unchanged rows.
            block.dashboard == Some(row)
                && block
                    .pin
                    .is_some_and(|p| p.x == pin.x && p.w == pin.w && (row.row != 0 || p.y == pin.y))
        }) {
            return;
        }
        self.edit(cx, |board| {
            for (i, (pin, row)) in visible.into_iter().zip(plan) {
                let block = &mut board.canvas.blocks[i];
                block.pin = Some(pin);
                block.dashboard = Some(row);
                if board.reply.is_some() {
                    board.history.manual_block(&block.id, |b| {
                        b.pin = Some(pin);
                        b.dashboard = Some(row);
                    });
                }
            }
        });
    }

    pub fn unpin(&mut self, ids: &[String], cx: &mut Context<Self>) {
        self.edit(cx, |board| {
            for block in &mut board.canvas.blocks {
                if ids.contains(&block.id) {
                    block.pin = None;
                    block.dashboard = None;
                    if board.reply.is_some() {
                        board.history.manual_block(&block.id, |b| {
                            b.pin = None;
                            b.dashboard = None;
                        });
                    }
                }
            }
        });
    }

    /// Part of a drag, so `begin_edit` has to come first.
    pub fn pin(&mut self, id: &str, pin: Pin, cx: &mut Context<Self>) {
        if let Some(block) = self.block_mut(id) {
            block.pin = Some(pin);
            block.dashboard = None;
            if self.busy() {
                self.history.manual_block(id, |b| {
                    b.pin = Some(pin);
                    b.dashboard = None;
                });
            }
            self.save_soon(cx);
            cx.notify();
        }
    }

    pub fn rename(&mut self, title: &str, cx: &mut Context<Self>) {
        let title = Some(title.trim().to_owned()).filter(|t| !t.is_empty());
        if title != self.canvas.title {
            self.edit(cx, |board| board.canvas.title = title);
            if self.busy() {
                self.history.manual_title(&self.canvas.title);
            }
        }
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        self.travel(cx, History::undo);
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        self.travel(cx, History::redo);
    }

    fn travel(
        &mut self,
        cx: &mut Context<Self>,
        step: impl FnOnce(&mut History, &Canvas) -> Option<Canvas>,
    ) {
        // Undo takes back the reply as a whole, so it must not go on.
        self.last_input = None;
        self.queue.clear();
        if self.end_reply(false, cx)
            && let Some(canvas) = step(&mut self.history, &self.canvas)
        {
            self.canvas = canvas;
            self.touched = None;
            self.sync_all(true, cx);
            self.save_soon(cx);
        }
        cx.notify();
    }

    pub fn select(&mut self, id: &str, add: bool, cx: &mut Context<Self>) {
        self.ink_target = None;
        let was = self.selected.iter().any(|s| s == id);
        if !add {
            self.selected.clear();
        }
        if was && add {
            self.selected.retain(|s| s != id);
        } else {
            self.selected.push(id.to_owned());
        }
        cx.notify();
    }

    pub fn deselect(&mut self, cx: &mut Context<Self>) {
        self.ink_target = None;
        if self.target.take().is_some() || !self.selected.is_empty() {
            self.selected.clear();
            cx.notify();
        }
    }

    // Saving

    fn document(&self) -> Document {
        Document {
            modified: store::now(),
            sessions: self.sessions.clone(),
            canvas: self.canvas.clone(),
        }
    }

    /// A canvas nobody has used leaves no file.
    fn worth_saving(&self) -> bool {
        self.stored || !self.canvas.blocks.is_empty() || self.canvas.title.is_some()
    }

    /// Saves in a moment. More changes until then do not push it back.
    fn save_soon(&mut self, cx: &mut Context<Self>) {
        if !self.worth_saving() {
            return;
        }
        self.unsaved = true;
        if self.saving.is_some() {
            return;
        }
        let timer = cx.background_executor().timer(SAVE_DELAY);
        self.saving = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, Self::save_pending);
        }));
    }

    pub(crate) fn save_pending(&mut self, cx: &mut Context<Self>) {
        if self.saving.take().is_none() {
            return;
        }
        self.stored = true;
        let (store, id) = (self.store.clone(), self.id.clone());
        let (version, document) = (store.version(), self.document());
        self.pending_write = Some(version);
        let write = cx.background_spawn(async move { store.save(&id, version, &document) });
        cx.spawn(async move |this, cx| {
            let result = write.await;
            let _ = this.update(cx, |board, cx| {
                if board.pending_write != Some(version) {
                    return;
                }
                board.pending_write = None;
                if let Err(error) = result {
                    board.failure = Some(Failure {
                        text: format!("Speichern fehlgeschlagen: {error}"),
                        message: None,
                    });
                    cx.notify();
                } else {
                    board.unsaved = board.saving.is_some();
                }
            });
        })
        .detach();
    }

    /// Writes what is not safely on disk yet before returning.
    pub fn flush(&mut self) {
        if self.unsaved {
            self.saving = None;
            self.pending_write = None;
            self.stored = true;
            let version = self.store.version();
            match self.store.save(&self.id, version, &self.document()) {
                Ok(()) => self.unsaved = false,
                Err(error) => eprintln!("Canvas nicht gespeichert: {error}"),
            }
        }
    }

    /// Keeps a deleted canvas from being written again.
    pub fn discard(&mut self) {
        self.queue.clear();
        self.reply = None;
        self.saving = None;
        self.pending_write = None;
        self.unsaved = false;
    }
}

#[cfg(test)]
#[path = "board_tests.rs"]
mod tests;

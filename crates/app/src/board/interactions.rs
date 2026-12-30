use super::*;
use agentix_core::model::{Kind, Width};
use serde_json::{Value, json};

fn parse(body: &str) -> Option<Value> {
    serde_json::from_str(agentix_blocks::unfenced(body)).ok()
}

impl Board {
    pub(crate) fn add_blocks(&mut self, blocks: Vec<Block>, cx: &mut Context<Self>) {
        self.insert_blocks(blocks, false, cx)
    }

    fn insert_blocks(&mut self, mut blocks: Vec<Block>, chart: bool, cx: &mut Context<Self>) {
        if blocks.is_empty() {
            return;
        }
        self.begin_edit();
        let mut ids = vec![];
        blocks.reverse();
        while let Some(mut block) = blocks.pop() {
            let mut id = store::now();
            while self.block(&format!("item{id}")).is_some() {
                id += 1;
            }
            block.id = format!("item{id}");
            block.space = self.viewport.get();
            if let Some(target) = self.target.take() {
                block.pin = Some(target);
            }
            ids.push(block.id.clone());
            if self.busy() {
                self.history.manual_add(&block);
            }
            if chart
                && block.kind == Kind::Grid
                && let Some(view) = actions::projection(&block, actions::Action::Chart)
            {
                blocks.push(view);
            }
            self.canvas.blocks.push(block);
        }
        self.refresh(&ids, cx);
        self.save_soon(cx);
        cx.emit(BoardEvent::Choice(ids));
        cx.notify();
    }
    pub(super) fn change_actions(&self, id: &str, body: &str) -> Vec<Value> {
        let Some(old) = self
            .block(id)
            .filter(|b| b.body.contains("\"onChange\""))
            .and_then(|b| parse(&b.body))
        else {
            return vec![];
        };
        let Some(new) = parse(body) else {
            return vec![];
        };
        let mut actions = vec![];
        for spec in old["onChange"].as_array().into_iter().flatten().take(16) {
            let Some(from) = spec["from"].as_str().filter(|s| s.starts_with('/')) else {
                continue;
            };
            if old.pointer(from) == new.pointer(from) {
                continue;
            }
            let Some(value) = new.pointer(from) else {
                continue;
            };
            let mut action = spec.clone();
            if let Some(key) = spec["lookup"].as_str() {
                let Some(v) = value
                    .as_u64()
                    .and_then(|i| new.pointer(key)?.get(i as usize))
                else {
                    continue;
                };
                action["value"] = v.clone();
            } else if spec.get("value").is_none() {
                action["value"] = value.clone();
            }
            // Automatic reactions only copy data. No network, agent calls or recursive events.
            if spec["type"] == "set" {
                actions.push(action);
            }
        }
        actions
    }
    pub(crate) fn action(&mut self, id: &str, action: &Value, cx: &mut Context<Self>) {
        if self.block(id).is_none_or(|b| b.streaming) {
            return;
        }
        match action["type"].as_str() {
            Some("draft") => {
                if let Some(prompt) = action["text"].as_str() {
                    self.selected = vec![id.to_string()];
                    cx.emit(BoardEvent::Draft(prompt.chars().take(6000).collect()));
                }
            }
            Some("focus") => {
                if let Some(target) = action["target"]
                    .as_str()
                    .filter(|k| self.slots.contains_key(*k))
                {
                    cx.emit(BoardEvent::Choice(vec![target.into()]));
                }
            }
            Some("dataChart") => {
                let Some(source) = self.block(id).and_then(|b| parse(&b.body)) else {
                    return;
                };
                if source["tool"] != "data" || !source["state"]["chart"]["values"].is_array() {
                    return;
                }
                let body = json!({
                    "kind":"bar", "x":{"$ref": format!("{id}.state.chart.labels")},
                    "series":[{"name":{"$ref":format!("{id}.state.metric")},
                               "data":{"$ref":format!("{id}.state.chart.values")}}]
                });
                self.add_blocks(
                    vec![Block {
                        kind: Kind::Chart,
                        title: Some("Datenauswertung".into()),
                        body: body.to_string(),
                        width: Width::Half,
                        ..Default::default()
                    }],
                    cx,
                );
            }
            Some("create") => {
                let kind = Kind::parse(action["kind"].as_str().unwrap_or("text"));
                if matches!(kind, Kind::Image | Kind::Svg) {
                    return;
                }
                let body = action["body"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| action["body"].to_string());
                if body.len() > 1_000_000 {
                    return;
                }
                self.insert_blocks(
                    vec![Block {
                        kind,
                        title: action["title"].as_str().map(str::to_string),
                        body,
                        width: Width::Full,
                        ..Default::default()
                    }],
                    action["chart"] == true,
                    cx,
                );
            }
            Some("set") => {
                self.begin_edit();
                self.apply_action(id, action, cx);
            }
            _ => {}
        }
        cx.notify();
    }
    pub(super) fn apply_action(&mut self, id: &str, action: &Value, cx: &mut Context<Self>) {
        let key = action["target"].as_str().unwrap_or(id);
        let Some(path) = action["path"].as_str() else {
            return;
        };
        let Some(block) = self.block(key).filter(|b| !b.streaming && b.kind.is_json()) else {
            return;
        };
        let Some(mut obj) = parse(&block.body) else {
            return;
        };
        let Some((parent, field)) = path.rsplit_once('/') else {
            return;
        };
        if !(matches!(
            path,
            "/filter" | "/selected" | "/playing" | "/zoom" | "/page" | "/visible"
        ) || ["/state/", "/values/", "/camera/"]
            .iter()
            .any(|prefix| path.starts_with(prefix)))
            || field.is_empty()
        {
            return;
        }
        let Some(map) = obj.pointer_mut(parent).and_then(Value::as_object_mut) else {
            return;
        };
        let value = &action["value"];
        if value.is_object()
            || value.is_array()
            || value.to_string().len() > 8192
            || map.get(field).is_some_and(|v| v.is_object() || v == value)
        {
            return;
        }
        map.insert(field.to_owned(), value.clone());
        let body = obj.to_string();
        if self.busy() {
            self.history.manual_block(key, |b| b.body.clone_from(&body));
        }
        self.block_mut(key).unwrap().body = body;
        if path == "/visible" {
            self.prune();
        }
        self.refresh(&[key.to_owned()], cx);
        self.save_soon(cx);
    }
    pub(crate) fn tool_edit(&mut self, id: &str, patch: &Value, cx: &mut Context<Self>) {
        let Some(block) = self
            .block(id)
            .filter(|b| b.kind == Kind::Tool && !b.streaming)
        else {
            return;
        };
        let Some(mut body) = parse(&block.body).filter(Value::is_object) else {
            return;
        };
        if let Some(fields) = patch.as_object() {
            for (key, value) in fields {
                if matches!(
                    key.as_str(),
                    "state"
                        | "text"
                        | "items"
                        | "nodes"
                        | "edges"
                        | "chapters"
                        | "transcript"
                        | "notes"
                        | "selected"
                        | "summary"
                        | "rows"
                        | "columns"
                        | "marks"
                ) {
                    if let (Some(state), Some(update)) =
                        (body[key].as_object_mut(), value.as_object())
                    {
                        for (k, v) in update {
                            if !state.get(k).is_some_and(|v| {
                                v.is_object()
                                    && (v.get("$ref").is_some() || v.get("$expr").is_some())
                            }) {
                                state.insert(k.clone(), v.clone());
                            }
                        }
                    } else {
                        body[key] = value.clone();
                    }
                }
            }
        }
        let raw = body.to_string();
        if raw.len() <= 1_000_000 {
            self.change_value(id, &raw, cx);
            cx.notify();
        }
    }
    pub(crate) fn link_drop(&mut self, from: &str, to: &str, cx: &mut Context<Self>) {
        if from == to {
            return;
        }
        let Some(src) = self.block(from) else { return };
        let path = match src.kind {
            Kind::Live => "value",
            Kind::Tool | Kind::Widget => "state",
            Kind::Form => "values",
            Kind::Grid => "rows",
            Kind::Stats => "items",
            Kind::Chart => "series",
            _ => "selected",
        };
        let binding = json!({"$ref":format!("{from}.{path}")});
        self.edit(cx, |b| {
            if let Some(dst) = b.block_mut(to).filter(|b| b.kind == Kind::Tool)
                && let Some(mut body) = parse(&dst.body).filter(Value::is_object)
            {
                body["input"] = binding;
                dst.body = body.to_string();
            }
        });
        if self.busy() {
            if let Some(dst) = self
                .canvas
                .blocks
                .iter()
                .find(|b| b.id == to && b.kind == Kind::Tool)
            {
                self.history
                    .manual_block(to, |b| b.body.clone_from(&dst.body));
            }
        }
        self.refresh(&[to.to_owned()], cx);
    }
}
impl Board {
    pub(super) fn selected_ink(&self) -> HashMap<String, usize> {
        self.selected
            .iter()
            .filter(|id| self.block(id).is_some_and(|b| !b.marks.is_empty()))
            .map(|id| {
                (
                    id.clone(),
                    self.ink_versions.get(id).copied().unwrap_or_default(),
                )
            })
            .collect()
    }

    pub(super) fn clear_sent_ink(&mut self, message: &Message) {
        for (id, sent) in &message.ink {
            // New strokes are always at the tail, even after erasing or hitting the 32-line cap.
            let keep = self
                .ink_versions
                .get(id)
                .copied()
                .unwrap_or_default()
                .saturating_sub(*sent);
            if let Some(block) = self.block_mut(id) {
                block.marks.drain(..block.marks.len().saturating_sub(keep));
            }
        }
    }

    pub fn mark(&mut self, id: &str, line: Vec<(f32, f32)>, cx: &mut Context<Self>) {
        *self.ink_versions.entry(id.to_owned()).or_default() += 1;
        self.ink_target = None;
        self.edit(cx, |b| {
            if let Some(block) = b.block_mut(id) {
                if line.is_empty() {
                    block.marks.clear();
                } else {
                    if block.marks.len() >= 32 {
                        block.marks.remove(0);
                    }
                    block.marks.push(line);
                }
            }
        });
        if self.busy()
            && let Some(src) = self.canvas.blocks.iter().find(|b| b.id == id)
        {
            self.history
                .manual_block(id, |b| b.marks.clone_from(&src.marks));
        }
        self.selected = vec![id.to_string()];
        cx.notify();
    }
    pub fn comment(&mut self, id: &str, text: &str, cx: &mut Context<Self>) {
        self.edit(cx, |b| {
            if let Some(block) = b.block_mut(id) {
                block.comments.push(text.chars().take(2000).collect());
            }
        });
        if self.busy()
            && let Some(src) = self.canvas.blocks.iter().find(|b| b.id == id)
        {
            self.history
                .manual_block(id, |b| b.comments.clone_from(&src.comments));
        }
        if let Some(slot) = self.slots.get_mut(id) {
            slot.revision += 1;
        }
    }
    pub fn annotation_context(&self) -> String {
        let mut details = String::new();
        for id in &self.selected {
            if let Some(b) = self.block(id)
                && !b.marks.is_empty()
            {
                let paths: Vec<_> = b
                    .marks
                    .iter()
                    .rev()
                    .take(4)
                    .map(|p| {
                        p.iter()
                            .step_by(p.len().div_ceil(24).max(1))
                            .collect::<Vec<_>>()
                    })
                    .collect();
                details.push_str(&format!(
                    "\n{} annotations (x,y percent from top left): {}\n",
                    id,
                    json!({"paths":paths})
                ));
            }
        }
        details
    }
}

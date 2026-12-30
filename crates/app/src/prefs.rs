//! Settings and what is known about the installed agents, shared by all canvases.

use crate::store::{Settings, Store};
use agentix_core::agent::{Model, Provider, Status};
use gpui::{AppContext, Context, Task};
use std::{collections::HashMap, path::PathBuf, sync::Arc, time::Duration};

pub struct Agent {
    pub status: Status,
    /// Model ids with their display names.
    pub models: Vec<Model>,
}

pub struct Prefs {
    pub store: Arc<Store>,
    pub settings: Settings,
    /// Missing while the first check runs.
    pub agents: HashMap<Provider, Agent>,
    pub claude_tokens: u64,
    pub claude_windows: Vec<serde_json::Value>,
    checks: Vec<Task<()>>,
    saving: Option<Task<()>>,
}

impl Prefs {
    pub fn new(store: Arc<Store>) -> Self {
        Self {
            settings: {
                let mut settings = store.settings();
                if !settings.name_confirmed {
                    settings.profiles.identify();
                }
                settings
            },
            claude_tokens: 0,
            claude_windows: vec![],
            store,
            agents: HashMap::new(),
            checks: vec![],
            saving: None,
        }
    }

    /// Checks the agents again. Earlier results stay visible meanwhile.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.checks = Provider::ALL
            .into_iter()
            .map(|provider| {
                let check = cx.background_spawn(async move {
                    Agent {
                        status: provider.status(),
                        models: provider.models(),
                    }
                });
                cx.spawn(async move |this, cx| {
                    let agent = check.await;
                    let _ = this.update(cx, |prefs, cx| {
                        prefs.agents.insert(provider, agent);
                        cx.notify();
                    });
                })
            })
            .collect();
    }

    pub fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings);
        cx.notify();
        if self.saving.is_none() {
            let timer = cx.background_executor().timer(Duration::from_millis(400));
            self.saving = Some(cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |prefs, _| prefs.flush());
            }));
        }
    }

    pub fn flush(&mut self) {
        if self.saving.take().is_some() {
            let version = self.store.version();
            if let Err(error) = self.store.save_settings(version, &self.settings) {
                eprintln!("Einstellungen nicht gespeichert: {error}");
            }
        }
    }

    pub fn record(&mut self, event: &agentix_core::agent::Event) {
        use agentix_core::agent::Event;
        match event {
            Event::ClaudeTokens(n) => self.claude_tokens = self.claude_tokens.saturating_add(*n),
            Event::ClaudeWindow(v) => {
                let mut sample = v.clone();
                sample["observed"] = serde_json::json!(crate::store::now() / 1000);
                if let Some(old) = self
                    .claude_windows
                    .iter_mut()
                    .find(|w| w["minutes"] == v["minutes"])
                {
                    let mut next = sample;
                    if next["reset"].is_null() {
                        next["reset"] = old["reset"].clone();
                    }
                    if next["reset"] == old["reset"]
                        && next["percent"].is_null()
                        && next["blocked"] != true
                    {
                        next["percent"] = old["percent"].clone();
                        next["observed"] = old["observed"].clone();
                    }
                    *old = next;
                } else {
                    self.claude_windows.push(sample);
                }
            }
            _ => {}
        }
    }

    pub fn model(&self) -> Option<&String> {
        self.settings.models.get(&self.settings.provider)
    }

    fn chosen_model(&self) -> Option<&Model> {
        let id = self.model()?;
        let models = &self.agents.get(&self.settings.provider)?.models;
        models.iter().find(|model| &model.id == id)
    }

    pub fn effort_steps(&self) -> Vec<String> {
        self.chosen_model().map_or_else(
            || self.settings.provider.default_efforts(),
            |model| model.efforts.clone(),
        )
    }

    pub fn effort(&self) -> Option<&str> {
        let provider = self.settings.provider;
        let model = self.model().map_or("", String::as_str);
        let value = self.settings.efforts.get(&provider)?.get(model)?;
        // A provider can remove levels. Respect a saved setting during startup,
        // but never send it when a refreshed model advertises different choices.
        if self.agents.contains_key(&provider) && !self.effort_steps().contains(value) {
            return None;
        }
        Some(value)
    }

    pub fn set_effort(&mut self, value: Option<&str>, cx: &mut Context<Self>) {
        if value == self.effort() {
            return;
        }
        let model = self.model().cloned().unwrap_or_default();
        self.change(cx, |settings| {
            let efforts = settings.efforts.entry(settings.provider).or_default();
            if let Some(value) = value {
                efforts.insert(model, value.into());
            } else {
                efforts.remove(&model);
            }
        });
    }

    pub fn model_name(&self) -> Option<String> {
        let model = self
            .chosen_model()
            .map(|m| &m.name)
            .or_else(|| self.model());
        match (model, self.effort().map(effort_name)) {
            (Some(name), Some(level)) => Some(format!("{name} · {level}")),
            (None, Some(level)) => Some(level.into()),
            (name, None) => name.cloned(),
        }
    }

    /// Folder the agent works in. A chosen folder that is gone does not count.
    pub fn cwd(&self) -> PathBuf {
        let folder = self.settings.folder.clone().filter(|dir| dir.is_dir());
        folder.unwrap_or_else(|| self.store.workspace())
    }
}

pub fn effort_name(value: &str) -> &str {
    match value {
        "none" => "Aus",
        "minimal" => "Minimal",
        "low" => "Niedrig",
        "medium" => "Mittel",
        "high" => "Hoch",
        "xhigh" => "Sehr hoch",
        "max" => "Max",
        "ultra" => "Ultra",
        "persistent" => "Ausdauernd",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::Temp;

    #[test]
    fn claude_usage_survives_partial_updates_only_until_reset() {
        let temp = Temp::new();
        let mut prefs = Prefs::new(Arc::new(temp.store()));
        for (reset, percent) in [(12, Some(41)), (12, None), (18, None)] {
            prefs.record(&agentix_core::agent::Event::ClaudeWindow(
                serde_json::json!({
                    "minutes":300,"reset":reset,"percent":percent
                }),
            ));
            assert_eq!(
                prefs.claude_windows[0]["percent"].as_u64(),
                (reset == 12).then_some(41)
            );
        }
    }

    #[gpui::test]
    fn effort_survives_reload_and_is_scoped_to_each_model(cx: &mut gpui::TestAppContext) {
        let temp = Temp::new();
        let store = Arc::new(temp.store());
        let prefs = cx.new(|_| Prefs::new(store.clone()));
        prefs.update(cx, |prefs, cx| {
            prefs.settings.provider = Provider::Claude;
            prefs
                .settings
                .models
                .insert(Provider::Claude, "sonnet".into());
            prefs.set_effort(Some("high"), cx);
            prefs
                .settings
                .models
                .insert(Provider::Claude, "opus".into());
            assert_eq!(prefs.effort(), None);
            prefs.set_effort(Some("medium"), cx);
            prefs.flush();
        });
        let mut reloaded = Prefs::new(store);
        assert_eq!(reloaded.effort(), Some("medium"));
        reloaded
            .settings
            .models
            .insert(Provider::Claude, "sonnet".into());
        assert_eq!(reloaded.effort(), Some("high"));
        reloaded.settings.provider = Provider::Codex;
        assert_eq!(reloaded.effort(), None);
    }
}

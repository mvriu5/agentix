//! Settings and what is known about the installed agents, shared by all canvases.

use crate::store::{Settings, Store};
use agentix_core::agent::{Provider, Status};
use gpui::{AppContext, Context, Task};
use std::{collections::HashMap, path::PathBuf, sync::Arc, time::Duration};

pub struct Agent {
    pub status: Status,
    /// Model ids with their display names.
    pub models: Vec<(String, String)>,
}

pub struct Prefs {
    pub store: Arc<Store>,
    pub settings: Settings,
    /// Missing while the first check runs.
    pub agents: HashMap<Provider, Agent>,
    checks: Vec<Task<()>>,
    saving: Option<Task<()>>,
}

impl Prefs {
    pub fn new(store: Arc<Store>) -> Self {
        Self {
            settings: store.settings(),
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

    pub fn model(&self) -> Option<&String> {
        self.settings.models.get(&self.settings.provider)
    }

    /// Display name of the chosen model, if it is not the default.
    pub fn model_name(&self) -> Option<String> {
        let id = self.model()?;
        let models = &self.agents.get(&self.settings.provider)?.models;
        let name = models.iter().find(|(model, _)| model == id);
        Some(name.map_or(id, |(_, name)| name).clone())
    }

    /// Folder the agent works in. A chosen folder that is gone does not count.
    pub fn cwd(&self) -> PathBuf {
        let folder = self.settings.folder.clone().filter(|dir| dir.is_dir());
        folder.unwrap_or_else(|| self.store.workspace())
    }
}

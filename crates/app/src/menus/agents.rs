//! Chooses the agent, its model and the working folder.

use super::{Menu, appear, row};
use crate::{composer, shell::Shell, ui};
use agentix_blocks::theme;
use agentix_core::agent::{Provider, Status};
use gpui::{AnyElement, Context, Div, PathPromptOptions, Stateful, Window, div, prelude::*, px};

mod effort;

impl Shell {
    pub fn toggle_agents(&mut self, cx: &mut Context<Self>) {
        self.menu = if matches!(self.menu, Menu::Agents) {
            Menu::None
        } else {
            self.prefs.update(cx, |prefs, cx| prefs.refresh(cx));
            Menu::Agents
        };
        cx.notify();
    }

    pub(super) fn agents(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let agents = Provider::ALL.map(|provider| self.agent_row(provider, cx));
        let models = self.model_rows(cx);
        let size = window.viewport_size();
        let side = self.sidebar.width();
        let left = (f32::from(size.width) + side - composer::width(window, side)) / 2.;
        let height = f32::from(size.height) - composer::PILL_TOP - 60.;
        let popover = ui::popover()
            .absolute()
            .left(px(left + 8.))
            .bottom(px(composer::PILL_TOP))
            .w(px(300.))
            .child(
                div()
                    .id("agents-menu")
                    .flex()
                    .flex_col()
                    .max_h(px(height))
                    .overflow_y_scroll()
                    .children(agents)
                    .child(ui::separator())
                    .child(
                        row("parallel-start")
                            .flex_none()
                            .child(check(!self.prefs.read(cx).settings.solo_start))
                            .child("Agentenzahl automatisch wählen")
                            .on_click(cx.listener(|shell, _, _, cx| {
                                shell.prefs.update(cx, |prefs, cx| {
                                    prefs.change(cx, |s| s.solo_start = !s.solo_start);
                                });
                            })),
                    )
                    .child(ui::separator())
                    .child(ui::heading("Modell"))
                    .children(models)
                    .child(ui::separator())
                    .child(effort::slider(&self.prefs, window, cx))
                    .child(ui::separator())
                    .child(ui::heading("Arbeitsordner"))
                    .child(self.folder(cx)),
            );
        appear("agents-popover", popover)
    }

    fn agent_row(&self, provider: Provider, cx: &mut Context<Self>) -> Div {
        let prefs = self.prefs.read(cx);
        let chosen = prefs.settings.provider == provider;
        let status = prefs.agents.get(&provider).map(|agent| &agent.status);
        let (label, color) = match status {
            None => ("Wird geprüft…", theme::faint()),
            Some(Status::Ready { .. }) => ("Bereit", theme::good()),
            Some(Status::SignedOut) => ("Nicht angemeldet", theme::faint()),
            Some(Status::Missing) => ("Nicht installiert", theme::faint()),
            Some(Status::Broken(_)) => ("Fehler", theme::bad()),
        };
        let hint = match status {
            Some(Status::SignedOut) => Some(sign_in(provider)),
            Some(Status::Broken(message)) => {
                Some(div().text_color(theme::bad()).child(message.clone()))
            }
            _ => None,
        };
        let state = div()
            .ml_auto()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .text_color(theme::muted())
            .child(div().flex_none().size(px(6.)).rounded_full().bg(color))
            .child(label);
        let choose = cx.listener(move |shell, _, _, cx| {
            shell.prefs.update(cx, |prefs, cx| {
                prefs.change(cx, |settings| settings.provider = provider);
            });
        });
        let row = row(provider.name())
            .min_h(px(38.))
            .when(chosen, |el| el.bg(theme::subtle()))
            .child(ui::provider_icon(provider, 18.))
            .child(
                div()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(provider.name()),
            )
            .child(state)
            .child(check(chosen))
            .on_click(choose);
        let hint = hint.map(|hint| hint.pl(px(31.)).pr(px(8.)).pb(px(8.)).text_size(px(12.)));
        div().flex_none().child(row).children(hint)
    }

    fn model_rows(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let prefs = self.prefs.read(cx);
        let provider = prefs.settings.provider;
        let chosen = prefs.model().cloned();
        let known = prefs.agents.get(&provider);
        let models = known.map(|agent| agent.models.clone()).unwrap_or_default();
        let mut models: Vec<_> = models
            .into_iter()
            .map(|model| (Some(model.id), model.name))
            .collect();
        models.insert(0, (None, "Standard".into()));
        let rows = models.into_iter().enumerate().map(|(at, (id, name))| {
            let choose = {
                let id = id.clone();
                cx.listener(move |shell, _, _, cx| {
                    shell.prefs.update(cx, |prefs, cx| {
                        prefs.change(cx, |settings| match &id {
                            Some(id) => {
                                settings.models.insert(provider, id.clone());
                            }
                            None => {
                                settings.models.remove(&provider);
                            }
                        });
                    });
                })
            };
            row(("model", at))
                .flex_none()
                .min_h(px(30.))
                .child(check(id == chosen))
                .child(div().min_w_0().truncate().child(name))
                .on_click(choose)
        });
        rows.collect()
    }

    fn folder(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let folder = self.prefs.read(cx).settings.folder.clone();
        let choose = cx.listener(|shell, _, _, cx| shell.choose_folder(cx));
        let base = row("folder")
            .flex_none()
            .child(ui::icon("folder", 14., theme::muted()));
        let Some(folder) = folder else {
            return base.child("Ordner wählen…").on_click(choose);
        };
        let gone = !folder.is_dir();
        let path = folder.display().to_string();
        let name = folder
            .file_name()
            .map_or(path.clone(), |name| name.to_string_lossy().into_owned());
        let remove = cx.listener(|shell, _, _, cx| {
            cx.stop_propagation();
            shell.prefs.update(cx, |prefs, cx| {
                prefs.change(cx, |settings| settings.folder = None);
            });
        });
        base.pr(px(3.))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .when(gone, |el| {
                let note = div().flex_none().text_size(px(12.));
                el.child(note.text_color(theme::bad()).child("Nicht gefunden"))
            })
            .tooltip(ui::tooltip(path))
            .on_click(choose)
            .child(ui::icon_button("remove-folder", "close", "Ordner entfernen").on_click(remove))
    }

    fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Ordner wählen".into()),
        });
        cx.spawn(async move |shell, cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(folder) = paths.into_iter().next()
            {
                let _ = shell.update(cx, |shell, cx| {
                    shell.prefs.update(cx, |prefs, cx| {
                        prefs.change(cx, |settings| settings.folder = Some(folder));
                    });
                });
            }
        })
        .detach();
    }
}

fn check(on: bool) -> Div {
    let mark = on.then(|| ui::icon("check", 14., theme::accent()));
    div().flex_none().size(px(14.)).children(mark)
}

fn sign_in(provider: Provider) -> Div {
    let command = match provider {
        Provider::Claude => "claude auth login",
        Provider::Codex => "codex login",
    };
    let code = div()
        .px(px(5.))
        .py(px(1.))
        .rounded(px(5.))
        .bg(theme::subtle())
        .font_family(theme::MONO)
        .text_color(theme::text())
        .child(command);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(5.))
        .text_color(theme::muted())
        .child("Im Terminal anmelden:")
        .child(code)
}

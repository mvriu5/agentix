use crate::{browser::Drawer, menus::Menu, shell::Shell, workbench::Session};
use agentix_blocks::theme;
use agentix_core::model::{Block, Kind};
use gpui::{AnyElement, Context, prelude::*, px};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Book {
    active: usize,
    profiles: Vec<Profile>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Profile {
    name: String,
    links: Vec<Link>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Link {
    name: String,
    url: String,
    path: String,
    interval: u64,
}
impl Default for Book {
    fn default() -> Self {
        Self {
            active: 0,
            profiles: vec![Profile {
                name: local_name(),
                links: vec![],
            }],
        }
    }
}
fn local_name() -> String {
    ["USERNAME", "USER"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|n| !n.trim().is_empty())
        .map(|n| n.trim().chars().take(60).collect())
        .unwrap_or_else(|| "Lokales Profil".into())
}
impl Book {
    pub fn identify(&mut self) {
        if let Some(first) = self.profiles.first_mut()
            && first.name == "Persönlich"
        {
            first.name = local_name();
        }
    }
    pub fn active_name(&self) -> String {
        self.profiles
            .get(self.active)
            .map(|p| p.name.clone())
            .unwrap_or_default()
    }
    fn valid(&self) -> bool {
        self.active < self.profiles.len()
            && self.profiles.len() <= 20
            && self.profiles.iter().all(|p| {
                !p.name.trim().is_empty()
                    && p.name.chars().count() <= 60
                    && p.links.len() <= 40
                    && p.links.iter().all(|l| {
                        !l.name.trim().is_empty()
                            && l.name.chars().count() <= 80
                            && l.url.len() <= 2048
                            && url::Url::parse(&l.url).is_ok_and(|u| {
                                u.scheme() == "https"
                                    && u.username().is_empty()
                                    && u.password().is_none()
                                    && u.query().is_none()
                                    && u.fragment().is_none()
                            })
                            && (15..=3600).contains(&l.interval)
                            && (l.path.is_empty() || l.path.starts_with('/'))
                    })
            })
    }
}
impl Shell {
    #[cfg(any(windows, target_os = "macos"))]
    fn load_accounts(&self, handle: std::rc::Weak<Session>, cx: &mut Context<Self>) {
        use agentix_core::agent::{Provider, Status};
        let prefs = self.prefs.clone();
        let jobs = Provider::ALL.map(|provider| {
            let status = prefs
                .read(cx)
                .agents
                .get(&provider)
                .map(|a| a.status.clone());
            cx.background_spawn(async move {
                let mut info = provider.account().unwrap_or_else(|| {
                    let reason = match status {
                        Some(Status::Missing) => "Nicht installiert",
                        Some(Status::SignedOut) => "Nicht angemeldet",
                        _ => "Kontodaten nicht verfügbar",
                    };
                    json!({"error":reason})
                });
                info["provider"] = json!(provider.name());
                (provider, info)
            })
        });
        cx.spawn(async move |this, cx| {
            let mut accounts = vec![];
            for job in jobs {
                let (provider, mut info) = job.await;
                if provider == Provider::Claude {
                    prefs.read_with(cx, |p, _| {
                        info["windows"] = json!(p.claude_windows);
                        info["tokens"] = json!(p.claude_tokens);
                    });
                }
                accounts.push(info);
            }
            let _ = this.update(cx, |s, _| {
                if let Some(session) = handle.upgrade()
                    && let Some(d) = s.browser.as_ref().filter(|d| d.owns(&session))
                {
                    d.show_accounts(json!(accounts));
                }
            });
        })
        .detach();
    }
    pub fn toggle_profile(&mut self, cx: &mut Context<Self>) {
        self.browser = None;
        self.menu = if matches!(self.menu, Menu::Profile) {
            Menu::None
        } else {
            Menu::Profile
        };
        cx.notify();
    }
    pub fn profile_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let name = self.prefs.read(cx).settings.profiles.active_name();
        let initials = name
            .split_whitespace()
            .take(2)
            .filter_map(|s| s.chars().next())
            .collect::<String>()
            .to_uppercase();
        gpui::div()
            .flex()
            .items_center()
            .size(px(29.))
            .rounded_full()
            .justify_center()
            .text_size(px(12.))
            .bg(theme::subtle())
            .text_color(theme::accent())
            .child(initials)
            .into_any_element()
    }
    pub fn settings_drawer(&mut self, tab: &str, cx: &mut Context<Self>) {
        self.menu = Menu::None;
        let mut book = self.prefs.read(cx).settings.profiles.clone();
        if !book.valid() {
            book = Book::default()
        }
        let (tx, rx) = async_channel::bounded::<String>(16);
        let session = Rc::new(Session {
            id: String::new(),
            revision: Default::default(),
            tx,
            files: vec![],
            data: json!({"tool":"settings","book":book,"tab":tab}).to_string(),
        });
        self.browser = Some(Drawer::tool("Einstellungen".into(), session.clone()));
        let handle = Rc::downgrade(&session);
        let prefs = self.prefs.clone();
        cx.spawn(async move|this,cx|{
 while let Ok(raw)=rx.recv().await{
 let Ok(msg)=serde_json::from_str::<serde_json::Value>(&raw)else{continue};
 if msg["openClaudeUsage"]==true {
    let _=this.update(cx,|s,cx|{
        if handle.upgrade().is_some_and(|session|s.browser.as_ref().is_some_and(|d|d.owns(&session))){
            cx.open_url("https://claude.ai/settings/usage");
        }
    });
    continue;
 }
 #[cfg(any(windows,target_os="macos"))]
 if msg["accounts"]==true{
    let _=this.update(cx,|s,cx|s.load_accounts(handle.clone(),cx));
    continue;
 }
 if let Some(data)=msg.get("book")&&let Ok(next)=serde_json::from_value::<Book>(data.clone())&&next.valid(){
 let _=this.update(cx,|_,cx|prefs.update(cx,|p,cx|p.change(cx,|s|s.profiles=next)));
 }
 if let Some(index)=msg["connect"].as_u64(){
 let _=this.update(cx,|s,cx|{
 if !handle.upgrade().is_some_and(|session|s.browser.as_ref().is_some_and(|d|d.owns(&session))){return}
 let book=&prefs.read(cx).settings.profiles;
 let Some(l)=book.profiles.get(book.active).and_then(|p|p.links.get(index as usize))else{return};
 let block=Block{kind:Kind::Live,title:Some(l.name.clone()),body:json!({"label":l.name,"url":l.url,"path":l.path,"interval":l.interval,"profile":book.active_name()}).to_string(),..Default::default()};
 s.browser=None;s.board.update(cx,|b,cx|b.add_blocks(vec![block],cx));cx.notify();
 });
 }
 }
 }).detach();
        cx.notify();
    }
}
#[test]
fn profiles_only_accept_public_source_formats() {
    let mut book = Book::default();
    let l = Link {
        name: "Stars".into(),
        url: "https://api.github.com/repos/a/b".into(),
        path: "/stargazers_count".into(),
        interval: 60,
    };
    book.profiles[0].links.push(l);
    assert!(book.valid());
    book.profiles[0].links[0].url = "https://user:secret@example.org".into();
    assert!(!book.valid());
}

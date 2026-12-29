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
                name: "Persönlich".into(),
                links: vec![],
            }],
        }
    }
}
impl Book {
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
    pub fn settings_drawer(&mut self, links: bool, cx: &mut Context<Self>) {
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
            data:
                json!({"tool":"settings","book":book,"tab":if links{"Integrationen"}else{"Profil"}})
                    .to_string(),
        });
        self.browser = Some(Drawer::tool("Einstellungen".into(), session.clone()));
        let handle = Rc::downgrade(&session);
        let prefs = self.prefs.clone();
        cx.spawn(async move|this,cx|{
 while let Ok(raw)=rx.recv().await{
 let Ok(msg)=serde_json::from_str::<serde_json::Value>(&raw)else{continue};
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

use super::Event;
use async_channel::Sender;

/// Turns what both CLIs report into events, without repeating a status.
pub struct Output {
    events: Sender<Event>,
    pub text: String,
    /// The status on display.
    pub activity: String,
}

impl Output {
    pub fn new(events: Sender<Event>) -> Output {
        Output {
            events,
            text: String::new(),
            activity: String::new(),
        }
    }

    pub fn send(&mut self, event: Event) {
        // Nobody listens any more after the run was dropped.
        let _ = self.events.try_send(event);
    }

    pub fn text(&mut self, text: &str) {
        if !text.is_empty() {
            self.activity("Schreibt");
            self.text.push_str(text);
            self.send(Event::Text(text.to_owned()));
        }
    }

    /// Tags must start on their own line, also in the next message.
    pub fn new_message(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text("\n");
        }
    }

    pub fn activity(&mut self, activity: &str) {
        if self.activity != activity {
            self.activity = activity.to_owned();
            self.send(Event::Activity(activity.to_owned()));
        }
    }

    /// A status with a detail such as a search term, on one short line.
    pub fn activity_with(&mut self, activity: &str, detail: &str) {
        let detail: Vec<_> = detail.split_whitespace().collect();
        let detail = detail.join(" ");
        let mut short: String = detail.chars().take(60).collect();
        if short.len() < detail.len() {
            short.push('…');
        }
        self.activity(format!("{activity} {short}").trim());
    }

    pub fn reads_page(&mut self, url: &str) {
        let host = url.split_once("://").map_or(url, |(_, rest)| rest);
        let host = host.split(['/', '?', '#']).next().unwrap_or_default();
        self.activity_with("Liest", host.strip_prefix("www.").unwrap_or(host));
    }

    pub fn reads_file(&mut self, path: &str) {
        self.activity_with("Liest", path.rsplit(['/', '\\']).next().unwrap_or(path));
    }
}

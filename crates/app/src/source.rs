//! Where a reply comes from: an agent, or a file in demo mode.

use agentix_core::agent::{self, Event, Request, Run};
use gpui::{App, AppContext, Task};
use std::time::Duration;

/// Separates the replies in a demo file. The n-th message gets the n-th reply.
const NEXT_REPLY: &str = "\n=====\n";

/// Dropping it ends the reply.
pub struct Source {
    pub events: async_channel::Receiver<Event>,
    _run: Option<Run>,
    _demo: Option<Task<()>>,
}

impl Source {
    pub fn start(request: Request, turn: usize, cx: &App) -> Self {
        if let Some(path) = std::env::var_os("AGENTIX_DEMO") {
            let text = std::fs::read_to_string(&path);
            return Self::demo(text.map_err(|e| e.to_string()), turn, cx);
        }
        let run = agent::run(request);
        Self {
            events: run.events.clone(),
            _run: Some(run),
            _demo: None,
        }
    }

    fn demo(text: Result<String, String>, turn: usize, cx: &App) -> Self {
        let (sender, events) = async_channel::unbounded();
        let executor = cx.background_executor().clone();
        let demo = cx.background_spawn(async move {
            let text = match text {
                Ok(text) => text.replace("\r\n", "\n"),
                Err(error) => {
                    let _ = sender.send(Event::Failed(format!("Demo-Datei: {error}"))).await;
                    return;
                }
            };
            let replies: Vec<_> = text.split(NEXT_REPLY).collect();
            let reply = replies[turn.min(replies.len() - 1)];
            for activity in ["Denkt nach", "Schreibt auf den Canvas"] {
                let _ = sender.send(Event::Activity(activity.into())).await;
                executor.timer(Duration::from_millis(500)).await;
            }
            let chars: Vec<_> = reply.chars().collect();
            for piece in chars.chunks(7) {
                let _ = sender.send(Event::Text(piece.iter().collect())).await;
                executor.timer(Duration::from_millis(12)).await;
            }
            let _ = sender.send(Event::Done).await;
        });
        Self {
            events,
            _run: None,
            _demo: Some(demo),
        }
    }

    /// Lets a test play the agent.
    #[cfg(test)]
    pub fn test(events: async_channel::Receiver<Event>) -> Self {
        Self {
            events,
            _run: None,
            _demo: None,
        }
    }
}

//! Runs Claude Code and Codex as child processes.

mod claude;
mod cli;
mod codex;
mod output;
mod process;

use output::Output;
use process::Tree;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::ChildStdout;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Claude,
    Codex,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Ready {
        version: String,
    },
    /// Installed but not signed in.
    SignedOut,
    Missing,
    /// Installed but broken, with a message for the user.
    Broken(String),
}

#[derive(Clone, Debug)]
pub struct Request {
    pub provider: Provider,
    /// `None` uses the CLI's own default.
    pub model: Option<String>,
    pub system: String,
    pub prompt: String,
    /// Session to continue, from an earlier `Event::Session`.
    pub session: Option<String>,
    /// Folder the agent may read.
    pub cwd: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Session(String),
    /// A piece of the reply. Separate messages are separated by a newline.
    Text(String),
    /// Short German status, such as "Sucht im Web".
    Activity(String),
    Done,
    /// German message for the user. Nothing follows.
    Failed(String),
}

/// Dropping it stops the agent and everything it started.
pub struct Run {
    pub events: async_channel::Receiver<Event>,
    _stop: Stop,
}

/// Its own type, so that `events` can be moved out of a `Run`.
struct Stop(Option<Arc<Tree>>);

impl Drop for Stop {
    fn drop(&mut self) {
        if let Some(tree) = &self.0 {
            tree.stop();
        }
    }
}

impl Provider {
    pub const ALL: [Provider; 2] = [Provider::Claude, Provider::Codex];

    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude",
            Provider::Codex => "Codex",
        }
    }

    /// Model ids to offer, with their display names.
    pub fn models(self) -> Vec<(String, String)> {
        match self {
            // Aliases for the newest model of each size.
            Provider::Claude => [("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")]
                .map(|(id, name)| (id.to_owned(), name.to_owned()))
                .to_vec(),
            Provider::Codex => codex_models().unwrap_or_default(),
        }
    }
}

/// The list Codex keeps for its own model menu.
fn codex_models() -> Option<Vec<(String, String)>> {
    let folder = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(dirs::home_dir()?.join(".codex")))?;
    let cache: Value =
        serde_json::from_str(&std::fs::read_to_string(folder.join("models_cache.json")).ok()?)
            .ok()?;
    let mut models: Vec<_> = cache["models"]
        .as_array()?
        .iter()
        .filter(|model| model["visibility"] == "list")
        .collect();
    models.sort_by_key(|model| model["priority"].as_u64().unwrap_or(u64::MAX));
    let entry = |model: &&Value| {
        let id = model["slug"].as_str().filter(|id| !id.is_empty())?;
        Some((
            id.to_owned(),
            model["display_name"].as_str().unwrap_or(id).to_owned(),
        ))
    };
    Some(models.iter().filter_map(entry).take(6).collect())
}

/// How long a CLI may take to save its session after the reply is complete.
const GRACE: Duration = Duration::from_secs(3);

/// How a run ended according to the CLI, with its raw error text.
type End = Result<(), String>;

enum Failure {
    SessionGone,
    /// German message for the user.
    Other(String),
}

/// Returns at once, the work happens on its own thread.
pub fn run(mut request: Request) -> Run {
    let (sender, events) = async_channel::unbounded();
    let mut out = Output::new(sender);
    let tree = match Tree::new() {
        Ok(tree) => Arc::new(tree),
        Err(error) => {
            out.send(Event::Failed(request.provider.start_failed(&error)));
            return Run {
                events,
                _stop: Stop(None),
            };
        }
    };
    let stop = Stop(Some(tree.clone()));
    thread::spawn(move || {
        if !request.cwd.is_dir() {
            out.send(Event::Failed(format!(
                "Den Ordner {} gibt es nicht.",
                request.cwd.display()
            )));
            return;
        }
        out.activity("Denkt nach");
        let start = match request.provider {
            Provider::Claude => claude::run,
            Provider::Codex => codex::run,
        };
        let mut result = start(&request, &tree, &mut out);
        // The canvas is part of the prompt, so a new session can carry on.
        if matches!(result, Err(Failure::SessionGone))
            && request.session.take().is_some()
            && !tree.stopped()
        {
            result = start(&request, &tree, &mut out);
        }
        if let Err(failure) = result
            && !tree.stopped()
        {
            out.send(Event::Failed(match failure {
                Failure::SessionGone => request.provider.unknown_error(),
                Failure::Other(message) => message,
            }));
        }
    });
    Run {
        events,
        _stop: stop,
    }
}

/// The JSON messages a CLI prints, one per line. Anything else is skipped.
fn lines(pipe: Option<ChildStdout>) -> impl Iterator<Item = Value> {
    pipe.into_iter()
        .flat_map(|pipe| BufReader::new(pipe).split(b'\n').map_while(Result::ok))
        .filter_map(|line| serde_json::from_slice(&line).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::Instant;

    /// Feeds recorded lines to a reader and returns what the app would receive.
    pub fn events(
        sample: &str,
        mut read: impl FnMut(&Value, &mut Output) -> Option<End>,
    ) -> (Vec<Event>, Option<End>) {
        let (sender, receiver) = async_channel::unbounded();
        let mut out = Output::new(sender);
        let end = sample
            .lines()
            .find_map(|line| read(&serde_json::from_str(line).unwrap(), &mut out));
        drop(out);
        (
            std::iter::from_fn(|| receiver.try_recv().ok()).collect(),
            end,
        )
    }

    #[test]
    fn stopping_ends_nested_processes() {
        let tree = Tree::new().unwrap();
        let mut command = if cfg!(windows) {
            Command::new("cmd.exe")
        } else {
            Command::new("/bin/sh")
        };
        // The inner process inherits stdout, so the pipe only closes once both are gone.
        if cfg!(windows) {
            command.args(["/d", "/c", "echo {} & ping -n 30 127.0.0.1"]);
        } else {
            command.args(["-c", "echo {}; sleep 30; true"]);
        }
        let mut child = tree.spawn(&mut command).unwrap();
        let mut output = lines(child.stdout.take());
        assert!(output.next().is_some());
        let start = Instant::now();
        tree.stop();
        assert!(output.next().is_none());
        child.wait().unwrap();
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}

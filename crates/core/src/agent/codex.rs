use super::output::Output;
use super::process::{Tree, drain};
use super::{End, Event, Failure, GRACE, Provider, Request, lines};
use serde_json::{Map, Value, json};
use std::io::{self, Write};
use std::path::Path;
use std::process::ChildStdin;

const ME: Provider = Provider::Codex;

/// Parts of Codex that would act outside of the canvas or slow down the start.
const DISABLED: [&str; 10] = [
    "apps",
    "plugins",
    "hooks",
    "multi_agent",
    "goals",
    "memories",
    "browser_use",
    "computer_use",
    "tool_suggest",
    "workspace_dependencies",
];

const NOTES: &str = "

# Notes for Codex

- Agentix shows your tool calls by itself. Never send progress updates or preambles, only the finished blocks.
- After generating an image, show it with an image block whose src is the absolute path of the saved file.
";

pub fn run(request: &Request, tree: &Tree, out: &mut Output) -> Result<(), Failure> {
    let mut command = ME.command().ok_or_else(|| Failure::Other(ME.missing()))?;
    command.current_dir(&request.cwd).arg("app-server");
    for feature in DISABLED {
        command.args(["--disable", feature]);
    }
    let mut child = tree
        .spawn(&mut command)
        .map_err(|error| Failure::Other(ME.start_failed(&error)))?;
    let errors = child.stderr.take().map(drain);
    let output = child.stdout.take();
    let end = child.stdin.as_mut().and_then(|input| {
        let mut client = Client {
            request,
            input,
            thread: String::new(),
            commentary: None,
            images: Vec::new(),
        };
        // A failed write means Codex already exited, which stderr explains.
        client.start().ok()?;
        lines(output).find_map(|value| client.read(&value, out).unwrap_or(Some(Err(String::new()))))
    });
    if let Some(Ok(())) = end {
        tree.finish();
        out.send(Event::Done);
        tree.close(&mut child, GRACE);
        return Ok(());
    }
    tree.close(&mut child, GRACE);
    let errors = errors
        .and_then(|errors| errors.join().ok())
        .unwrap_or_default();
    // The log on stderr also holds harmless warnings, so the protocol's own error comes first.
    let known = match end {
        Some(Err(raw)) => ME.explain(&raw),
        _ => None,
    };
    Err(Failure::Other(
        known
            .or_else(|| ME.explain(&errors))
            .unwrap_or_else(|| ME.unknown_error()),
    ))
}

struct Client<'a, W = &'a mut ChildStdin> {
    request: &'a Request,
    input: W,
    thread: String,
    /// The message being written is a progress update, held back until it is complete.
    commentary: Option<String>,
    /// Generated files the agent has not shown yet.
    images: Vec<String>,
}

// Ids of our requests.
const INITIALIZE: u64 = 1;
const CONFIG: u64 = 2;
const RESUME: u64 = 3;
const START: u64 = 4;
const TURN: u64 = 5;

impl<W: Write> Client<'_, W> {
    fn send(&mut self, message: Value) -> io::Result<()> {
        writeln!(self.input, "{message}")?;
        self.input.flush()
    }

    fn start(&mut self) -> io::Result<()> {
        let client =
            json!({"name":"agentix","title":"Agentix","version":env!("CARGO_PKG_VERSION")});
        self.send(json!({"id":INITIALIZE,"method":"initialize","params":{"clientInfo":client}}))
    }

    fn open_thread(&mut self, config: &Value, session: Option<&str>) -> io::Result<()> {
        // Set per thread, so that the user's own configuration stays as it is.
        let mut overrides = Map::new();
        overrides.insert("web_search".into(), json!("live"));
        overrides.insert("notify".into(), json!([]));
        overrides.insert("project_doc_max_bytes".into(), json!(0));
        overrides.insert("skills.include_instructions".into(), json!(false));
        for server in config["mcp_servers"]
            .as_object()
            .into_iter()
            .flat_map(Map::keys)
        {
            overrides.insert(format!("mcp_servers.{server}.enabled"), json!(false));
        }
        let mut params = json!({
            "cwd": self.request.cwd,
            "sandbox": "read-only",
            "approvalPolicy": "never",
            "developerInstructions": format!("{}{NOTES}", self.request.system),
            "config": overrides,
        });
        if let Some(model) = &self.request.model {
            params["model"] = json!(model);
        }
        match session {
            Some(id) => {
                params["threadId"] = json!(id);
                params["excludeTurns"] = json!(true);
                self.send(json!({"id":RESUME,"method":"thread/resume","params":params}))
            }
            None => self.send(json!({"id":START,"method":"thread/start","params":params})),
        }
    }

    /// Handles one message. Returns how the run ended, with the raw error.
    fn read(&mut self, value: &Value, out: &mut Output) -> io::Result<Option<End>> {
        if let Some(method) = value["method"].as_str() {
            if let Some(id) = value.get("id") {
                // Codex asks for something, but there is nobody to answer.
                self.send(json!({"id":id,"error":{"code":-32601,"message":"Not supported"}}))?;
                return Ok(None);
            }
            let params = &value["params"];
            let other = params["threadId"]
                .as_str()
                .is_some_and(|id| id != self.thread);
            return Ok(if other {
                None
            } else {
                self.notified(method, params, out)
            });
        }
        let Some(id) = value["id"].as_u64() else {
            return Ok(None);
        };
        if let Some(error) = value.get("error") {
            match id {
                // The canvas is part of the prompt, so a new thread can carry on.
                RESUME => self.open_thread(&Value::Null, None)?,
                CONFIG => self.open_thread(&Value::Null, self.request.session.as_deref())?,
                _ => return Ok(Some(Err(error.to_string()))),
            }
            return Ok(None);
        }
        let result = &value["result"];
        match id {
            INITIALIZE => {
                self.send(json!({"method":"initialized"}))?;
                self.send(
                    json!({"id":CONFIG,"method":"config/read","params":{"includeLayers":false}}),
                )?;
            }
            CONFIG => self.open_thread(&result["config"], self.request.session.as_deref())?,
            RESUME | START => {
                self.thread = result["thread"]["id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                out.send(Event::Session(self.thread.clone()));
                let input = json!([{"type":"text","text":self.request.prompt}]);
                self.send(json!({"id":TURN,"method":"turn/start","params":{"threadId":self.thread,"input":input}}))?;
            }
            _ => {}
        }
        Ok(None)
    }

    fn notified(&mut self, method: &str, params: &Value, out: &mut Output) -> Option<End> {
        let item = &params["item"];
        let text = |value: &Value, key: &str| value[key].as_str().unwrap_or_default().to_owned();
        match (method, item["type"].as_str()) {
            ("item/started", Some("agentMessage")) => {
                self.commentary = (item["phase"] == "commentary").then(String::new);
                if self.commentary.is_none() {
                    out.new_message();
                }
            }
            ("item/agentMessage/delta", _) => match &mut self.commentary {
                Some(held) => held.push_str(params["delta"].as_str()?),
                None => out.text(params["delta"].as_str()?),
            },
            ("item/completed", Some("agentMessage")) => {
                // Blocks count wherever they come from, chatter does not.
                if let Some(held) = self.commentary.take()
                    && held.lines().any(|line| line.trim_start().starts_with('<'))
                {
                    out.new_message();
                    out.text(&held);
                }
            }
            ("item/started", Some("reasoning")) => out.activity("Denkt nach"),
            ("item/started" | "item/completed", Some("webSearch")) => {
                let action = &item["action"];
                match action["type"].as_str() {
                    Some("openPage" | "findInPage") => out.reads_page(&text(action, "url")),
                    _ => {
                        let query = Some(text(item, "query"))
                            .filter(|query| !query.is_empty())
                            .unwrap_or_else(|| text(action, "query"));
                        // The query is only known at the end. It then stays until the next one.
                        if !query.is_empty() {
                            out.activity_with("Sucht im Web:", &query);
                        } else if !out.activity.starts_with("Sucht im Web") {
                            out.activity("Sucht im Web");
                        }
                    }
                }
            }
            ("item/started", Some("commandExecution")) => {
                let action = &item["commandActions"][0];
                match action["type"].as_str() {
                    Some("read") => out.reads_file(&text(action, "name")),
                    Some("search") => {
                        out.activity_with("Durchsucht Dateien:", &text(action, "query"))
                    }
                    _ => out.activity("Durchsucht Dateien"),
                }
            }
            ("item/started", Some("imageView")) => out.reads_file(&text(item, "path")),
            ("item/started", Some("imageGeneration")) => out.activity("Zeichnet ein Bild"),
            ("item/completed", Some("imageGeneration")) => self
                .images
                .extend(item["savedPath"].as_str().map(str::to_owned)),
            ("item/completed", Some("commandExecution" | "imageView")) => {
                out.activity("Denkt nach")
            }
            ("error", _) if params["willRetry"] == true => out.activity("Verbindet sich neu"),
            ("turn/completed", _) => {
                let turn = &params["turn"];
                if turn["status"] != "completed" {
                    return Some(Err(turn["error"].to_string()));
                }
                self.show_images(out);
                return Some(Ok(()));
            }
            _ => {}
        }
        None
    }

    /// Adds blocks for generated images the agent did not place itself.
    fn show_images(&mut self, out: &mut Output) {
        for path in std::mem::take(&mut self.images) {
            let stem = Path::new(&path)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            if !out.text.contains(&stem) {
                out.new_message();
                out.text(&format!(
                    "<block id=\"bild-{stem}\" type=\"image\">\n{}\n</block>\n",
                    json!({"src":path,"alt":""})
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::events;
    use super::*;

    fn replay(sample: &str, session: Option<&str>) -> (Vec<Event>, Option<End>, String) {
        let request = Request {
            provider: ME,
            model: None,
            system: "S".into(),
            prompt: "P".into(),
            session: session.map(str::to_owned),
            cwd: "C:/x".into(),
        };
        let mut input = Vec::new();
        let mut client = Client {
            request: &request,
            input: &mut input,
            thread: String::new(),
            commentary: None,
            images: Vec::new(),
        };
        let (events, end) = events(sample, |value, out| client.read(value, out).unwrap());
        (events, end, String::from_utf8(input).unwrap())
    }

    fn text(events: &[Event]) -> String {
        events
            .iter()
            .filter_map(|event| match event {
                Event::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn reads_a_recorded_run() {
        let (events, end, sent) = replay(include_str!("samples/codex.jsonl"), None);
        assert_eq!(
            events[0],
            Event::Session("01a2c298-bf6e-77d0-873c-4e83d9fe177d".into())
        );
        assert!(events.contains(&Event::Activity("Durchsucht Dateien".into())));
        let text = text(&events);
        assert!(
            text.starts_with("<canvas title=\"Daten im Überblick\"/>\n<block id=\"status\""),
            "{text}"
        );
        assert!(
            text.contains("</block>\n<remove id=\"status\"/>\n<block id=\"umsatz\" type=\"chart\"")
        );
        assert_eq!(end, Some(Ok(())));
        assert!(
            sent.contains(r#""mcp_servers.node_repl.enabled":false"#)
                && sent.contains(r#""sandbox":"read-only""#)
        );
    }

    #[test]
    fn starts_over_when_the_session_is_gone() {
        let sample = r#"{"id":2,"result":{"config":{}}}
{"id":3,"error":{"code":-32600,"message":"no rollout found for thread id x"}}
{"id":4,"result":{"thread":{"id":"new"}}}"#;
        let (events, end, sent) = replay(sample, Some("x"));
        let methods: Vec<_> = sent
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap()["method"].clone())
            .collect();
        assert_eq!(methods, ["thread/resume", "thread/start", "turn/start"]);
        assert_eq!((events, end), (vec![Event::Session("new".into())], None));
    }

    #[test]
    fn hides_chatter_and_shows_images() {
        let sample = r#"{"method":"item/started","params":{"item":{"type":"agentMessage","phase":"commentary"}}}
{"method":"item/agentMessage/delta","params":{"delta":"Ich suche jetzt."}}
{"method":"item/completed","params":{"item":{"type":"agentMessage"}}}
{"method":"item/completed","params":{"item":{"type":"webSearch","query":"Wetter  Berlin","action":{"type":"search"}}}}
{"method":"item/completed","params":{"item":{"type":"imageGeneration","savedPath":"C:\\x\\exec-1.png"}}}
{"method":"item/agentMessage/delta","params":{"threadId":"child","delta":"fremd"}}
{"method":"turn/completed","params":{"turn":{"status":"completed"}}}"#;
        let (events, end, _) = replay(sample, None);
        assert_eq!(
            events[0],
            Event::Activity("Sucht im Web: Wetter Berlin".into())
        );
        assert_eq!(
            text(&events),
            "<block id=\"bild-exec-1\" type=\"image\">\n{\"src\":\"C:\\\\x\\\\exec-1.png\",\"alt\":\"\"}\n</block>\n"
        );
        assert_eq!(end, Some(Ok(())));
    }

    #[test]
    fn explains_errors() {
        let (_, end, _) = replay(
            r#"{"method":"turn/completed","params":{"turn":{"status":"failed","error":{"message":"x","codexErrorInfo":"usageLimitExceeded"}}}}"#,
            None,
        );
        let Some(Err(raw)) = end else { panic!() };
        assert!(ME.explain(&raw).unwrap().contains("Nutzungslimit"));
    }
}

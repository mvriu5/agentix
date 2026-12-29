use super::output::Output;
use super::process::{Tree, drain};
use super::{End, Event, Failure, GRACE, Inbox, Input, Provider, Request};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::path::PathBuf;
use std::{env, fs, io};

const ME: Provider = Provider::Claude;

pub(super) fn run(
    request: &Request,
    tree: &Tree,
    out: &mut Output,
    inbox: &mut Inbox,
) -> Result<(), Failure> {
    let system = system_file(&request.system).map_err(|_| {
        Failure::Other("Agentix kann keine Dateien im Cache-Ordner anlegen.".into())
    })?;
    let mut command = ME.command().ok_or_else(|| Failure::Other(ME.missing()))?;
    command
        .current_dir(&request.cwd)
        .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
    command.args([
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--replay-user-messages",
    ]);
    command.args([
        "--setting-sources",
        "",
        "--strict-mcp-config",
        "--disable-slash-commands",
    ]);
    // In this mode everything outside of `cwd` is refused unless it is allowed here.
    command.args([
        "--permission-mode",
        "dontAsk",
        "--tools",
        "WebSearch,WebFetch,Read,Glob,Grep",
        "--allowedTools",
        "WebSearch,WebFetch",
    ]);
    command.arg("--system-prompt-file").arg(system);
    if let Some(model) = &request.model {
        command.args(["--model", model]);
    }
    if let Some(effort) = &request.effort {
        command.args(["--effort", effort]);
    }
    if let Some(session) = &request.session {
        command.args(["--resume", session]);
    }

    let mut child = tree
        .spawn(&mut command)
        .map_err(|error| Failure::Other(ME.start_failed(&error)))?;
    let errors = child.stderr.take().map(drain);
    inbox.read(child.stdout.take());
    let mut pipe = child.stdin.take();
    if let Some(input) = pipe.as_mut() {
        let _ = write_images(input, &request.prompt, &request.images);
    }
    let mut session = None;
    let mut end = None;
    let mut sent = false;
    let mut pending = VecDeque::new();
    let mut closed = false;
    while let Ok(input) = inbox.receiver.recv() {
        match input {
            Input::Closed => {
                closed = true;
                break;
            }
            Input::Follow(text) => inbox.waiting.push_back(text),
            Input::Output(value) => {
                if let Some(text) = echoed(&value)
                    && pending.front().is_some_and(|p: &String| p == text)
                {
                    pending.pop_front();
                    out.send(Event::Steered);
                }
                if let Some(result) = read(&value, &mut session, out) {
                    let done = result.is_err() || !sent;
                    end = Some(result);
                    // A follow-up may produce its own response after this result.
                    // EOF asks Claude to drain all input before exiting.
                    drop(pipe.take());
                    if done {
                        break;
                    }
                }
            }
        }
        if session.is_some()
            && let Some(input) = pipe.as_mut()
        {
            while let Some(text) = inbox.waiting.pop_front() {
                if write_prompt(input, &text).is_err() {
                    drop(pipe.take());
                    break;
                }
                sent = true;
                pending.push_back(text);
            }
        }
    }
    drop(pipe);
    if let Some(Ok(())) = end {
        tree.finish();
        out.send(Event::Done);
        tree.close(&mut child, GRACE);
        return Ok(());
    }
    // Without a result the process is about to exit, and stderr says why.
    tree.close(&mut child, GRACE);
    let errors = errors
        .and_then(|errors| errors.join().ok())
        .unwrap_or_default();
    let raw = match end {
        Some(Err(raw)) => raw + "\n" + &errors,
        _ => errors,
    };
    if !sent && raw.to_ascii_lowercase().contains("no conversation found") {
        // The retry reuses this inbox. Consume the old reader's EOF first.
        if !closed {
            while let Ok(input) = inbox.receiver.recv() {
                match input {
                    Input::Follow(text) => inbox.waiting.push_back(text),
                    Input::Closed => break,
                    Input::Output(_) => {}
                }
            }
        }
        return Err(Failure::SessionGone);
    }
    Err(Failure::Other(
        ME.explain(&raw).unwrap_or_else(|| ME.unknown_error()),
    ))
}

fn write_prompt(input: &mut impl Write, text: &str) -> io::Result<()> {
    write_images(input, text, &[])
}
fn write_images(input: &mut impl Write, text: &str, images: &[String]) -> io::Result<()> {
    let mut content = vec![json!({"type":"text","text":text})];
    for image in images {
        if let Some((mime, data)) = image
            .strip_prefix("data:")
            .and_then(|v| v.split_once(";base64,"))
        {
            content.push(
                json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}}),
            );
        }
    }
    let message = json!({"type":"user","message":{"role":"user","content":content}});
    writeln!(input, "{message}")?;
    input.flush()
}

fn echoed(value: &Value) -> Option<&str> {
    if value["type"] != "user" || !value["parent_tool_use_id"].is_null() {
        return None;
    }
    let content = &value["message"]["content"];
    if let Some(text) = content.as_str() {
        return Some(text);
    }
    let [part] = content.as_array()?.as_slice() else {
        return None;
    };
    part["text"].as_str()
}

/// A file, because the command line is limited to 32k characters on Windows.
fn system_file(system: &str) -> io::Result<PathBuf> {
    let mut hash = DefaultHasher::new();
    system.hash(&mut hash);
    let folder = dirs::cache_dir()
        .unwrap_or_else(env::temp_dir)
        .join("Agentix");
    let path = folder.join(format!("system-{:016x}.md", hash.finish()));
    if fs::read_to_string(&path).ok().as_deref() != Some(system) {
        fs::create_dir_all(&folder)?;
        fs::write(&path, system)?;
    }
    Ok(path)
}

/// Handles one line of output. Returns how the run ended, with the raw error.
fn read(value: &Value, session: &mut Option<String>, out: &mut Output) -> Option<End> {
    if !value["parent_tool_use_id"].is_null() {
        return None;
    }
    if let Some(limits) = value["rate_limits"].as_object() {
        for key in ["five_hour", "seven_day"] {
            if let Some(mut item) = limits.get(key).filter(|v| v.is_object()).cloned() {
                item["rateLimitType"] = serde_json::json!(key);
                if let Some(window) = super::account::claude_window(&item) {
                    out.send(Event::ClaudeWindow(window));
                }
            }
        }
    }
    match value["type"].as_str()? {
        "system" => match value["subtype"].as_str()? {
            "init" => {
                let id = value["session_id"].as_str()?;
                if session.as_deref() != Some(id) {
                    *session = Some(id.to_owned());
                    out.send(Event::Session(id.to_owned()));
                }
            }
            "api_retry" => out.activity("Verbindet sich neu"),
            "status" if value["status"] == "compacting" => {
                out.activity("Fasst den Verlauf zusammen")
            }
            _ => {}
        },
        "stream_event" => {
            let event = &value["event"];
            match (
                event["type"].as_str()?,
                event["content_block"]["type"].as_str(),
                event["delta"]["type"].as_str(),
            ) {
                ("content_block_start", Some("text"), _) => {
                    out.new_message();
                    out.text(event["content_block"]["text"].as_str()?);
                }
                ("content_block_start", Some("thinking"), _) => out.activity("Denkt nach"),
                ("content_block_delta", _, Some("text_delta")) => {
                    out.text(event["delta"]["text"].as_str()?)
                }
                _ => {}
            }
        }
        // Tool calls with their complete input. The text was already streamed.
        "assistant" => {
            for part in value["message"]["content"].as_array()? {
                if part["type"] == "tool_use" {
                    let input = |key: &str| part["input"][key].as_str().unwrap_or_default();
                    match part["name"].as_str()? {
                        "WebSearch" => out.activity_with("Sucht im Web:", input("query")),
                        "WebFetch" => out.reads_page(input("url")),
                        "Read" => out.reads_file(input("file_path")),
                        "Glob" | "Grep" => {
                            out.activity_with("Durchsucht Dateien:", input("pattern"))
                        }
                        _ => out.activity("Arbeitet"),
                    }
                }
            }
        }
        "user" => out.activity("Denkt nach"),
        "rate_limit_event" => {
            if let Some(window) = super::account::claude_window(&value["rate_limit_info"]) {
                out.send(Event::ClaudeWindow(window));
            }
        }
        "result" => {
            let tokens = [
                "input_tokens",
                "output_tokens",
                "cache_creation_input_tokens",
                "cache_read_input_tokens",
            ]
            .iter()
            .filter_map(|k| value["usage"][*k].as_u64())
            .fold(0u64, u64::saturating_add);
            if tokens > 0 {
                out.send(Event::ClaudeTokens(tokens));
            }
            if value["is_error"] != false {
                return Some(Err(format!(
                    "{}\n{}\n{}",
                    value["subtype"], value["errors"], value["result"]
                )));
            }
            if out.text.is_empty() {
                out.text(value["result"].as_str().unwrap_or_default());
            }
            return Some(Ok(()));
        }
        _ => {}
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::tests::events;
    use super::*;

    #[test]
    fn only_a_top_level_prompt_echo_can_confirm_delivery() {
        let mut bytes = Vec::new();
        write_prompt(&mut bytes, "Ergänzung\nZeile 2").unwrap();
        let mut message: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(echoed(&message), Some("Ergänzung\nZeile 2"));
        message["parent_tool_use_id"] = json!("t");
        assert_eq!(echoed(&message), None);
        assert_eq!(
            echoed(&json!({"type":"user","message":{"content":"hi"}})),
            Some("hi")
        );
        assert_eq!(
            echoed(
                &json!({"type":"user","message":{"content":[{"type":"tool_result","content":"hi"}]}})
            ),
            None
        );
    }

    fn replay(sample: &str) -> (Vec<Event>, Option<End>) {
        let mut session = None;
        events(sample, |value, out| read(value, &mut session, out))
    }

    #[test]
    fn reads_a_recorded_run() {
        let (events, end) = replay(include_str!("samples/claude.jsonl"));
        let activity = |text: &str| Event::Activity(text.into());
        assert_eq!(
            events[..6],
            [
                Event::Session("a140af82-b1f0-4e6b-8458-2fcf047c24bc".into()),
                activity("Durchsucht Dateien: **/daten.csv"),
                activity("Denkt nach"),
                activity("Liest daten.csv"),
                activity("Denkt nach"),
                activity("Schreibt"),
            ]
        );
        let text: String = events
            .iter()
            .filter_map(|event| match event {
                Event::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            text.starts_with("<canvas title=\"Umsatz aus daten.csv\"/>\n<block")
                && text.ends_with("}\n</block>")
        );
        assert_eq!(end, Some(Ok(())));
    }

    #[test]
    fn explains_errors() {
        let (_, end) = replay(
            r#"{"type":"result","subtype":"success","is_error":true,"result":"You've hit your limit · resets 3pm"}"#,
        );
        let Some(Err(raw)) = end else { panic!() };
        assert!(ME.explain(&raw).unwrap().contains("Nutzungslimit"));
    }
}

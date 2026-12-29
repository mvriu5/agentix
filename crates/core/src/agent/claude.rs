use super::output::Output;
use super::process::{Tree, drain};
use super::{End, Event, Failure, GRACE, Provider, Request, lines};
use serde_json::{Value, json};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::path::PathBuf;
use std::{env, fs, io};

const ME: Provider = Provider::Claude;

pub fn run(request: &Request, tree: &Tree, out: &mut Output) -> Result<(), Failure> {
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
    if let Some(session) = &request.session {
        command.args(["--resume", session]);
    }

    let mut child = tree
        .spawn(&mut command)
        .map_err(|error| Failure::Other(ME.start_failed(&error)))?;
    let errors = child.stderr.take().map(drain);
    // Closing the input tells Claude to exit after this one message. A failed
    // write means it already exited, which its output explains better.
    if let Some(mut input) = child.stdin.take() {
        let message = json!({"type":"user","message":{"role":"user","content":[{"type":"text","text":request.prompt}]}});
        let _ = writeln!(input, "{message}");
    }

    let mut session = None;
    let mut end = None;
    for value in lines(child.stdout.take()) {
        end = read(&value, &mut session, out);
        if end.is_some() {
            break;
        }
    }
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
    if raw.to_ascii_lowercase().contains("no conversation found") {
        return Err(Failure::SessionGone);
    }
    Err(Failure::Other(
        ME.explain(&raw).unwrap_or_else(|| ME.unknown_error()),
    ))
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
        "result" => {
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

//! `cargo run -p agentix-core --example ask -- claude "Frage"`
//!
//! Prints the events of one reply and the canvas it leaves behind. Options:
//! `--model <id>`, `--cwd <folder>`, `--stop <seconds>` to cancel the run, and
//! `--state <file>` to continue the canvas and session of an earlier call.

use agentix_core::agent::{self, Event, Provider, Request};
use agentix_core::model::Canvas;
use agentix_core::protocol::Parser;
use std::error::Error;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

fn main() -> Result<(), Box<dyn Error>> {
    let (mut model, mut cwd, mut stop, mut state) = (None, env::current_dir()?, None, None);
    let mut words = Vec::new();
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => model = args.next(),
            "--cwd" => cwd = args.next().ok_or("--cwd needs a folder")?.into(),
            "--stop" => {
                stop = Some(Duration::from_secs_f32(
                    args.next().ok_or("--stop needs seconds")?.parse()?,
                ))
            }
            "--state" => state = args.next(),
            _ => words.push(arg),
        }
    }
    let provider = match words.first().map(String::as_str) {
        Some("claude") => Provider::Claude,
        Some("codex") => Provider::Codex,
        _ => return Err("usage: ask <claude|codex> [question]".into()),
    };
    if words.len() < 2 {
        println!("{:?}\n{:#?}", provider.status(), provider.models());
        return Ok(());
    }

    let saved = state
        .as_ref()
        .and_then(|path| fs::read_to_string(path).ok());
    let (mut canvas, mut session): (Canvas, Option<String>) = match saved {
        Some(json) => serde_json::from_str(&json)?,
        None => Default::default(),
    };
    let start = Instant::now();
    let run = agent::run(Request {
        images: vec![],
        provider,
        model,
        effort: None,
        system: agentix_core::GUIDE.into(),
        prompt: format!("{}\n\n{}", canvas.describe(&[]), words[1..].join(" ")),
        session: session.clone(),
        cwd,
    });
    let events = run.events.clone();
    let mut run = Some(run);
    let mut parser = Parser::default();
    loop {
        if stop.is_some_and(|stop| start.elapsed() > stop) && run.take().is_some() {
            println!("{:6.2} stopped", start.elapsed().as_secs_f32());
        }
        let event = match events.try_recv() {
            Ok(event) => event,
            Err(async_channel::TryRecvError::Empty) => {
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            Err(async_channel::TryRecvError::Closed) => break,
        };
        println!("{:6.2} {event:?}", start.elapsed().as_secs_f32());
        match event {
            Event::Session(id) => session = Some(id),
            Event::Text(text) => parser
                .feed(&text)
                .into_iter()
                .for_each(|op| drop(canvas.apply(op))),
            _ => {}
        }
    }
    println!("{:6.2} end", start.elapsed().as_secs_f32());
    parser
        .finish()
        .into_iter()
        .for_each(|op| drop(canvas.apply(op)));
    println!("\n{}", canvas.describe(&[]));
    if let Some(path) = state {
        fs::write(path, serde_json::to_string(&(canvas, session))?)?;
    }
    Ok(())
}

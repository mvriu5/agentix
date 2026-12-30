//! Brings the app into a given state, to look at it without a mouse.
//! `AGENTIX_STATE` is a list like `send=Hallo;wait=3;select=a,b;menu`.

use crate::{
    board::{Board, Failure, Message},
    canvas::CanvasView,
    shell::Shell,
};
use gpui::{
    App, Context, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, Window, point, px, size,
};
use std::time::Duration;

pub fn prepare(window: &mut Window, cx: &mut Context<Shell>) {
    let Ok(state) = std::env::var("AGENTIX_STATE") else {
        return;
    };
    cx.spawn_in(window, async move |shell, cx| {
        for step in state.split(';') {
            let (name, value) = step.split_once('=').unwrap_or((step, ""));
            if name == "wait" {
                let time = Duration::from_secs_f32(value.parse().unwrap_or(1.));
                cx.background_executor().timer(time).await;
                continue;
            }
            let _ = shell.update_in(cx, |shell, window, cx| run(shell, name, value, window, cx));
        }
    })
    .detach();
}

fn run(shell: &mut Shell, name: &str, value: &str, window: &mut Window, cx: &mut Context<Shell>) {
    let (board, canvas, input) = (&shell.board, &shell.canvas, &shell.input);
    match name {
        "send" => board.update(cx, |board, cx| board.send(value.into(), cx)),
        "stop" => board.update(cx, Board::stop),
        "undo" => board.update(cx, Board::undo),
        "redo" => board.update(cx, Board::redo),
        "select" => board.update(cx, |board, cx| {
            for id in value.split(',') {
                board.select(id, true, cx);
            }
        }),
        "error" => board.update(cx, |board, cx| {
            let message = Message {
                target: None,
                ink: Default::default(),
                images: vec![],
                text: "Nochmal".into(),
                selected: vec![],
            };
            board.failure = Some(Failure {
                text: value.into(),
                message: Some(message),
            });
            cx.notify();
        }),
        "hover" => canvas.update(cx, |canvas, cx| canvas.hover(value.into(), cx)),
        "zoom" => canvas.update(cx, |canvas, cx| canvas.zoom_step(value != "out", cx)),
        "zoom-reset" => canvas.update(cx, CanvasView::zoom_reset),
        "type" => input.update(cx, |input, cx| {
            input.set_text(&value.replace("\\n", "\n"), cx);
        }),
        "all" => input.update(cx, |input, cx| input.select_everything(cx)),
        "new" => shell.open(None, window, cx),
        "menu" => shell.toggle_canvases(window, cx),
        "rename" | "delete" => shell.debug_row(name, window, cx),
        "agents" => shell.toggle_agents(cx),
        // Steps like `mouse=100,200-300,400`, inside this window only. A `+` keeps it pressed.
        "mouse" => {
            let script = value.to_owned();
            window.defer(cx, move |window, cx| play(&script, window, cx));
        }
        "size" => {
            if let Some((w, h)) = value.split_once('x') {
                let side = |side: &str| px(side.parse().unwrap_or(800.));
                window.resize(size(side(w), side(h)));
            }
        }
        _ => eprintln!("Unbekannter Schritt: {name}"),
    }
}

fn play(script: &str, window: &mut Window, cx: &mut App) {
    let button = MouseButton::Left;
    let place = |text: &str| -> Point<Pixels> {
        let (x, y) = text.split_once(',').unwrap_or(("0", "0"));
        point(px(x.parse().unwrap_or(0.)), px(y.parse().unwrap_or(0.)))
    };
    let step = |position, pressed_button, window: &mut Window, cx: &mut App| {
        let event = MouseMoveEvent {
            position,
            pressed_button,
            modifiers: Modifiers::none(),
        };
        window.dispatch_event(PlatformInput::MouseMove(event), cx);
        window.draw(cx).clear(cx);
    };
    let mut places = script.trim_end_matches('+').split('-').map(place);
    let Some(from) = places.next() else { return };
    step(from, None, window, cx);
    let Some(to) = places.next() else { return };
    let down = MouseDownEvent {
        button,
        position: from,
        modifiers: Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    };
    window.dispatch_event(PlatformInput::MouseDown(down), cx);
    window.draw(cx).clear(cx);
    for part in 1..=4 {
        let position = from + (to - from) * (part as f32 / 4.);
        step(position, Some(button), window, cx);
    }
    if !script.ends_with('+') {
        let up = MouseUpEvent {
            button,
            position: to,
            modifiers: Modifiers::none(),
            click_count: 1,
        };
        window.dispatch_event(PlatformInput::MouseUp(up), cx);
        window.draw(cx).clear(cx);
    }
}

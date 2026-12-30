// Without this a release build opens a console next to the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod board;
mod browser;
mod camera;
mod canvas;
mod choices;
mod composer;
#[cfg(debug_assertions)]
mod debug;
#[cfg(windows)]
mod dictation;
mod export;
mod history;
mod icons;
mod input;
mod layout;
mod menus;
mod prefs;
mod profiles;
mod shell;
mod smart;
mod source;
mod store;
mod studio;
mod titlebar;
mod ui;
mod workbench;

use gpui::{
    App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, point, px, size,
};
use shell::Shell;
use std::{borrow::Cow, sync::Arc};
use store::{Placement, Store};

const MIN_SIZE: (f32, f32) = (560., 420.);

fn main() {
    let store = Arc::new(Store::open());
    let app = gpui_platform::application().with_assets(icons::Icons);
    app.run(move |cx: &mut App| {
        let fonts: [&'static [u8]; 4] = [
            include_bytes!("../fonts/Geist400.ttf"),
            include_bytes!("../fonts/Geist500.ttf"),
            include_bytes!("../fonts/Geist600.ttf"),
            include_bytes!("../fonts/GeistMono400.ttf"),
        ];
        if let Err(error) = cx.text_system().add_fonts(fonts.map(Cow::Borrowed).into()) {
            eprintln!("Schrift nicht geladen: {error}");
        }
        input::bind_keys(cx);
        shell::bind_keys(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let settings = store.settings();
        agentix_blocks::theme::set_dark(settings.dark_mode);
        let options = WindowOptions {
            window_bounds: Some(window_bounds(settings.window, cx)),
            window_min_size: Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1))),
            titlebar: Some(TitlebarOptions {
                title: Some("Agentix".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                let mut shell = Shell::new(store, window, cx);
                #[cfg(any(windows, target_os = "macos"))]
                shell.welcome(cx);
                shell.prefs.update(cx, |prefs, cx| prefs.refresh(cx));
                #[cfg(debug_assertions)]
                debug::prepare(window, cx);
                shell
            })
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

/// Where the window was last time, if that is still on a screen.
fn window_bounds(saved: Option<Placement>, cx: &App) -> WindowBounds {
    let Some(saved) = saved else {
        return WindowBounds::centered(None, size(px(1280.), px(840.)), cx);
    };
    let (width, height) = (saved.width.max(MIN_SIZE.0), saved.height.max(MIN_SIZE.1));
    let bounds = Bounds::new(point(px(saved.x), px(saved.y)), size(px(width), px(height)));
    let displays = cx.displays();
    let mut areas = displays.iter().map(|display| display.bounds());
    if !areas.any(|area| area.contains(&bounds.center())) {
        return WindowBounds::centered(None, bounds.size, cx);
    }
    if saved.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

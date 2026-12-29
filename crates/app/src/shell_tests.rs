//! The whole window with simulated mouse and keyboard.

use super::*;
use crate::store::{Document, Settings, tests::Temp};
use agentix_core::model::{Block, Canvas, Width};
use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, size};

struct Window {
    shell: Entity<Shell>,
    // Last, so the folder goes after everything that uses it.
    _temp: Temp,
}

/// Opens a canvas with two charts next to each other and a text below.
fn open(cx: &mut TestAppContext) -> (Window, &mut VisualTestContext) {
    let temp = Temp::new();
    let store = Arc::new(temp.store());
    let block = |id: &str, width| Block {
        id: id.into(),
        title: Some(id.to_uppercase()),
        width,
        body: "Inhalt".into(),
        ..Default::default()
    };
    let document = Document {
        canvas: Canvas {
            title: Some("Test".into()),
            blocks: vec![block("a", Width::Half), block("b", Width::Half), block("c", Width::Full)],
        },
        ..Default::default()
    };
    store.save("1", store.version(), &document).unwrap();
    let settings = Settings {
        last: Some("1".into()),
        ..Default::default()
    };
    store.save_settings(store.version(), &settings).unwrap();
    cx.update(|cx| {
        input::bind_keys(cx);
        bind_keys(cx);
        cx.set_reduce_motion(true);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(store, window, cx));
    cx.simulate_resize(size(px(1296.), px(900.)));
    cx.run_until_parked();
    (Window { shell, _temp: temp }, cx)
}

/// At this window size the zoom is 100 % and the column starts at 48 px.
fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(48. + x), px(TITLEBAR + 28. + y))
}

impl Window {
    fn board<R>(&self, cx: &mut VisualTestContext, read: impl FnOnce(&Board) -> R) -> R {
        self.shell.read_with(cx, |shell, cx| read(shell.board.read(cx)))
    }
    fn selected(&self, cx: &mut VisualTestContext) -> Vec<String> {
        self.board(cx, |board| board.selected.clone())
    }
    fn pin(&self, id: &str, cx: &mut VisualTestContext) -> Option<(f32, f32, Option<f32>)> {
        let pin = self.board(cx, |board| board.block(id).unwrap().pin);
        pin.map(|pin| (pin.x, pin.y, pin.w))
    }
    fn text(&self, cx: &mut VisualTestContext) -> String {
        self.shell.read_with(cx, |shell, cx| shell.input.read(cx).text().to_owned())
    }
}

fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
    let none = Modifiers::none();
    cx.simulate_mouse_move(from, None, none);
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    cx.simulate_mouse_move(to, MouseButton::Left, none);
    cx.simulate_mouse_up(to, MouseButton::Left, none);
}

#[gpui::test]
fn clicks_select_blocks(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    cx.simulate_click(at(20., 20.), Modifiers::none());
    assert_eq!(t.selected(cx), ["a"]);
    cx.simulate_click(at(700., 20.), Modifiers::control());
    assert_eq!(t.selected(cx), ["a", "b"]);
    cx.simulate_click(at(20., 20.), Modifiers::shift());
    assert_eq!(t.selected(cx), ["b"]);
    cx.simulate_keystrokes("escape");
    assert!(t.selected(cx).is_empty());
    cx.simulate_click(at(20., 20.), Modifiers::none());
    cx.simulate_click(at(1000., 400.), Modifiers::none());
    assert!(t.selected(cx).is_empty());
}

#[gpui::test]
fn dragging_pins_a_block_but_a_shaky_click_does_not(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    drag(at(20., 20.), at(22., 22.), cx);
    assert_eq!(t.pin("a", cx), None);
    assert_eq!(t.selected(cx), ["a"]);
    drag(at(20., 20.), at(120., 320.), cx);
    assert_eq!(t.pin("a", cx), Some((100., 300., None)));
    cx.simulate_keystrokes("ctrl-z");
    assert_eq!(t.pin("a", cx), None);
    cx.simulate_keystrokes("ctrl-shift-z");
    assert_eq!(t.pin("a", cx), Some((100., 300., None)));
}

#[gpui::test]
fn the_right_edge_resizes(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    cx.simulate_mouse_move(at(20., 20.), None, Modifiers::none());
    // The frame lies 12 px outside of the 584 px wide block.
    drag(at(596., 20.), at(412., 20.), cx);
    assert_eq!(t.pin("a", cx), Some((0., 0., Some(400.))));
}

#[gpui::test]
fn keys_belong_to_the_canvas_only_while_the_input_is_empty(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    cx.simulate_click(at(20., 20.), Modifiers::none());
    cx.simulate_input("ab");
    cx.simulate_keystrokes("backspace");
    assert_eq!(t.text(cx), "a");
    assert_eq!(t.board(cx, |b| b.canvas.blocks.len()), 3);
    cx.simulate_keystrokes("backspace");
    cx.simulate_keystrokes("backspace");
    assert_eq!(t.board(cx, |b| b.canvas.blocks.len()), 2);
    cx.simulate_keystrokes("ctrl-z");
    assert_eq!(t.board(cx, |b| b.canvas.blocks.len()), 3);
}

#[gpui::test]
fn the_input_edits_text(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    cx.simulate_input("eins zwei drei");
    cx.simulate_keystrokes("ctrl-backspace shift-enter");
    cx.simulate_input("x");
    assert_eq!(t.text(cx), "eins zwei \nx");
    cx.simulate_keystrokes("ctrl-a ctrl-c end ctrl-v");
    assert_eq!(t.text(cx), "eins zwei \nxeins zwei \nx");
    cx.simulate_keystrokes("ctrl-z");
    assert_eq!(t.text(cx), "eins zwei \nx");
    cx.simulate_keystrokes("ctrl-home ctrl-shift-right delete");
    assert_eq!(t.text(cx), "zwei \nx");
}

#[gpui::test]
fn typing_reaches_the_input_from_the_canvas(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    cx.simulate_input("ab");
    // The input is not empty, so the canvas takes the focus.
    cx.simulate_click(at(20., 20.), Modifiers::none());
    cx.simulate_keystrokes("delete");
    assert_eq!(t.board(cx, |b| b.canvas.blocks.len()), 2);
    cx.simulate_keystrokes("ctrl-z c");
    assert_eq!(t.text(cx), "abc");
    assert_eq!(t.board(cx, |b| b.canvas.blocks.len()), 3);
}

#[gpui::test]
fn a_new_canvas_leaves_the_old_one_saved(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    cx.simulate_click(at(20., 20.), Modifiers::none());
    cx.simulate_keystrokes("delete ctrl-n");
    assert!(t.board(cx, |b| b.canvas.blocks.is_empty()));
    let store = t.shell.read_with(cx, |shell, cx| shell.prefs.read(cx).store.clone());
    assert_eq!(store.load("1").unwrap().canvas.blocks.len(), 2);
    t.shell.update_in(cx, |shell, window, cx| shell.open(Some("1".into()), window, cx));
    assert_eq!(t.board(cx, |b| b.canvas.blocks.len()), 2);
}

#[gpui::test]
fn closing_the_window_saves_the_last_change(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    cx.simulate_click(at(20., 20.), Modifiers::none());
    cx.simulate_keystrokes("delete");
    let store = t.shell.read_with(cx, |shell, cx| shell.prefs.read(cx).store.clone());
    assert_eq!(store.load("1").unwrap().canvas.blocks.len(), 3);
    assert!(cx.simulate_close());
    assert_eq!(store.load("1").unwrap().canvas.blocks.len(), 2);
}

#[gpui::test]
fn dragging_over_text_selects_it_and_the_grip_moves_the_block(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    let top = t.shell.read_with(cx, |shell, cx| shell.canvas.read(cx).top_of("c"));
    drag(at(5., top + 40.), at(60., top + 40.), cx);
    assert_eq!(t.pin("c", cx), None);
    assert!(t.selected(cx).is_empty());
    drag(at(5., top + 40.), at(6., top + 40.), cx);
    assert_eq!(t.selected(cx), ["c"]);
    drag(at(-10., top + 10.), at(90., top + 60.), cx);
    assert_eq!(t.pin("c", cx), Some((100., top + 50., None)));
}

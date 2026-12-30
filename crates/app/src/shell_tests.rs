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
    let block = |id: &str, width| Block {
        id: id.into(),
        title: Some(id.to_uppercase()),
        width,
        body: "Inhalt".into(),
        ..Default::default()
    };
    open_blocks(
        cx,
        vec![
            block("a", Width::Half),
            block("b", Width::Half),
            block("c", Width::Full),
        ],
    )
}

fn open_blocks(cx: &mut TestAppContext, blocks: Vec<Block>) -> (Window, &mut VisualTestContext) {
    let temp = Temp::new();
    let store = Arc::new(temp.store());
    let document = Document {
        canvas: Canvas {
            title: Some("Test".into()),
            blocks,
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
        self.shell
            .read_with(cx, |shell, cx| read(shell.board.read(cx)))
    }
    fn selected(&self, cx: &mut VisualTestContext) -> Vec<String> {
        self.board(cx, |board| board.selected.clone())
    }
    fn pin(&self, id: &str, cx: &mut VisualTestContext) -> Option<(f32, f32, Option<f32>)> {
        let pin = self.board(cx, |board| board.block(id).unwrap().pin);
        pin.map(|pin| (pin.x, pin.y, pin.w))
    }
    fn text(&self, cx: &mut VisualTestContext) -> String {
        self.shell
            .read_with(cx, |shell, cx| shell.input.read(cx).text().to_owned())
    }
}

fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
    let none = Modifiers::none();
    cx.simulate_mouse_move(from, None, none);
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    cx.simulate_mouse_move(to, MouseButton::Left, none);
    cx.simulate_mouse_up(to, MouseButton::Left, none);
}

/// GPUI test windows synchronously draw invalidated views at the end of each
/// update. This measures the CPU path, without VSync or GPU presentation.
#[gpui::test]
#[ignore = "timing benchmark: run canvas_pan_benchmark -- --ignored --nocapture"]
fn canvas_pan_benchmark(cx: &mut TestAppContext) {
    let blocks = (0..1000)
        .map(|i| Block {
            id: format!("note-{i}"),
            width: Width::Third,
            body: format!("## Abschnitt {i}\n\nEin Absatz mit **Details** und einer Liste.\n\n- Planung\n- Entwurf\n- Umsetzung"),
            ..Default::default()
        })
        .collect();
    let (t, cx) = open_blocks(cx, blocks);
    let canvas = t.shell.read_with(cx, |s, _| s.canvas.clone());
    for zoom in [1., crate::camera::MIN_ZOOM] {
        canvas.update(cx, |v, cx| v.restore([600., 0., zoom], cx));
        cx.run_until_parked();
        let mut times = Vec::with_capacity(120);
        for i in 0..130 {
            let start = std::time::Instant::now();
            canvas.update(cx, |v, cx| v.web_scroll((0., 24.), (0., 0.), false, cx));
            let elapsed = start.elapsed().as_secs_f64() * 1000.;
            if i >= 10 {
                times.push(elapsed);
            }
        }
        // Check a value written by the surface during prepaint, not just camera state.
        let top = t.board(cx, |b| b.viewport.get().unwrap().top);
        assert!(top * zoom >= 130. * 24., "canvas did not repaint: {top}");
        times.sort_by(f64::total_cmp);
        println!(
            "GPUI pan, 1000 blocks, {:.0}% zoom, 120 samples: median {:.2} ms, p95 {:.2} ms",
            zoom * 100.,
            (times[59] + times[60]) / 2.,
            times[113],
        );
    }
}

#[gpui::test]
fn editing_one_form_does_not_type_into_the_composer_or_a_sibling(cx: &mut TestAppContext) {
    let form = |id: &str| Block {
        id: id.into(),
        kind: agentix_core::model::Kind::Form,
        width: Width::Half,
        body: r#"{"fields":[{"id":"name","type":"text"}],"values":{"name":"A"}}"#.into(),
        ..Default::default()
    };
    let note = Block {
        id: "summary".into(),
        body: "{{left.values.name}} + {{right.values.name}}".into(),
        ..Default::default()
    };
    let (t, cx) = open_blocks(cx, vec![form("left"), form("right"), note]);
    cx.simulate_click(at(80., 40.), Modifiers::none());
    cx.simulate_keystrokes("ctrl-a a b");
    cx.simulate_click(at(700., 40.), Modifiers::none());
    cx.simulate_keystrokes("ctrl-a c d");
    assert!(t.text(cx).is_empty());
    assert!(t.selected(cx).is_empty());
    t.board(cx, |board| {
        let visible = agentix_core::bindings::resolve(&board.canvas);
        assert_eq!(visible[2].body, "ab + cd");
    });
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
fn groups_move_together_and_alt_targets_one_member(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    t.shell.update_in(cx, |shell, _, cx| {
        shell.board.update(cx, |board, cx| {
            for block in &mut board.canvas.blocks[..2] {
                block.group = Some("pair".into());
            }
            board.canvas.blocks[0].connections.push("b".into());
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.simulate_click(at(20., 20.), Modifiers::none());
    assert_eq!(t.selected(cx), ["b", "a"]);
    cx.simulate_click(at(700., 20.), Modifiers::control());
    assert!(t.selected(cx).is_empty());
    drag(at(20., 20.), at(120., 320.), cx);
    assert_eq!(t.pin("a", cx), Some((100., 300., None)));
    assert_eq!(t.pin("b", cx), Some((716., 300., None)));
    cx.simulate_keystrokes("ctrl-z");
    assert_eq!(t.pin("a", cx), None);
    assert_eq!(t.pin("b", cx), None);
    cx.simulate_click(at(20., 20.), Modifiers::alt());
    assert_eq!(t.selected(cx), ["a"]);
    drag(at(20., 20.), at(120., 320.), cx);
    assert_eq!(t.pin("a", cx), Some((100., 300., None)));
    assert_eq!(t.pin("b", cx), None);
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
    let store = t
        .shell
        .read_with(cx, |shell, cx| shell.prefs.read(cx).store.clone());
    assert_eq!(store.load("1").unwrap().canvas.blocks.len(), 2);
    t.shell.update_in(cx, |shell, window, cx| {
        shell.open(Some("1".into()), window, cx)
    });
    cx.run_until_parked();
    assert_eq!(t.board(cx, |b| b.canvas.blocks.len()), 2);
}

#[gpui::test]
fn newer_canvas_request_cancels_pending_load(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    t.shell.update_in(cx, |s, w, cx| {
        s.open(None, w, cx);
        s.open(Some("1".into()), w, cx);
        assert!(s.sidebar.opening.is_some());
        s.open(None, w, cx);
    });
    cx.run_until_parked();
    assert!(t.board(cx, |b| b.canvas.blocks.is_empty()));
}

#[gpui::test]
fn closing_the_window_saves_the_last_change(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    cx.simulate_click(at(20., 20.), Modifiers::none());
    cx.simulate_keystrokes("delete");
    let store = t
        .shell
        .read_with(cx, |shell, cx| shell.prefs.read(cx).store.clone());
    assert_eq!(store.load("1").unwrap().canvas.blocks.len(), 3);
    assert!(cx.simulate_close());
    assert_eq!(store.load("1").unwrap().canvas.blocks.len(), 2);
}

#[gpui::test]
fn dragging_over_text_selects_it_and_the_grip_moves_the_block(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    let top = t
        .shell
        .read_with(cx, |shell, cx| shell.canvas.read(cx).top_of("c"));
    drag(at(5., top + 40.), at(60., top + 40.), cx);
    assert_eq!(t.pin("c", cx), None);
    assert!(t.selected(cx).is_empty());
    drag(at(5., top + 40.), at(6., top + 40.), cx);
    assert_eq!(t.selected(cx), ["c"]);
    drag(at(-10., top + 10.), at(90., top + 60.), cx);
    assert_eq!(t.pin("c", cx), Some((100., top + 50., None)));
}

#[gpui::test]
fn auto_layout_is_one_click_and_one_undo_step(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    t.shell.update_in(cx, |shell, _, cx| {
        shell.board.update(cx, |b, cx| {
            b.canvas.blocks[0].pin = Some(agentix_core::model::Pin {
                x: 900.,
                y: 500.,
                w: Some(360.),
            });
            b.canvas.blocks[0].connections.push("b".into());
            b.canvas.blocks[1].group = Some("pair".into());
            b.canvas.blocks[2].group = Some("pair".into());
            cx.notify();
        });
    });
    cx.run_until_parked();
    let before = t.board(cx, |b| b.canvas.clone());
    let button = cx.debug_bounds("auto-layout").unwrap().center();
    cx.simulate_click(button, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(t.pin("a", cx), Some((0., 0., Some(360.))));
    let after = t.board(cx, |b| b.canvas.clone());
    assert!(after.blocks.iter().all(|block| block.dashboard.is_some()));
    assert_eq!(after.blocks[0].connections, ["b"]);
    assert_eq!(after.blocks[2].group.as_deref(), Some("pair"));
    cx.simulate_click(button, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-z");
    assert_eq!(t.board(cx, |b| b.canvas.clone()), before);
    cx.simulate_keystrokes("ctrl-shift-z");
    assert_eq!(t.board(cx, |b| b.canvas.clone()), after);
}

#[gpui::test]
fn map_toggles_only_on_click_and_slides_restore_the_composer(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    let map = point(px(1261.), px(860.));
    let visible =
        |cx: &mut VisualTestContext| t.shell.read_with(cx, |s, cx| s.canvas.read(cx).map_open);
    cx.simulate_mouse_move(map, None, Modifiers::none());
    assert!(!visible(cx));
    cx.simulate_click(map, Modifiers::none());
    assert!(visible(cx));
    cx.simulate_click(map, Modifiers::none());
    assert!(!visible(cx));
    t.shell.update_in(cx, |s, w, cx| s.advance(0, w, cx));
    cx.run_until_parked();
    let slide = |cx: &mut VisualTestContext| {
        t.shell
            .read_with(cx, |s, cx| s.canvas.read(cx).slide.clone())
    };
    assert_eq!(slide(cx).as_deref(), Some("a"));
    cx.simulate_keystrokes("right");
    assert_eq!(slide(cx).as_deref(), Some("b"));
    cx.simulate_keystrokes("left escape x");
    assert_eq!(slide(cx), None);
    assert_eq!(t.text(cx), "x");
}

#[gpui::test]
fn variant_selection_updates_bound_text_and_undo(cx: &mut TestAppContext) {
    let choices=Block{id:"plan".into(),kind:agentix_core::model::Kind::Variants,width:Width::Full,body:r#"{"options":[{"label":"A","detail":"One","value":"short"},{"label":"B","detail":"Two","value":"long"}],"selected":null}"#.into(),..Default::default()};
    let note = Block {
        id: "out".into(),
        body: "Choice {{plan.selected}}".into(),
        ..Default::default()
    };
    let (t, cx) = open_blocks(cx, vec![choices, note]);
    cx.simulate_click(at(830., 42.), Modifiers::none());
    assert_eq!(
        t.board(cx, |b| agentix_core::bindings::resolve(&b.canvas)[1]
            .body
            .clone()),
        "Choice long"
    );
    assert!(t.selected(cx).is_empty());
    cx.simulate_keystrokes("ctrl-z");
    assert!(t.board(cx, |b| b.block("plan").unwrap().body.contains("null")));
}

#[gpui::test]
fn choose_a_design_hides_the_picker_and_only_the_losing_blocks(cx: &mut TestAppContext) {
    let picker=Block{id:"pick".into(),kind:agentix_core::model::Kind::Variants,width:Width::Full,body:r#"{"options":[{"label":"A","value":"a","blocks":["a1","a2","common"]},{"label":"B","value":"b","blocks":["b1","common"]}],"selected":null}"#.into(),..Default::default()};
    let mut blocks = vec![picker];
    for name in ["a1", "a2", "b1", "common", "unrelated"] {
        blocks.push(Block {
            id: name.into(),
            body: name.into(),
            ..Default::default()
        });
    }
    let (t, cx) = open_blocks(cx, blocks);
    cx.simulate_mouse_move(at(830., 42.), None, Modifiers::none());
    assert!(t.board(cx, |b| b.highlighted.contains(&"b1".to_string())));
    cx.simulate_click(at(830., 42.), Modifiers::none());
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext| {
        t.board(cx, |b| {
            let mut ids = b.slots.keys().cloned().collect::<Vec<_>>();
            ids.sort();
            ids
        })
    };
    assert_eq!(shown(cx), ["b1", "common", "unrelated"]);
    assert!(t.board(cx, |b| !b.frames.borrow().contains_key("pick")
        && b.highlighted.is_empty()));
    cx.simulate_keystrokes("ctrl-z");
    assert_eq!(shown(cx).len(), 6);
    cx.simulate_keystrokes("ctrl-shift-z");
    assert_eq!(shown(cx), ["b1", "common", "unrelated"]);
}
#[gpui::test]
fn toolbox_actions_and_links_preserve_sources(cx: &mut TestAppContext) {
    use agentix_core::model::Kind;
    use serde_json::{Value, json};
    let source=Block{id:"palette".into(),kind:Kind::Tool,body:json!({"tool":"theme","colors":["#226bcb"],"state":{"size":22},"onChange":[{"from":"/selected","type":"set","target":"preview","path":"/state/accent"}]}).to_string(),..Default::default()};
    let target = Block {
        id: "preview".into(),
        kind: Kind::Tool,
        body: json!({"tool":"design","state":{"size":{"$ref":"palette.state.size"}}}).to_string(),
        ..Default::default()
    };
    let (t, cx) = open_blocks(cx, vec![source, target]);
    t.shell.update_in(cx, |shell, _, cx| {
        shell.board.update(cx, |b, cx| {
            b.tool_edit("palette", &json!({"selected":"#226bcb"}), cx);
            b.tool_edit("preview", &json!({"state":{"size":44}}), cx);
            b.link_drop("palette", "preview", cx);
            let raw: Value = serde_json::from_str(&b.block("preview").unwrap().body).unwrap();
            assert_eq!(raw["state"]["accent"], "#226bcb");
            assert_eq!(raw["state"]["size"]["$ref"], "palette.state.size");
            let resolved = agentix_core::bindings::resolve(&b.canvas);
            let view: Value = serde_json::from_str(&resolved[1].body).unwrap();
            assert_eq!(view["input"]["size"], 22);
            b.action(
                "palette",
                &json!({"type":"set","target":"preview","path":"/visible","value":false}),
                cx,
            );
            assert!(!b.slots.contains_key("preview"));
            b.undo(cx);
            assert!(b.slots.contains_key("preview"));
            b.action(
                "palette",
                &json!({"type":"create","kind":"text","body":"hello"}),
                cx,
            );
            assert_eq!(b.canvas.blocks[2].body, "hello");
        });
    });
}
#[gpui::test]
fn toolbox_marquee_and_ink(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    let gesture = |from, to, alt, cx: &mut VisualTestContext| {
        let mods = Modifiers {
            shift: true,
            alt,
            ..Modifiers::none()
        };
        cx.simulate_mouse_move(from, None, mods);
        cx.simulate_mouse_down(from, MouseButton::Left, mods);
        cx.simulate_mouse_move(to, MouseButton::Left, mods);
        cx.simulate_mouse_up(to, MouseButton::Left, mods);
    };
    gesture(at(-32., -15.), at(800., 24.), false, cx);
    assert_eq!(t.selected(cx).len(), 2);
    gesture(at(10., 10.), at(100., 21.), true, cx);
    t.board(cx, |b| assert!(!b.block("a").unwrap().marks.is_empty()));
    assert!(t.text(cx).is_empty());
    assert_eq!(t.selected(cx), ["a"]);
}

#[gpui::test]
fn sidebar_is_closed_by_default_and_stays_open_across_canvases(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    assert!(!t.shell.read_with(cx, |s, _| s.sidebar.open));
    cx.simulate_click(point(px(22.), px(19.)), Modifiers::none());
    cx.run_until_parked();
    assert!(t.shell.read_with(cx, |s, _| s.sidebar.open));
    cx.simulate_keystrokes("ctrl-n");
    cx.run_until_parked();
    assert!(t.shell.read_with(cx, |s, _| s.sidebar.open));
    cx.simulate_click(point(px(235.), px(19.)), Modifiers::none());
    assert!(!t.shell.read_with(cx, |s, _| s.sidebar.open));
}

#[gpui::test]
fn paste_image_is_a_draft_not_an_automatic_message(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    cx.update(|_, cx| {
        let image = gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            include_bytes!("../assets/agentix.png").to_vec(),
        );
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
    });
    cx.simulate_keystrokes("ctrl-v");
    t.board(cx, |b| {
        assert_eq!(b.attachments.len(), 1);
        assert!(!b.busy());
    });
}

#[gpui::test]
fn profile_is_anchored_below_the_canvas_list(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    cx.simulate_keystrokes("ctrl-b");
    cx.run_until_parked();
    cx.simulate_click(point(px(68.), px(865.)), Modifiers::none());
    assert!(
        t.shell
            .read_with(cx, |s, _| matches!(s.menu, Menu::Profile))
    );
    cx.simulate_keystrokes("escape");
    assert!(
        t.shell
            .read_with(cx, |s, _| s.sidebar.open && !s.menu.is_open())
    );
}

#[gpui::test]
fn drag_canvas_and_rename_keep_manual_order(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    let store = t
        .shell
        .read_with(cx, |s, cx| s.prefs.read(cx).store.clone());
    store
        .save(
            "2",
            store.version(),
            &Document {
                modified: 5,
                ..Default::default()
            },
        )
        .unwrap();
    cx.simulate_keystrokes("ctrl-b");
    cx.run_until_parked();
    let from = cx.debug_bounds("canvas-0").unwrap().center();
    let to = cx.debug_bounds("canvas-1").unwrap().center();
    drag(from, to, cx);
    cx.run_until_parked();
    t.shell.update_in(cx, |s, _, cx| s.flush(cx));
    assert_eq!(store.settings().canvas_order, ["1", "2"]);
    let rename = cx.debug_bounds("rename-0").unwrap().center();
    cx.simulate_click(rename, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-a n e u enter");
    cx.run_until_parked();
    assert_eq!(
        store.load("1").unwrap().canvas.title.as_deref(),
        Some("neu")
    );
    store
        .save("3", store.version(), &Document::default())
        .unwrap();
    let ids = t.shell.read_with(cx, |s, cx| {
        let mut entries = store.list();
        s.order_canvases(&mut entries, cx);
        entries.into_iter().map(|e| e.id).collect::<Vec<_>>()
    });
    assert_eq!(ids, ["3", "1", "2"]);
}

#[gpui::test]
fn sidebar_actions_stay_inline_and_settings_open_from_profile(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    cx.simulate_keystrokes("ctrl-b");
    cx.run_until_parked();
    let click = |name: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx.debug_bounds(name).unwrap();
        assert!(bounds.right() <= px(260.));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    };
    click("delete-0", cx);
    assert!(t.shell.read_with(cx, |s, _| !s.menu.is_open()));
    click("keep", cx);
    assert!(cx.debug_bounds("keep").is_none());
    cx.simulate_click(point(px(68.), px(865.)), Modifiers::none());
    cx.run_until_parked();
    assert!(t.shell.read_with(cx, |s, cx| !s.canvas.read(cx).blocked));
    assert!(cx.debug_bounds("Integrationen").is_none());
    assert!(cx.debug_bounds("Nutzung").is_none());
    click("Einstellungen", cx);
    assert!(
        t.shell
            .read_with(cx, |s, _| s.browser.is_some() && !s.menu.is_open())
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(t.shell.read_with(cx, |s, _| s.browser.is_none()));
}

#[gpui::test]
fn editors_mount_in_the_canvas_without_opening_a_drawer(cx: &mut TestAppContext) {
    let tools = ["whiteboard", "spreadsheet"]
        .into_iter()
        .map(|name| Block {
            id: name.into(),
            kind: agentix_core::model::Kind::Tool,
            width: Width::Half,
            body: serde_json::json!({"tool":name,"state":{}}).to_string(),
            ..Default::default()
        })
        .collect();
    let (t, cx) = open_blocks(cx, tools);
    t.shell.read_with(cx, |s, cx| {
        assert!(s.browser.is_none());
        assert_eq!(s.canvas.read(cx).editors.len(), 2);
    });
    cx.simulate_keystrokes("ctrl-b");
    cx.run_until_parked();
    t.shell.read_with(cx, |s, cx| {
        assert!(s.browser.is_none());
        assert_eq!(s.canvas.read(cx).editors.len(), 2);
    });
    t.shell.update_in(cx, |s, _, cx| {
        s.board
            .update(cx, |b, cx| b.delete(&["whiteboard".to_owned()], cx));
    });
    cx.run_until_parked();
    assert!(t.shell.read_with(cx, |s, cx| {
        !s.canvas.read(cx).editors.contains_key("whiteboard")
    }));
}
#[gpui::test]
fn pinned_sheet_reopens_in_view_with_its_data(cx: &mut TestAppContext) {
    let sheet = Block {
        id: "sheet".into(),
        kind: agentix_core::model::Kind::Tool,
        body: serde_json::json!({"tool":"spreadsheet","state":{"cells":{"A1":"saved"}}})
            .to_string(),
        pin: Some(agentix_core::model::Pin {
            x: 3400.,
            y: 1800.,
            w: Some(516.),
        }),
        ..Default::default()
    };
    let (t, cx) = open_blocks(cx, vec![sheet]);
    let view = t.shell.read_with(cx, |s, cx| {
        let v = s.canvas.read(cx);
        assert!(v.editors.contains_key("sheet"));
        v.viewpoint()
    });
    cx.simulate_keystrokes("ctrl-n");
    t.shell
        .update_in(cx, |s, w, cx| s.open(Some("1".into()), w, cx));
    cx.run_until_parked();
    t.shell.read_with(cx, |s, cx| {
        let v = s.canvas.read(cx);
        assert_eq!(v.viewpoint(), view);
        assert!(v.editors.contains_key("sheet"));
        assert!(
            s.board
                .read(cx)
                .block("sheet")
                .unwrap()
                .body
                .contains("saved")
        );
    });
}

#[gpui::test]
fn local_note_never_falls_through_to_agent(cx: &mut TestAppContext) {
    let (t, cx) = open(cx);
    for input in ["/note a ", "/note missing secret", "/note a private"] {
        cx.simulate_keystrokes("ctrl-a");
        cx.simulate_input(input);
        cx.simulate_keystrokes("enter");
        assert!(!t.board(cx, |b| b.busy()));
    }
    assert_eq!(t.board(cx, |b| b.block("a").unwrap().comments.clone()), ["private"]);
}

#[gpui::test]
fn selection_toolbar_builds_a_chart_without_touching_the_draft(cx: &mut TestAppContext) {
    let (t, cx) = open_blocks(cx, vec![Block {
        id:"grid".into(), title:Some("Tabelle".into()), kind:agentix_core::model::Kind::Grid,
        body:r#"{"columns":["name","amount"],"rows":[{"name":"A","amount":42}]}"#.into(),
        ..Default::default()
    }]);
    cx.simulate_input("Entwurf");
    cx.simulate_click(at(20., 10.), Modifiers::none());
    let button = cx.debug_bounds("object-action-0").unwrap().center();
    cx.simulate_click(button, Modifiers::none());
    t.board(cx, |b| {
        assert_eq!(b.canvas.blocks.len(), 2);
        assert!(b.canvas.blocks[1].body.contains("grid.rows.*.amount"));
        assert!(!b.busy());
    });
    assert_eq!(t.text(cx),"Entwurf");
}

#[gpui::test]
fn pen_and_destination_work_without_composer_text(cx:&mut TestAppContext) {
    let (t,cx)=open(cx);
    cx.simulate_click(at(20., 10.), Modifiers::none());
    let pencil = cx.debug_bounds("mark-block").unwrap().center();
    cx.simulate_click(pencil, Modifiers::none());
    drag(at(12.,10.),at(88.,25.),cx);
    t.board(cx,|b| assert!(!b.block("a").unwrap().marks.is_empty()));
    cx.simulate_click(at(350.,420.),Modifiers::shift());
    t.board(cx, |b| {
        assert!(b.target.is_some());
        assert_eq!(b.selected,["a"]);
    });
    cx.simulate_keystrokes("escape");
    t.board(cx, |b| assert!(b.target.is_none()));
}

use super::*;
use crate::store::tests::Temp;
use async_channel::Sender;
use gpui::TestAppContext;
use std::path::PathBuf;

struct Setup {
    board: Entity<Board>,
    store: Arc<Store>,
    // Last, so the folder goes after everything that uses it.
    _temp: Temp,
}

fn setup(cx: &mut TestAppContext) -> Setup {
    let temp = Temp::new();
    let store = Arc::new(temp.store());
    let prefs = cx.new(|_| Prefs::new(store.clone()));
    let board = cx.new(|cx| Board::new("1".into(), None, prefs, cx));
    Setup {
        board,
        store,
        _temp: temp,
    }
}

impl Setup {
    /// Starts a reply that the test writes itself.
    fn reply(&self, text: &str, cx: &mut TestAppContext) -> Sender<Event> {
        let (sender, events) = async_channel::unbounded();
        let message = Message {
            target: None,
            ink: self.board.read_with(cx, |b, _| b.selected_ink()),
            images: vec![],
            text: text.into(),
            selected: self.board.read_with(cx, |b, _| b.selected.clone()),
        };
        self.board.update(cx, |board, cx| {
            let cwd = PathBuf::from("C:/x");
            board.listen(Source::test(events), Provider::Claude, cwd, message, cx);
        });
        sender
    }

    fn say(&self, sender: &Sender<Event>, event: Event, cx: &mut TestAppContext) {
        sender.try_send(event).unwrap();
        cx.run_until_parked();
    }

    fn bodies(&self, cx: &TestAppContext) -> Vec<String> {
        self.board.read_with(cx, |board, _| {
            let blocks = board.canvas.blocks.iter();
            blocks.map(|b| b.body.trim().to_owned()).collect()
        })
    }
}

fn block(id: &str, body: &str) -> Event {
    Event::Text(format!(
        "<block id=\"{id}\" type=\"text\">\n{body}\n</block>\n"
    ))
}

#[gpui::test]
fn live_edits_update_dependents_preserve_links_and_survive_undo(cx: &mut TestAppContext) {
    use agentix_core::bindings::resolve;
    let t = setup(cx);
    let reply = t.reply("Projekt kalkulieren", cx);
    let text = r#"<block id="plan" type="form">
{"fields":[{"id":"days","type":"slider"}],"values":{"days":2}}
</block>
<block id="total" type="stats">
{"items":[{"label":"Kosten","value":{"$expr":"n*450","vars":{"n":{"$ref":"plan.values.days"}}}}]}
</block>
<block id="note" type="text">
Gesamt {{total.items.0.value}}
</block>
<layout action="group" ids="plan,total" name="project"/>
<layout action="connect" ids="plan" to="total"/>
"#;
    for line in text.split_inclusive('\n') {
        t.say(&reply, Event::Text(line.into()), cx);
    }
    t.say(&reply, Event::Done, cx);
    let (form, revision) = t.board.read_with(cx, |b, _| {
        assert_eq!(b.block("plan").unwrap().connections, ["total"]);
        assert_eq!(b.block("total").unwrap().group.as_deref(), Some("project"));
        (b.slots["plan"].view.clone(), b.slots["note"].revision)
    });
    form.update(cx, |view, cx| view.edit("/values/days", 5.into(), cx));
    cx.run_until_parked();
    t.board.read_with(cx, |b, _| {
        assert!(b.slots["note"].revision > revision);
        assert!(b.block("total").unwrap().body.contains("$expr"));
        assert!(resolve(&b.canvas)[2].body.contains("2250"));
        assert!(!b.busy());
    });
    t.board.update(cx, Board::undo);
    t.board.read_with(cx, |b, _| {
        assert!(resolve(&b.canvas)[2].body.contains("900"))
    });
    t.board.update(cx, Board::redo);
    t.board.update(cx, |b, _| b.flush());
    let saved = t.store.load("1").unwrap();
    assert!(resolve(&saved.canvas)[2].body.contains("2250"));
    assert!(saved.canvas.blocks[1].body.contains("$ref"));
}

#[gpui::test]
fn only_new_blocks_capture_the_viewport(cx: &mut TestAppContext) {
    let t = setup(cx);
    let agent = t.reply("Los", cx);
    t.say(&agent, block("a", "eins"), cx);
    let space = Space {
        left: 400.,
        top: 0.,
        right: 2400.,
        bottom: 900.,
    };
    t.board
        .read_with(cx, |board, _| board.viewport.set(Some(space)));
    t.say(&agent, block("a", "edit"), cx);
    t.say(&agent, block("b", "neu"), cx);
    t.say(&agent, Event::Done, cx);
    t.board.update(cx, Board::undo);
    t.board.update(cx, Board::redo);
    t.board.read_with(cx, |board, _| {
        assert_eq!(board.block("a").unwrap().space, None);
        assert_eq!(board.block("b").unwrap().space, Some(space));
    });
}

#[gpui::test]
fn a_reply_becomes_one_undo_step(cx: &mut TestAppContext) {
    let t = setup(cx);
    let agent = t.reply("Los", cx);
    t.say(&agent, Event::Session("s1".into()), cx);
    t.say(&agent, block("a", "eins"), cx);
    let before = t.board.read_with(cx, |b, _| b.slots["a"].view.entity_id());
    t.say(&agent, block("b", "zwei"), cx);
    t.say(&agent, block("a", "drei"), cx);
    t.say(&agent, Event::Done, cx);
    assert_eq!(t.bodies(cx), ["drei", "zwei"]);
    t.board.read_with(cx, |board, _| {
        assert!(!board.busy());
        assert_eq!(board.slots["a"].view.entity_id(), before);
        assert_eq!(board.sessions[&Provider::Claude].id, "s1");
    });

    t.board.update(cx, Board::undo);
    assert!(t.bodies(cx).is_empty());
    t.board
        .read_with(cx, |board, _| assert!(board.slots.is_empty()));
    t.board.update(cx, Board::redo);
    assert_eq!(t.bodies(cx), ["drei", "zwei"]);
}

#[gpui::test]
fn stopping_keeps_what_was_written(cx: &mut TestAppContext) {
    let t = setup(cx);
    let agent = t.reply("Los", cx);
    let open = "<block id=\"a\" type=\"text\">\nhalb fert";
    t.say(&agent, Event::Text(open.into()), cx);
    t.board.update(cx, Board::stop);
    cx.run_until_parked();
    assert_eq!(t.bodies(cx), ["halb fert"]);
    t.board.read_with(cx, |board, _| {
        assert!(!board.busy() && board.failure.is_none());
        assert!(!board.canvas.blocks[0].streaming);
    });
}

#[gpui::test]
fn undo_without_a_written_word_only_stops(cx: &mut TestAppContext) {
    let t = setup(cx);
    let agent = t.reply("Los", cx);
    t.say(&agent, block("a", "eins"), cx);
    t.say(&agent, Event::Done, cx);
    let _agent = t.reply("Weiter", cx);
    t.board.update(cx, Board::undo);
    assert_eq!(t.bodies(cx), ["eins"]);
    t.board.update(cx, Board::undo);
    assert!(t.bodies(cx).is_empty());
}

#[gpui::test]
fn live_followups_keep_the_turn_and_only_recover_unconfirmed_messages(cx: &mut TestAppContext) {
    let t = setup(cx);
    let agent = t.reply("Start", cx);
    let (sender, receiver) = async_channel::unbounded();
    t.say(&agent, block("a", "first"), cx);
    t.board.update(cx, |board, cx| {
        board.reply.as_mut().unwrap().source.test_input = Some(sender);
        board.select("a", false, cx);
        board.send("A".into(), cx);
        board.send("B".into(), cx);
        assert!(board.queue.is_empty());
        assert_eq!(board.turn, 1);
    });
    let first = receiver.try_recv().unwrap();
    assert!(first.contains(r#"["a"]"#) && first.ends_with("A"));
    assert!(receiver.try_recv().unwrap().ends_with("B"));
    t.say(&agent, Event::Steered, cx);
    t.say(&agent, block("b", "second"), cx);
    assert_eq!(t.bodies(cx), ["first", "second"]);
    t.say(&agent, Event::Failed("offline".into()), cx);
    t.board.read_with(cx, |board, _| {
        assert_eq!(board.queue.len(), 1);
        assert_eq!(board.queue[0].text, "B");
        assert!(
            board
                .failure
                .as_ref()
                .unwrap()
                .message
                .as_ref()
                .unwrap()
                .text
                .ends_with("A")
        );
    });
}

#[gpui::test]
fn a_lost_agent_is_an_error_that_can_be_retried(cx: &mut TestAppContext) {
    let t = setup(cx);
    let agent = t.reply("Los", cx);
    let (sender, _incoming) = async_channel::unbounded();
    t.board.update(cx, |board, cx| {
        board.reply.as_mut().unwrap().source.test_input = Some(sender);
        board.send("Danach".into(), cx);
    });
    drop(agent);
    cx.run_until_parked();
    t.board.read_with(cx, |board, _| {
        assert!(!board.busy());
        let message = board.failure.as_ref().unwrap().message.as_ref();
        assert_eq!(message.unwrap().text, "Los");
        assert_eq!(board.queue.len(), 1);
    });
}

#[gpui::test]
fn deleting_and_moving_can_be_undone(cx: &mut TestAppContext) {
    let t = setup(cx);
    let agent = t.reply("Los", cx);
    t.say(&agent, block("a", "eins"), cx);
    t.say(&agent, Event::Done, cx);
    t.board.update(cx, |board, cx| {
        board.select("a", false, cx);
        board.begin_edit();
        for x in [1., 2.] {
            board.pin("a", Pin { x, y: 0., w: None }, cx);
        }
        board.delete(&["a".into()], cx);
        assert!(board.selected.is_empty() && board.canvas.blocks.is_empty());
        board.undo(cx);
        assert_eq!(board.canvas.blocks[0].pin.unwrap().x, 2.);
        board.undo(cx);
        assert!(board.canvas.blocks[0].pin.is_none());
    });
}

#[gpui::test]
fn changes_are_saved_after_a_moment_or_on_flush(cx: &mut TestAppContext) {
    let t = setup(cx);
    t.board.update(cx, |board, _| board.flush());
    assert!(
        t.store.load("1").is_none(),
        "an unused canvas leaves no file"
    );

    let agent = t.reply("Los", cx);
    t.say(&agent, block("a", "eins"), cx);
    cx.executor().advance_clock(SAVE_DELAY * 2);
    cx.run_until_parked();
    assert_eq!(t.store.load("1").unwrap().canvas.blocks.len(), 1);

    t.say(&agent, block("b", "zwei"), cx);
    t.board.update(cx, |board, _| board.flush());
    let saved = t.store.load("1").unwrap();
    assert_eq!(saved.canvas.blocks.len(), 2);
}

#[gpui::test]
fn the_view_follows_new_blocks_but_stays_at_the_first_edit(cx: &mut TestAppContext) {
    let t = setup(cx);
    let touched = |cx: &TestAppContext| t.board.read_with(cx, |b, _| b.touched.clone().unwrap());
    let reply = t.reply("a", cx);
    t.say(&reply, block("a", "1"), cx);
    t.say(&reply, block("b", "1"), cx);
    assert_eq!(touched(cx), "b");
    t.say(&reply, Event::Done, cx);

    let reply = t.reply("b", cx);
    t.say(&reply, block("a", "2"), cx);
    t.say(&reply, block("b", "2"), cx);
    assert_eq!(touched(cx), "a");
    t.say(&reply, block("c", "1"), cx);
    assert_eq!(touched(cx), "c");
}

#[test]
fn automatic_tasks_respect_the_toggle_and_explicit_commands() {
    assert!(parallel::tasks("Ändere die Farbe", &[], true).is_none());
    assert!(parallel::tasks("Erstelle aus der Tabelle ein Diagramm", &[], true).is_none());
    assert!(parallel::tasks("Ergänze Tabelle und Diagramm", &[], true).is_none());
    assert!(parallel::tasks("Verschiebe das Dashboard", &[], true).is_none());
    assert!(
        parallel::tasks(
            "Kürze den Text. Behalte den Ton. Maximal 50 Wörter.",
            &[],
            true
        )
        .is_none()
    );
    assert!(parallel::tasks("Vergleiche beide", &["a".into(), "b".into()], true).is_none());
    for (prompt, expected) in [
        ("Ergänze Plan und Risiken", 2),
        ("- Recherche\n- Entwurf\n- Kosten", 3),
        ("Plan, Kosten, Risiken, Zeitachse und Tabelle", 4),
    ] {
        assert_eq!(
            parallel::tasks(prompt, &[], true).unwrap().0.len(),
            expected
        );
    }
    let (roles, automatic) = parallel::tasks("Plan und Zeitachse", &[], true).unwrap();
    assert!(automatic);
    assert_ne!(roles[0], roles[1]);
    assert!(
        roles
            .iter()
            .all(|role| role.ends_with("Plan und Zeitachse"))
    );
    assert!(parallel::tasks("Plan", &[], false).is_none());
    assert!(parallel::tasks("/parallel Plan", &[], true).is_none());
    assert_eq!(
        parallel::tasks("/parallel A | B", &[], false),
        Some((vec!["A".into(), "B".into()], false))
    );
}

#[gpui::test]
fn live_team_receives_followups_immediately_and_respects_block_ownership(cx: &mut TestAppContext) {
    let t = setup(cx);
    let seed = t.reply("Start", cx);
    for id in ["a", "b", "c", "d"] {
        t.say(&seed, block(id, id), cx);
    }
    t.say(&seed, Event::Done, cx);
    let primary = t.reply("Kürze alle vier", cx);
    let mut agents = vec![primary];
    let mut inputs = vec![];
    t.board.update(cx, |board, cx| {
        let reply = board.reply.as_mut().unwrap();
        reply.message.selected = reply.before.clone();
        let (sender, receiver) = async_channel::unbounded();
        reply.source.test_input = Some(sender);
        inputs.push(receiver);
        let mut helpers = vec![];
        for _ in 1..4 {
            let (events, rx) = async_channel::unbounded();
            let mut source = Source::test(rx);
            let (sender, receiver) = async_channel::unbounded();
            source.test_input = Some(sender);
            inputs.push(receiver);
            agents.push(events);
            helpers.push(source);
        }
        board.attach_team(helpers, "team_".into(), true, cx);
        board.send("Alles auf Englisch".into(), cx);
        assert!(board.queue.is_empty());
        assert_eq!(board.working().len(), 4);
    });
    for (i, input) in inputs.iter().enumerate() {
        assert!(input.try_recv().unwrap().ends_with("Alles auf Englisch"));
        t.say(&agents[i], Event::Steered, cx);
        t.board.read_with(cx, |b, _| {
            assert_eq!(b.reply.as_ref().unwrap().pending.is_empty(), i == 3);
        });
    }
    t.say(&agents[0], block("b", "wrong"), cx);
    assert_eq!(t.bodies(cx), ["a", "b", "c", "d"]);
    for (i, id) in ["a", "b", "c", "d"].iter().enumerate() {
        t.say(&agents[i], block(id, &id.to_uppercase()), cx);
        t.say(&agents[i], Event::Done, cx);
    }
    assert_eq!(t.bodies(cx), ["A", "B", "C", "D"]);
    t.board.update(cx, |b, cx| b.undo(cx));
    assert_eq!(t.bodies(cx), ["a", "b", "c", "d"]);
}

#[gpui::test]
fn automatic_pair_keeps_primary_session_and_allows_silent_helper(cx: &mut TestAppContext) {
    let t = setup(cx);
    let first = t.reply("Ein Diagramm", cx);
    let (second, events) = async_channel::unbounded();
    t.board.update(cx, |b, cx| {
        b.attach_team(vec![Source::test(events)], "pair_".into(), true, cx);
        assert_eq!(b.working().len(), 2);
        assert!(b.working().iter().all(|a| a.focus.is_none()));
    });
    t.say(&first, Event::Session("primary".into()), cx);
    t.say(&second, Event::Session("helper".into()), cx);
    t.say(&first, Event::Text("<canvas title=\"Plan\"/>\n".into()), cx);
    t.say(&second, Event::Text("<skip/>".into()), cx);
    t.say(&second, Event::Done, cx);
    t.say(&first, block("x", "Plan"), cx);
    t.say(&first, Event::Done, cx);
    t.board.read_with(cx, |b, _| {
        assert_eq!(b.sessions[&Provider::Claude].id, "primary");
        assert_eq!(b.canvas.title.as_deref(), Some("Plan"));
        assert!(!b.busy());
    });
    assert_eq!(t.bodies(cx), ["Plan"]);
}

#[gpui::test]
fn two_streams_are_isolated_and_settle_together(cx: &mut TestAppContext) {
    let t = setup(cx);
    let first = t.reply("pair", cx);
    let (second, events) = async_channel::unbounded();
    t.board.update(cx, |b, cx| {
        b.attach_team(vec![Source::test(events)], "pair_".into(), false, cx)
    });
    t.say(&first, block("x", "First"), cx);
    t.say(&second, block("x", "Second"), cx);
    t.board.read_with(cx, |b, _| {
        assert_eq!(b.working().len(), 2);
        assert!(b.block("pair_0_x").is_some());
        assert!(b.block("pair_1_x").is_some());
    });
    t.say(&first, Event::Done, cx);
    assert!(t.board.read_with(cx, |b, _| b.busy()));
    t.say(&second, Event::Done, cx);
    assert!(!t.board.read_with(cx, |b, _| b.busy()));
    assert_eq!(t.bodies(cx), ["First", "Second"]);
    t.board.update(cx, |b, cx| b.undo(cx));
    assert!(t.bodies(cx).is_empty());
}

#[gpui::test]
fn undo_reply_keeps_manual_edits_and_notes_private(cx: &mut TestAppContext) {
    let t = setup(cx);
    let agent = t.reply("Start", cx);
    t.say(&agent, block("a", "original"), cx);
    t.say(&agent, Event::Done, cx);
    let agent = t.reply("Update", cx);
    t.say(&agent, block("a", "updated"), cx);
    let pin = Pin {
        x: 50.,
        y: 80.,
        w: None,
    };
    t.board.update(cx, |b, cx| {
        b.begin_edit();
        b.pin("a", pin, cx);
        b.comment("a", "private", cx);
        b.mark("a", vec![(1., 2.)], cx);
        assert!(b.annotation_context().contains("paths"));
        assert!(!b.annotation_context().contains("private"));
        assert!(!b.canvas.describe(&b.selected).contains("private"));
    });
    t.say(&agent, Event::Done, cx);
    t.board.update(cx, |b, cx| {
        b.undo(cx);
        let a = b.block("a").unwrap();
        assert_eq!(a.body.trim(), "original");
        assert_eq!(a.pin, Some(pin));
        assert_eq!(a.comments, ["private"]);
        assert_eq!(a.marks.len(), 1);
        b.redo(cx);
        assert_eq!(b.block("a").unwrap().body.trim(), "updated");
        b.undo(cx);
        b.undo(cx);
        assert!(b.block("a").unwrap().marks.is_empty());
    });
}

#[gpui::test]
fn team_retries_only_the_unconfirmed_followup_for_the_missing_lane(cx: &mut TestAppContext) {
    let t = setup(cx);
    let agent = t.reply("Start", cx);
    for id in ["a", "b"] {
        t.say(&agent, block(id, id), cx);
    }
    t.say(&agent, Event::Done, cx);
    let primary = t.reply("Plan und Kosten", cx);
    let (helper, events) = async_channel::unbounded();
    let (sender, _rx) = async_channel::unbounded();
    t.board.update(cx, |b, cx| {
        let reply = b.reply.as_mut().unwrap();
        reply.message.selected = reply.before.clone();
        reply.source.test_input = Some(sender.clone());
        let mut source = Source::test(events);
        source.test_input = Some(sender);
        b.attach_team(vec![source], "team_".into(), true, cx);
        b.send("First".into(), cx);
        b.send("Second".into(), cx);
    });
    t.say(&helper, Event::Steered, cx);
    t.say(&primary, Event::Steered, cx);
    t.say(&primary, Event::Steered, cx);
    t.say(&helper, Event::Done, cx);
    t.board.update(cx, |b, cx| {
        let reply = b.reply.as_mut().unwrap();
        reply.prepare_recovery(&b.canvas);
        assert_eq!(reply.pending.len(), 1);
        assert!(reply.pending[0].text.ends_with("Second"));
        assert_eq!(reply.pending[0].selected, ["b"]);
        b.stop(cx);
    });
}

#[gpui::test]
fn grid_actions_and_generated_chart_follow_the_same_edit(cx: &mut TestAppContext) {
    use actions::Action;
    use serde_json::Value;
    let t = setup(cx);
    let agent = t.reply("Tabelle und Diagramm", cx);
    t.say(&agent,Event::Text(r#"<block id="sales" type="grid">
{"columns":["month",{"id":"amount","type":"number"}],"rows":[{"month":"Jan","amount":2},{"month":"Feb","amount":3}]}
</block>
<block id="copy" type="chart">
{"kind":"bar","x":["Jan","Feb"],"series":[{"name":"amount","data":[2,3]}]}
</block>
<block id="unrelated" type="chart">
{"kind":"bar","x":["Jan","Feb"],"series":[{"name":"amount","data":[2,7]}]}
</block>
"#.into()),cx);
    t.say(&agent, Event::Done, cx);
    t.board.update(cx, |b, cx| {
        assert!(
            b.block("copy")
                .unwrap()
                .body
                .contains("sales.rows.*.amount")
        );
        assert!(!b.block("unrelated").unwrap().body.contains("$ref"));
        b.select("sales", false, cx);
        b.run_action(Action::Chart, cx);
        b.run_action(Action::Totals, cx);
        assert!(!b.busy());
        let next = b.block("sales").unwrap().body.replace(":3", ":8");
        b.change_value("sales", &next, cx);
        let views = agentix_core::bindings::resolve(&b.canvas);
        let data = |i: usize| serde_json::from_str::<Value>(&views[i].body).unwrap();
        assert_eq!(data(1)["series"][0]["data"][1], 8);
        assert_eq!(data(3)["series"][0]["data"][1], 8);
        assert_eq!(data(4)["items"][0]["value"].as_f64(), Some(10.));
        assert!(
            b.canvas
                .blocks
                .iter()
                .all(|block| block.connections.is_empty())
        );
    });
}

#[gpui::test]
fn imported_data_chart_follows_filter(cx: &mut TestAppContext) {
    use serde_json::json;
    let t = setup(cx);
    t.board.update(cx,|b,cx|{
        b.add_blocks(vec![Block { kind:agentix_core::model::Kind::Tool, body:json!({"tool":"data","state":{"metric":"Amount","chart":{"labels":["A"],"values":[25]}}}).to_string(),..Default::default()}],cx);
        let id=b.canvas.blocks[0].id.clone();
        b.action(&id,&json!({"type":"dataChart"}),cx);
        b.tool_edit(&id,&json!({"state":{"metric":"Cost","chart":{"labels":["B"],"values":[88]}}}),cx);
        let views=agentix_core::bindings::resolve(&b.canvas);
        assert!(views[1].body.contains("Cost"));
        assert!(views[1].body.contains("[88]"));
    });
}

#[gpui::test]
fn import_pair_is_bound_and_undoes_in_one_step(cx: &mut TestAppContext) {
    use serde_json::json;
    let t = setup(cx);
    t.board.update(cx, |b, cx| {
        b.add_blocks(vec![Block::default()], cx);
        let id = b.canvas.blocks[0].id.clone();
        b.action(
            &id,
            &json!({"type":"create","kind":"grid","chart":true,
            "body":{"columns":["month","value"],"rows":[{"month":"Jan","value":12}]}}),
            cx,
        );
        assert_eq!(b.canvas.blocks.len(), 3);
        let grid = b.canvas.blocks[1].id.clone();
        assert!(
            b.canvas.blocks[2]
                .body
                .contains(&format!("{grid}.rows.*.value"))
        );
        b.undo(cx);
        assert_eq!(b.canvas.blocks.len(), 1);
    });
}

#[gpui::test]
fn completed_edit_clears_only_its_own_strokes_and_undo_restores_them(cx: &mut TestAppContext) {
    let t = setup(cx);
    let agent = t.reply("Start", cx);
    t.say(&agent, block("a", "alt"), cx);
    t.say(&agent, block("b", "anderer Block"), cx);
    t.say(&agent, Event::Done, cx);
    t.board.update(cx, |b, cx| {
        b.mark("b", vec![(2., 2.)], cx);
        b.mark("a", vec![(1., 1.)], cx);
    });
    let agent = t.reply("Ändere die Stelle", cx);
    t.say(&agent, block("a", "neu"), cx);
    t.board.update(cx, |b, cx| {
        assert_eq!(b.block("a").unwrap().marks.len(), 1);
        b.mark("a", vec![(3., 3.)], cx);
    });
    t.say(&agent, Event::Done, cx);
    t.board.update(cx, |b, cx| {
        assert_eq!(b.block("a").unwrap().marks, [vec![(3., 3.)]]);
        assert_eq!(b.block("b").unwrap().marks, [vec![(2., 2.)]]);
        b.undo(cx);
        assert_eq!(b.block("a").unwrap().marks.len(), 2);
        b.redo(cx);
        assert_eq!(b.block("a").unwrap().marks.len(), 1);
        b.flush();
    });
    assert_eq!(
        t.store.load("1").unwrap().canvas.blocks[0].marks,
        [vec![(3., 3.)]]
    );
}

#[gpui::test]
fn ink_survives_abort_error_and_empty_reply_until_success(cx: &mut TestAppContext) {
    let t = setup(cx);
    let seed = t.reply("Start", cx);
    t.say(&seed, block("a", "eins"), cx);
    t.say(&seed, Event::Done, cx);
    t.board.update(cx, |b, cx| b.mark("a", vec![(1., 1.)], cx));
    let agent = t.reply("Leerer Versuch", cx);
    t.say(&agent, Event::Done, cx);
    let agent = t.reply("Abbruch", cx);
    t.say(&agent, block("a", "zwei"), cx);
    t.board.update(cx, Board::stop);
    let agent = t.reply("Fehler", cx);
    t.say(&agent, block("a", "drei"), cx);
    t.say(&agent, Event::Failed("offline".into()), cx);
    t.board
        .read_with(cx, |b, _| assert_eq!(b.block("a").unwrap().marks.len(), 1));
    let agent = t.reply("Ändern", cx);
    t.say(&agent, block("a", "vier"), cx);
    t.say(&agent, Event::Done, cx);
    t.board
        .read_with(cx, |b, _| assert!(b.block("a").unwrap().marks.is_empty()));
}

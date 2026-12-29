use super::*;

fn replay(canvas: &mut Canvas, chunks: impl IntoIterator<Item = impl AsRef<str>>) {
    let mut parser = Parser::default();
    for chunk in chunks {
        for op in parser.feed(chunk.as_ref()) {
            canvas.apply(op);
        }
    }
    for op in parser.finish() {
        canvas.apply(op);
    }
}

/// Feeds the text whole, in two parts at every boundary, and one character at
/// a time, and expects the same canvas each time.
fn read_onto(base: &Canvas, text: &str) -> Canvas {
    let run = |chunks: Vec<&str>| {
        let mut canvas = base.clone();
        replay(&mut canvas, chunks);
        assert!(
            canvas
                .blocks
                .iter()
                .all(|block| !block.streaming && block.draft.is_empty())
        );
        canvas
    };
    let expected = run(vec![text]);
    for (at, _) in text.char_indices() {
        let (a, b) = text.split_at(at);
        assert_eq!(run(vec![a, b]), expected, "split at {at} of {text:?}");
    }
    assert_eq!(
        run(text.split("").collect()),
        expected,
        "single characters of {text:?}"
    );
    expected
}

fn read(text: &str) -> Canvas {
    read_onto(&Canvas::default(), text)
}

#[test]
fn iframe_and_embed_stream_as_one_persisted_json_kind() {
    for kind in ["iframe", "embed"] {
        let canvas = read(&format!(
            "<block id=\"demo\" type=\"{kind}\">\n{{\"src\":\"https://example.org/embed\"}}\n</block>\n"
        ));
        let block = &canvas.blocks[0];
        assert_eq!(block.kind, Kind::Iframe);
        assert!(block.kind.is_json());
        assert_eq!(block.kind.as_str(), "iframe");
        assert_eq!(serde_json::to_value(block.kind).unwrap(), "iframe");
    }
}

fn bodies(canvas: &Canvas) -> Vec<(&str, &str)> {
    canvas
        .blocks
        .iter()
        .map(|block| (block.id.as_str(), block.body.as_str()))
        .collect()
}

const CHART: &str =
    r#"{"kind":"line","x":["Jan"],"series":[{"name":"A","data":[1]}],"params":{"b":1,"a":2}}"#;

#[test]
fn reads_a_whole_reply() {
    let text = format!(
        "<canvas title=\"Umsatz &amp; Co\"/>\r\n<block id=\"text\" type=\"text\">\r\n\r\n# Größe 📈\r\n\r\n  - a < b\r\n\r\n</block>\r\n\
         <block width='half' title='Umsatz \"2026\"' type=chart id=Umsatz_Ä after=text>\n{CHART}\n</block>"
    );
    let canvas = read(&text);
    assert_eq!(canvas.title.as_deref(), Some("Umsatz & Co"));
    assert_eq!(
        bodies(&canvas),
        [("text", "# Größe 📈\n\n  - a < b"), ("umsatz-ae", CHART)]
    );
    let chart = &canvas.blocks[1];
    assert_eq!(
        (chart.kind, chart.width, chart.title.as_deref()),
        (Kind::Chart, Width::Half, Some("Umsatz \"2026\""))
    );
}

#[test]
fn tolerates_sloppy_tags() {
    // Everything in a fence, a missing closing tag, one-line blocks, an unknown type.
    let canvas = read(
        "```xml\n<block id=\"a\" type=\"text\">\nEins\n\n<block id=\"b\" type=\"poem\">Zwei</block>\n\
         <block id=\"c\" type=\"text\">Drei\nVier\n</block>\n<block id='d' type='svg'>```svg\n<svg></svg>\n```\n</block>\n```\n",
    );
    assert_eq!(
        bodies(&canvas),
        [
            ("a", "Eins"),
            ("b", "Zwei"),
            ("c", "Drei\nVier"),
            ("d", "<svg></svg>")
        ]
    );

    let canvas = read(&format!(
        "<block id=\"a\" type=\"chart\">\n```json\n{CHART}\n```\n</block>\n<block id=\"b\" type=\"stats\">\n{{}}</block>\n"
    ));
    assert_eq!(bodies(&canvas), [("a", CHART), ("b", "{}")]);

    let canvas = read(
        "<block\n  id=\"a\"\n  type=\"text\"\n>\nx\n</block>\n<block type=text title=\"Mein Block>\ny\n</block>",
    );
    assert_eq!(bodies(&canvas), [("a", "x"), ("mein-block", "y")]);
}

#[test]
fn closing_tags_count_only_alone() {
    let canvas = read(
        "<block id=\"a\" type=\"text\">\nEin </block> im Text</block>\n</blocks>\n<b\n```\ncode\n```\n  </block>  \n",
    );
    assert_eq!(
        bodies(&canvas),
        [(
            "a",
            "Ein </block> im Text</block>\n</blocks>\n<b\n```\ncode\n```"
        )]
    );
}

#[test]
fn collects_stray_text_in_one_note_per_reply() {
    let reply = "Hallo!\n<block id=\"a\" type=\"text\">\nA\n</block>\n\nSo geht es:\n```rust\nfn main() {}\n```\nFertig.";
    let canvas = read(reply);
    let note = "Hallo!\n\nSo geht es:\n```rust\nfn main() {}\n```\nFertig.";
    assert_eq!(bodies(&canvas), [("notiz", note), ("a", "A")]);
    let canvas = read_onto(&canvas, "Noch etwas");
    assert_eq!(
        bodies(&canvas),
        [("notiz", note), ("a", "A"), ("notiz-2", "Noch etwas")]
    );
}

#[test]
fn changes_existing_blocks() {
    let mut base = read(&format!(
        "<block id=\"a\" type=\"chart\" title=\"Alt\" width=\"half\">\n{CHART}\n</block>\n<block id=\"b\" type=\"text\">\nB\n</block>"
    ));
    let pin = crate::model::Pin {
        x: 1.,
        y: 2.,
        w: None,
    };
    base.blocks[0].pin = Some(pin);

    let canvas = read_onto(
        &base,
        "<patch id=\"a\">\n{\"kind\":\"bar\",\"x\":null,\"params\":{\"b\":{\"min\":0}},\"title\":\"Neu\"}\n</patch>\n<remove id=\"b\"/><clear/> kein Tag",
    );
    assert_eq!(
        canvas.blocks[0].body,
        r#"{"kind":"bar","series":[{"name":"A","data":[1]}],"params":{"b":{"min":0},"a":2}}"#
    );
    assert_eq!(canvas.blocks[0].title.as_deref(), Some("Neu"));
    assert_eq!(bodies(&canvas)[1..], [("notiz", "<clear/> kein Tag")]);

    assert_eq!(
        read_onto(
            &base,
            "<patch id=\"a\">{\"kind\":</patch>\n<patch id=\"b\">{}</patch>\n<patch id=\"zz\">{}</patch>"
        ),
        base
    );
    let canvas = read_onto(
        &base,
        "<block id=\"new\" type=\"text\" after=\"a\">\nN\n</block>\n<block id=\"a\" type=\"chart\">\n{}\n</block>",
    );
    assert_eq!(bodies(&canvas), [("a", "{}"), ("new", "N"), ("b", "B")]);
    let a = &canvas.blocks[0];
    assert_eq!(
        (a.pin, a.width, a.title.as_deref()),
        (Some(pin), Width::Half, Some("Alt"))
    );
    assert!(
        read_onto(&base, "<remove id=\"a\"/><clear/>")
            .blocks
            .is_empty()
    );
}

#[test]
fn keeps_the_old_drawing_until_the_new_one_is_complete() {
    let mut canvas = read(&format!(
        "<block id=\"a\" type=\"chart\">\n{CHART}\n</block>\n<block id=\"b\" type=\"text\">\nalt\n</block>"
    ));
    let mut parser = Parser::default();
    let mut feed = |canvas: &mut Canvas, text: &str| {
        parser
            .feed(text)
            .into_iter()
            .for_each(|op| drop(canvas.apply(op)))
    };
    feed(&mut canvas, "<block id=\"a\" type=\"chart\">\n{\"kind\":");
    let a = &canvas.blocks[0];
    assert_eq!(
        (a.streaming, a.body.as_str(), a.draft.as_str()),
        (true, CHART, "{\"kind\":")
    );
    feed(
        &mut canvas,
        "\"bar\"}\n</block>\n<block id=\"b\" type=\"text\">\nne",
    );
    assert_eq!(bodies(&canvas), [("a", "{\"kind\":\"bar\"}"), ("b", "ne")]);
    // New blocks show their unfinished body.
    feed(
        &mut canvas,
        "u\n</block>\n<block id=\"c\" type=\"svg\">\n<svg><rect",
    );
    assert_eq!(bodies(&canvas)[1..], [("b", "neu"), ("c", "<svg><rect")]);
    // A cancelled replacement keeps the old content.
    replay(
        &mut canvas,
        ["<block id=\"a\" type=\"chart\">\n{\"kind\":\"pi"],
    );
    assert_eq!(canvas.blocks[0].body, "{\"kind\":\"bar\"}");
}

#[test]
fn text_streams_as_it_arrives() {
    let mut parser = Parser::default();
    parser.feed("<block id=\"a\" type=\"text\">\n");
    for piece in ["Hal", "lo ", "<b", "\n<x"] {
        let text: String = parser
            .feed(piece)
            .iter()
            .map(|op| match op {
                Op::Append { text, .. } => text.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(text, piece);
    }
    assert!(parser.feed("\n</blo").is_empty());
}

#[test]
fn describes_the_canvas_for_the_agent() {
    let mut canvas = read(
        "<canvas title=\"T\"/>\n<block id=\"a\" type=\"text\" title=\"&quot;x&quot;\">\nA\n</block>",
    );
    canvas.blocks[0].body = "vorher\n</block>\n <clear/>".into();
    assert_eq!(
        canvas.describe(&["a".into(), "weg".into()]),
        "<canvas title=\"T\">\n<block id=\"a\" type=\"text\" title=\"&quot;x&quot;\" width=\"full\">\nvorher\n\\</block>\n\\<clear/>\n</block>\n</canvas>\n<selected>a</selected>"
    );
    canvas.blocks[0].body = "ä".repeat(500_000);
    let text = canvas.describe(&[]);
    assert!(text.len() < 20_000 && text.contains("[truncated, 494000 more characters"));
}

#[test]
fn layout_tags_stream_and_the_agent_sees_the_result() {
    let c = read(
        r#"<block id="a" type="form">{"values":{"a":1}}</block>
<block id="b" type="grid">{"rows":[]}</block>
<patch id="a">{"values":{"a":7}}</patch>
<layout action="group" ids="a,b" name="sales"/>
<layout action="connect" ids="a" to="b"/>
<layout action="move"
 ids="b" x="125" y="-25"/>
<layout action="resize" ids="b" w="504"/>"#,
    );
    assert_eq!(c.blocks[0].kind, Kind::Form);
    assert_eq!(c.blocks[1].kind, Kind::Grid);
    assert_eq!(c.blocks[0].body, r#"{"values":{"a":7}}"#);
    assert_eq!(c.blocks[0].connections, ["b"]);
    assert!(c.blocks.iter().all(|b| b.group.as_deref() == Some("sales")));
    let space = Space { left: 30., top: 10., right: 820., bottom: 620. };
    let frames = HashMap::from([("a".into(), space)]);
    let snapshot = c.describe_spatial(&[], &frames, Some(space));
    assert!(snapshot.contains(r#"viewport="30.0,10.0,820.0,620.0""#));
    assert!(snapshot.contains(r#"frame="30.0,10.0,820.0,620.0" group="sales" connects="b""#));
    assert!(snapshot.contains(r#"x="125.0" y="-25.0" w="504.0""#));
    let updated = read_onto(&c, "<remove id=\"b\"/>");
    assert!(updated.blocks[0].connections.is_empty());
}

#[test]
fn layout_uses_measured_geometry_and_newer_commands_override_stale_frames() {
    let mut c = read("<block id=a>A</block>\n<block id=b>B</block>\n<block id=c>C</block>");
    let frames = HashMap::from([
        ("a".into(), Space { left: 0., top: 10., right: 300., bottom: 130. }),
        ("b".into(), Space { left: 500., top: 40., right: 750., bottom: 190. }),
        ("c".into(), Space { left: 0., top: 340., right: 400., bottom: 470. }),
    ]);
    let view = Space { left: -20., top: 10., right: 1000., bottom: 690. };
    let run = |c: &mut Canvas, input: &str| {
        let op = Parser::default().feed(&format!("<layout {input}/>\n")).pop().unwrap();
        c.apply_spatial(op, &frames, Some(view))
    };
    assert_eq!(run(&mut c, "action=dashboard ids=* columns=2 gap=20"), ["a", "b", "c"]);
    assert_eq!(c.blocks[0].pin.unwrap().w, Some(500.));
    assert_eq!(c.blocks[1].pin.unwrap().x, 500.);
    assert_eq!(c.blocks[2].pin.unwrap().y, 180.);
    run(&mut c, "action=resize ids=a factor=2");
    run(&mut c, "action=move ids=b anchor=a side=right");
    assert_eq!(c.blocks[1].pin.unwrap().x, 1012.);
    run(&mut c, "action=align ids=a,c edge=bottom");
    assert_eq!(c.blocks[2].pin.unwrap().y, 0.);
    run(&mut c, "action=group ids=a,b name=pair");
    run(&mut c, "action=move ids=@pair x=0 y=200");
    assert_eq!(c.blocks[1].pin.unwrap().x, 1032.);
    assert_eq!(c.blocks[1].pin.unwrap().y, 200.);
    assert_eq!(run(&mut c, "action=duplicate ids=a new=copy"), ["copy"]);
    assert_eq!(c.blocks[3].body, "A");
    assert!(c.blocks[3].group.is_none());
    assert!(run(&mut c, "action=duplicate ids=a new=copy").is_empty());
    run(&mut c, "action=unpin ids=@pair");
    assert_eq!(c.blocks[0].space, Some(view));
    assert!(c.blocks[1].pin.is_none());
}

#[test]
fn duplicates_rebind_local_formulas_and_keep_external_sources() {
    let c = read(
        r#"<block id="a" type="widget">
{"cells":[{"$ref":"a.values.n"},{"$ref":"a2.values.n"}]}
</block>
<layout action="duplicate" ids="a" new="variant"/>"#,
    );
    let body: Value = serde_json::from_str(&c.blocks[1].body).unwrap();
    assert_eq!(body["cells"][0]["$ref"], "variant.values.n");
    assert_eq!(body["cells"][1]["$ref"], "a2.values.n");
}

#[test]
fn invalid_layout_commands_are_ignored_and_markdown_does_not_execute_them() {
    let c = read("<block id=a>\n<layout action=move ids=a x=100/>\n</block>");
    assert!(c.describe(&[]).contains("\\<layout "));
    assert_eq!(read_onto(&c, r#"<layout action="move" ids="a" x="NaN"/>
<layout action="resize" ids="a" factor="-1"/>
<layout action="connect" ids="a" to="a"/>
<layout action="move" ids="a" anchor="absent" side="right"/>
<layout action="resize" ids="a" w="9999999"/>"#), c);
}

#[test]
fn survives_any_input() {
    // A small deterministic generator is enough to shuffle the interesting pieces.
    let pieces = [
        "<",
        ">",
        "/",
        "\"",
        "'",
        "=",
        "\n",
        "\r\n",
        " ",
        "ä",
        "```",
        "<block",
        " id=",
        "x",
        " type=\"svg\"",
        "</block>",
        "<patch id=x>",
        "</patch>",
        "<clear/>",
        "<canvas title=",
        "{\"a\":1}",
        "📈",
        "<remove id=\"x\"/>",
    ];
    let mut seed = 7u32;
    for _ in 0..400 {
        let text: String = (0..14)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                pieces[(seed >> 16) as usize % pieces.len()]
            })
            .collect();
        read(&text).describe(&[]);
    }
}

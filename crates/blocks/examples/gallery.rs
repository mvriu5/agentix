//! Shows every kind of block: `gallery <page> [scale] [width] [mouse]`.
//! `mouse` plays events in window pixels: "300,200" moves there, "300,200-400,200" drags
//! and copies, a trailing "+" keeps the button pressed.
//! Pages: text, tables, live, lines, bars, round, scatter, functions, media, stats, animate, errors.

use agentix_blocks::{BlockEvent, BlockView, theme};
use agentix_core::model::{Block, Kind};
use gpui::{
    App, Bounds, Context, Entity, IntoElement, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PlatformInput, Render, Window, WindowBounds, WindowOptions, div,
    point, prelude::*, px, size,
};
use std::{path::PathBuf, time::Duration};

const TEXT: &str = r#"# Wärmepumpe oder Gasheizung?

Eine Wärmepumpe holt den größten Teil ihrer Energie **aus der Umgebung** und braucht dafür nur wenig Strom. Entscheidend ist die *Jahresarbeitszahl*: Sie sagt, wie viele Kilowattstunden Wärme aus einer Kilowattstunde Strom werden. Mehr dazu beim [Umweltbundesamt](https://www.umweltbundesamt.de) oder unter https://example.com/waerme.

## Worauf es ankommt

Das Haus muss nicht perfekt gedämmt sein, aber die **Vorlauftemperatur** sollte unter `55 °C` bleiben. Mit `heizlast(m2, dämmung)` lässt sich das ~~raten~~ rechnen.

- Große Heizkörper oder eine Fußbodenheizung
- Ein Platz für das Außengerät, der den gesetzlichen Abstand zum Nachbarn einhält und an dem das Geräusch auch nachts niemanden stört
  - mindestens 3 m in den meisten Ländern
  - besser an der Straßenseite
- Genug Leistung im Hausanschluss

### Nächste Schritte

1. Heizlast berechnen lassen
2. Drei Angebote einholen
3. Förderung **vor** dem Auftrag beantragen

- [x] Energieausweis gefunden
- [ ] Verbrauch der letzten drei Jahre

> Die billigste Kilowattstunde ist die, die gar nicht erst gebraucht wird.

```python
def kosten(kwh: float, preis: float = 0.32) -> float:
    """Stromkosten im Jahr"""
    return round(kwh * preis, 2)
```
"#;

const TABLES: &str = r#"## Vergleich

| Modell | Leistung | Preis | Bemerkung |
|---|---|---|---|
| Vaillant aroTHERM plus | 7 kW | 9.840 € | Sehr leise, Kältemittel Propan |
| Viessmann Vitocal 250-A | 10 kW | 11.200 € | Gute Regelung, dafür ein großes Außengerät mit entsprechend viel Platzbedarf |
| Bosch CS7000 | 7 kW | 8.950 € | – |

| Jahr | Umsatz | Anteil |
|:--|--:|--:|
| 2024 | 1.204,5 | +8 % |
| 2025 | 980 | −12 % |
"#;

fn block(kind: Kind, body: &str) -> Block {
    Block { id: "b".into(), kind, body: body.into(), ..Default::default() }
}

fn page(name: &str) -> Vec<(Block, bool)> {
    let chart = |body: &str| (block(Kind::Chart, body), false);
    let half = |body: &str| (block(Kind::Chart, body), true);
    let logo = r##"<svg viewBox="0 0 760 240"><g font-family="Geist"><rect x="10" y="80" width="180" height="72" rx="10" fill="none" stroke="#e5e7eb" stroke-width="1.5"/><text x="100" y="112" font-size="15" font-weight="600" text-anchor="middle" fill="#111827">Anfrage</text><text x="100" y="134" font-size="13" text-anchor="middle" fill="#6b7280">vom Nutzer</text><path d="M190 116 H280" stroke="#2a78d6" stroke-width="1.5"/><path d="M272 110 L280 116 L272 122" fill="none" stroke="#2a78d6" stroke-width="1.5"/><rect x="290" y="80" width="180" height="72" rx="10" fill="#2a78d6"/><text x="380" y="121" font-size="15" font-weight="500" text-anchor="middle" fill="#ffffff">Agent & Werkzeuge</text><path d="M470 116 H560" stroke="#2a78d6" stroke-width="1.5"/><path d="M552 110 L560 116 L552 122" fill="none" stroke="#2a78d6" stroke-width="1.5"/><circle cx="640" cy="116" r="60" fill="none" stroke="#e5e7eb" stroke-width="1.5"/><text x="640" y="121" font-size="15" text-anchor="middle" fill="#111827">Fläche → ✓</text><text x="10" y="220" font-family="Geist Mono" font-size="13" fill="#6b7280">block.kind = svg</text></g></svg>"##;
    match name {
        "text" => vec![(block(Kind::Text, TEXT), false)],
        "iframe" => vec![
            (block(Kind::Iframe, r#"{"src":"https://example.org/embed","label":"Interaktive Demo","description":"Zeitleiste erkunden"}"#), true),
            (block(Kind::Text, "[Im Browser ansehen](https://example.org/)"), true),
        ],
        "tables" => vec![(block(Kind::Text, TABLES), false)],
        "live" => ["Ein **halb fer", "| Stadt | Einw", "| Stadt | Einwohner |\n|---|---|\n| Berlin | 3.700.000 |\n| Ham", "Siehe [die Quelle](https://exam", "- eins\n- zwei\n-", "```rust\nfn main() {"]
            .into_iter()
            .map(|body| (Block { streaming: true, ..block(Kind::Text, body) }, true))
            .chain([
                (Block { streaming: true, ..block(Kind::Svg, &logo[..logo.len() * 6 / 10]) }, false),
                (Block { streaming: true, ..block(Kind::Chart, "{\"kind\":\"bar\"") }, true),
                (Block { streaming: true, ..block(Kind::Stats, "{") }, true),
            ])
            .collect(),
        "lines" => vec![
            chart(r#"{"kind":"line","x":["Jan","Feb","Mär","Apr","Mai","Jun","Jul","Aug","Sep","Okt","Nov","Dez"],"series":[{"name":"2026","data":[12,18.5,17,null,24,31,35.2,33,38,41,44,52.4]},{"name":"2025","data":[10,11,13,15,14,18,21,20,19,24,26,25]}],"unit":"€","markers":[{"y":40,"label":"Ziel"},{"x":"Jun","label":"Start"}],"y_title":"Umsatz in Tausend"}"#),
            half(r#"{"kind":"area","stacked":true,"x":[2018,2019,2020,2021,2022,2023,2024],"series":[{"name":"Wind","data":[110,126,132,114,125,142,136]},{"name":"Solar","data":[46,47,51,50,61,62,72]},{"name":"Biomasse","data":[45,45,46,44,44,43,41]}],"unit":"TWh","height":260}"#),
            half(r#"{"kind":"area","x":["Mo","Di","Mi","Do","Fr","Sa","So"],"series":[{"name":"Besucher","data":[1200000,1450000,1390000,1700000,1810000,900000,650000]}],"height":260}"#),
        ],
        "bars" => vec![
            half(r#"{"kind":"bar","x":["Jan","Feb","Mär","Apr","Mai"],"series":[{"name":"Umsatz","data":[12.5,18,9,-4,22]}],"unit":"€","height":240}"#),
            half(r#"{"kind":"bar","x":["Berlin","Hamburg","München","Köln"],"series":[{"name":"2024","data":[320,210,280,190]},{"name":"2025","data":[350,205,310,220]},{"name":"2026","data":[390,240,300,260]}],"unit":"kWh","height":240}"#),
            half(r#"{"kind":"bar","stacked":true,"x":["Q1","Q2","Q3","Q4"],"series":[{"name":"Neu","data":[40,55,60,72]},{"name":"Bestand","data":[80,82,79,90]},{"name":"Kündigungen","data":[-12,-18,-9,-20],"color":"gray"}],"height":260}"#),
            half(r#"{"kind":"bar","x":["Januar bis März","April bis Juni","Juli bis September","Oktober bis Dezember","Gesamtes Geschäftsjahr"],"series":[{"name":"Ist","data":[12000,15000,14000,19000,16000]},{"name":"Plan","kind":"line","data":[13000,14000,15000,17000,18000]}],"unit":"€","height":260}"#),
            half(r#"{"kind":"bar","horizontal":true,"x":["Vereinigte Staaten von Amerika","China","Deutschland","Indien"],"series":[{"name":"BIP","data":[28.7,18.5,4.7,3.9]}],"unit":"Bio. $"}"#),
            half(r#"{"kind":"bar","horizontal":true,"stacked":true,"x":["Vertrieb","Entwicklung","Verwaltung"],"series":[{"name":"Personal","data":[120,340,80]},{"name":"Sachkosten","data":[60,90,40]}],"unit":"€","markers":[{"y":300,"label":"Budget"}]}"#),
        ],
        "round" => vec![
            chart(r#"{"kind":"donut","x":["Miete","Lebensmittel","Mobilität","Freizeit","Sparen"],"series":[{"data":[980,420,260,180,400]}],"unit":"€"}"#),
            half(r#"{"kind":"pie","x":["Wind","Solar","Biomasse","Wasser","Kohle","Gas","Kernkraft","Öl","Müll","Sonstige"],"series":[{"data":[31,14,9,4,22,13,1.5,1,1.2,0.9]}],"unit":"%"}"#),
            half(r#"{"kind":"donut","x":["Ja","Nein"],"series":[{"data":[1240000,860000]}],"unit":"Stimmen"}"#),
        ],
        "scatter" => vec![
            half(r#"{"kind":"scatter","series":[{"name":"Altbau","data":[[45,680],[62,840],[70,910],[85,1240],[92,1180],[110,1490],[58,790]]},{"name":"Neubau","data":[[40,820],[55,990],[73,1300],[88,1510],[104,1890],[66,1190]]}],"unit":"€","x_title":"Wohnfläche in m²","y_title":"Kaltmiete"}"#),
            half(r#"{"kind":"line","x":[0,0.5,1,2,4,8,16],"series":[{"name":"Messung","data":[1.2,1.25,1.31,1.4,1.62,1.9,2.4]}],"unit":"km/h im Mittel","x_title":"Stunden"}"#),
            chart(&many_labels()),
        ],
        "functions" => vec![
            chart(r#"{"kind":"line","domain":[-10,10],"params":{"a":{"value":2,"min":0,"max":5,"step":0.1,"label":"Amplitude"},"b":{"value":1,"min":0.2,"max":4,"step":0.1,"label":"Frequenz"}},"series":[{"name":"a·sin(b·x)","formula":"a*sin(b*x)"},{"name":"Hüllkurve","formula":"a*exp(-x^2/20)","color":"gray"}]}"#),
            half(r#"{"kind":"line","domain":[-6,6],"series":[{"name":"tan(x)","formula":"tan(x)"},{"name":"1/x","formula":"1/x"}],"height":260}"#),
            half(r#"{"kind":"area","domain":[0,30],"params":{"z":{"value":5,"min":0,"max":12,"step":0.25,"label":"Zins in Prozent"}},"series":[{"name":"Kapital","formula":"10000*(1+z/100)^x"}],"unit":"€","x_title":"Jahre","height":260}"#),
        ],
        "media" => vec![
            (block(Kind::Svg, logo), false),
            (block(Kind::Image, r#"{"src":"https://www.gstatic.com/webp/gallery/1.jpg","alt":"Ein Fjord in Norwegen"}"#), true),
            (block(Kind::Image, r#"{"src":"crates/blocks/fehlt.png","alt":"Lokale Datei"}"#), true),
            (block(Kind::Image, r#"{"src":"https://example.com/kein-bild","alt":"Kaputter Link"}"#), true),
        ],
        "stats" => vec![
            (block(Kind::Stats, r#"{"items":[{"label":"Umsatz","value":"1,2 Mio. €","change":"+8 %","trend":"up","good":true},{"label":"Kosten","value":"840.000 €","change":"+3 %","trend":"up","good":false},{"label":"Kunden","value":"12.840","change":"unverändert","trend":"flat"},{"label":"Marge","value":"30 %"}]}"#), false),
            (block(Kind::Stats, r#"{"items":[{"label":"Temperatur","value":"21,5°"},{"label":"Regen","value":"4 mm","change":"weniger als gestern","trend":"down","good":true},{"label":"Wind","value":"18 km/h"}]}"#), true),
        ],
        "animate" => vec![
            half(r#"{"kind":"bar","x":["A","B","C"],"series":[{"name":"Eins","data":[10,20,15]}]}"#),
            half(r#"{"kind":"line","x":["A","B","C"],"series":[{"name":"Eins","data":[10,20,15]},{"name":"Zwei","data":[5,8,30]}]}"#),
            half(r#"{"kind":"donut","x":["A","B","C"],"series":[{"data":[10,20,15]}]}"#),
        ],
        _ => vec![
            half("{kaputt"),
            half(r#"{"kind":"bar","series":[]}"#),
            half(r#"{"kind":"line","series":[{"formula":"foo(x"}]}"#),
            (block(Kind::Svg, "<svg><g></svg>"), true),
            (block(Kind::Stats, "{}"), true),
            (block(Kind::Image, r#"{"src":"\\\\server\\a.png"}"#), true),
        ],
    }
}

fn many_labels() -> String {
    let days: Vec<String> = (1..=60).map(|i| format!("\"Tag Nummer {i}\"")).collect();
    let data: Vec<String> =
        (1..=60).map(|i| format!("{:.1}", 50. + f64::from(i) * 0.4 + 9. * f64::from(i).sin())).collect();
    format!(
        r#"{{"kind":"bar","x":[{}],"series":[{{"name":"Werte","data":[{}]}}],"height":220}}"#,
        days.join(","),
        data.join(",")
    )
}

/// Moves, or presses and drags, without touching the real mouse.
fn play(script: &str, window: &mut Window, cx: &mut App) {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    let place = |text: &str| {
        let (x, y) = text.split_once(',').expect("x,y");
        point(px(x.parse().expect("x")), px(y.parse().expect("y")))
    };
    let move_to = |position, pressed_button| {
        PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button, modifiers })
    };
    let hold = script.ends_with('+');
    let mut places = script.trim_end_matches('+').split('-').map(place);
    let mut at = places.next().expect("a place");
    window.dispatch_event(move_to(at, None), cx);
    window.draw(cx).clear(cx);
    let Some(to) = places.next() else { return };
    let down = MouseDownEvent { button, position: at, modifiers, click_count: 1, first_mouse: false };
    window.dispatch_event(PlatformInput::MouseDown(down), cx);
    for i in 1..=4 {
        window.draw(cx).clear(cx);
        let step = at + (to - at) * (i as f32 / 4.);
        window.dispatch_event(move_to(step, Some(button)), cx);
    }
    at = to;
    window.draw(cx).clear(cx);
    if !hold {
        let up = MouseUpEvent { button, position: at, modifiers, click_count: 1 };
        window.dispatch_event(PlatformInput::MouseUp(up), cx);
        window.draw(cx).clear(cx);
    }
}

/// What the "animate" page turns into after a second.
fn changed(index: usize) -> &'static str {
    [
        r#"{"kind":"bar","x":["A","B","C","D"],"series":[{"name":"Eins","data":[25,5,18,30]}]}"#,
        r#"{"kind":"line","x":["A","B","C","D"],"series":[{"name":"Eins","data":[14,9,40,35]},{"name":"Zwei","data":[5,18,20,60]}]}"#,
        r#"{"kind":"donut","x":["A","B","C"],"series":[{"data":[30,5,15]}]}"#,
    ][index]
}

struct Gallery {
    views: Vec<(Entity<BlockView>, bool)>,
    scale: f32,
    width: f32,
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let s = |v: f32| px(v * self.scale);
        let width = self.width;
        div()
            .id("page")
            .size_full()
            .overflow_y_scroll()
            .bg(theme::surface())
            .p(s(32.))
            .child(div().flex().flex_wrap().items_start().gap(s(32.)).w(s(width)).children(
                self.views.iter().map(|(view, half)| {
                    div().w(s(if *half { (width - 32.) / 2. } else { width })).child(view.clone())
                }),
            ))
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let name = args.get(1).cloned().unwrap_or_else(|| "text".into());
    let number = |i: usize, or: f32| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    let (scale, width) = (number(2, 1.), number(3, 1120.));
    gpui_platform::application().run(move |cx: &mut App| {
        cx.text_system()
            .add_fonts(vec![
                include_bytes!("../../app/fonts/Geist400.ttf").as_slice().into(),
                include_bytes!("../../app/fonts/Geist500.ttf").as_slice().into(),
                include_bytes!("../../app/fonts/Geist600.ttf").as_slice().into(),
                include_bytes!("../../app/fonts/GeistMono400.ttf").as_slice().into(),
            ])
            .expect("fonts");
        let bounds = Bounds::centered(None, size(px(width * scale + 64. * scale + 20.), px(980.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            focus: false,
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            if let Some(script) = args.get(4).cloned() {
                window
                    .spawn(cx, async move |cx| {
                        cx.background_executor().timer(Duration::from_millis(1200)).await;
                        cx.update(|window, cx| play(&script, window, cx)).ok();
                    })
                    .detach();
            }
            cx.new(|cx| {
                let base = PathBuf::from(".");
                let views: Vec<_> = page(&name)
                    .into_iter()
                    .map(|(block, half)| {
                        let view = cx.new(|cx| BlockView::new(&block, base.clone(), cx));
                        view.update(cx, |view, cx| view.set_scale(scale, cx));
                        cx.subscribe(&view, |_, _, event: &BlockEvent, _| match event {
                            BlockEvent::Reference(_) | BlockEvent::OpenTool | BlockEvent::Action(_) | BlockEvent::Highlight(_) => {},
                            BlockEvent::Edited(body) => println!("edited {body}"),
                            BlockEvent::Preview(url) => println!("preview {url}"),
                            BlockEvent::Embed(url) => println!("embed {url}"),
                            BlockEvent::Resized => println!("resized"),
                        })
                        .detach();
                        (view, half)
                    })
                    .collect();
                if name == "animate" {
                    let views: Vec<_> = views.iter().map(|v| v.0.clone()).collect();
                    cx.spawn(async move |_, cx| {
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                        for (i, view) in views.iter().enumerate() {
                            view.update(cx, |view, cx| view.set_block(&block(Kind::Chart, changed(i)), cx));
                        }
                    })
                    .detach();
                }
                Gallery { views, scale, width }
            })
        })
        .detach_and_log_err(cx);
    });
}

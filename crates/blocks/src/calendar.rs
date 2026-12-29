//! Gregorian month grid with an agenda. Dates are local calendar days, not instants.
use crate::{BlockView, note, theme};
use gpui::{AnyElement, Context, FontWeight, MouseButton, Window, div, prelude::*, px};
use serde_json::Value;

const MONTHS: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Month {
    year: usize,
    number: usize,
}

impl Month {
    fn parse(text: &str) -> Option<Self> {
        let (year, number) = text.split_once('-')?;
        if year.len() != 4
            || number.len() != 2
            || !year
                .bytes()
                .chain(number.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let year = year.parse().ok()?;
        let number = number.parse().ok()?;
        (year > 0 && (1..=12).contains(&number)).then_some(Self { year, number })
    }

    fn key(self) -> String {
        format!("{:04}-{:02}", self.year, self.number)
    }

    fn adjacent(self, step: isize) -> Option<Self> {
        let index = ((self.year - 1) * 12 + self.number - 1).checked_add_signed(step)?;
        (index < 9999 * 12).then_some(Self {
            year: index / 12 + 1,
            number: index % 12 + 1,
        })
    }

    fn days(self) -> usize {
        let y = self.year;
        match self.number {
            2 if y.is_multiple_of(400) || y.is_multiple_of(4) && !y.is_multiple_of(100) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    /// January 1 of year 1 was a Monday in the proleptic Gregorian calendar.
    fn offset(self) -> usize {
        let years = self.year - 1;
        let before = years * 365 + years / 4 - years / 100 + years / 400;
        let current: usize = (1..self.number)
            .map(|number| Self { number, ..self }.days())
            .sum();
        (before + current) % 7
    }

    fn day(self, text: &str) -> Option<usize> {
        let (prefix, day) = text.rsplit_once('-')?;
        if Self::parse(prefix)? != self
            || day.len() != 2
            || !day.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let day = day.parse().ok()?;
        (1..=self.days()).contains(&day).then_some(day)
    }
}

pub(super) fn render(
    json: &Value,
    scale: f32,
    _: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let events = json["events"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if events.len() > 512 {
        return note("Bitte teile die Termine auf mehrere Kalender auf.", scale);
    }
    let Some(month) = json["month"].as_str().and_then(Month::parse).or_else(|| {
        events
            .iter()
            .find_map(|e| Month::parse(e["date"].as_str()?.rsplit_once('-')?.0))
    }) else {
        return note("Bitte einen Monat im Format JJJJ-MM angeben.", scale);
    };
    let selected = json["selected"].as_str().and_then(|date| month.day(date));
    let mut agenda: Vec<_> = events
        .iter()
        .filter_map(|event| {
            let day = month.day(event["date"].as_str()?)?;
            Some((day, event["time"].as_str().unwrap_or(""), event))
        })
        .collect();
    agenda.sort_by_key(|&(day, time, _)| (day, time));
    let mut busy = [false; 32];
    for &(day, _, _) in &agenda {
        busy[day] = true;
    }
    let s = move |n: f32| px(n * scale);
    let mut title = div().flex().items_center().gap(s(4.)).mb(s(10.)).child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .child(format!("{} {}", MONTHS[month.number - 1], month.year)),
    );
    for (step, arrow, id) in [(-1, "←", "prev-month"), (1, "→", "next-month")] {
        if let Some(target) = month.adjacent(step) {
            title = title.child(
                div()
                    .id(id)
                    .size(s(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .rounded(s(6.))
                    .text_color(theme::muted())
                    .hover(|el| el.bg(theme::subtle()).text_color(theme::accent()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.edit("/month", Value::String(target.key()), cx)
                    }))
                    .child(arrow),
            );
        }
    }
    let mut root = div().w_full().child(title).child(
        div().flex().children(
            ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"]
                .into_iter()
                .map(|day| {
                    div()
                        .flex_1()
                        .text_center()
                        .text_color(theme::muted())
                        .text_size(s(12.))
                        .child(day)
                }),
        ),
    );
    let offset = month.offset();
    for week in 0..(month.days() + offset).div_ceil(7) {
        let mut row = div().flex().mt(s(3.));
        for col in 0..7 {
            let Some(day) = (week * 7 + col + 1)
                .checked_sub(offset)
                .filter(|d| (1..=month.days()).contains(d))
            else {
                row = row.child(div().flex_1());
                continue;
            };
            let active = selected == Some(day);
            let date = format!("{}-{day:02}", month.key());
            row = row.child(
                div()
                    .id(("day", day))
                    .flex_1()
                    .cursor_pointer()
                    .rounded(s(6.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .h(s(35.))
                    .text_size(s(13.))
                    .line_height(s(19.))
                    .when(col >= 5, |el| el.text_color(theme::muted()))
                    .when(active, |el| {
                        el.bg(theme::accent()).text_color(theme::surface())
                    })
                    .when(!active, |el| el.hover(|el| el.bg(theme::subtle())))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let value = if active {
                            Value::Null
                        } else {
                            Value::String(date.clone())
                        };
                        view.edit("/selected", value, cx);
                    }))
                    .child(day.to_string())
                    .child(div().size(s(4.)).rounded_full().when(busy[day], |el| {
                        el.bg(if active {
                            theme::surface()
                        } else {
                            theme::accent()
                        })
                    })),
            );
        }
        root = root.child(row);
    }
    let mut list = div()
        .border_t_1()
        .border_color(theme::border())
        .mt(s(12.))
        .pt(s(10.));
    let mut found = false;
    for (day, time, event) in agenda {
        if selected.is_some_and(|filter| filter != day) {
            continue;
        }
        found = true;
        let detail = event["detail"].as_str().unwrap_or("");
        list = list.child(
            div()
                .flex()
                .gap(s(10.))
                .py(s(5.))
                .child(
                    div()
                        .flex_none()
                        .min_w(s(26.))
                        .text_size(s(13.))
                        .text_color(theme::accent())
                        .child(format!("{day:02}.")),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .when(!time.is_empty(), |el| el.child(note(time, scale)))
                        .child(
                            div()
                                .text_size(s(14.))
                                .line_height(s(21.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(event["title"].as_str().unwrap_or("Termin").to_owned()),
                        )
                        .when(!detail.is_empty(), |el| el.child(note(detail, scale))),
                ),
        );
    }
    if !found {
        list = list.child(note("Keine Termine", scale));
    }
    root.child(list).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentix_core::model::{Block, Kind};
    use gpui::{Modifiers, TestAppContext, point, size};
    use serde_json::json;

    #[gpui::test]
    fn clicking_a_day_and_advancing_the_month_persist(cx: &mut TestAppContext) {
        let block = Block {
            kind: Kind::Calendar,
            body: json!({"month":"2024-01","events":[]}).to_string(),
            ..Default::default()
        };
        let (view, cx) = cx.add_window_view(|_, cx| BlockView::new(&block, Default::default(), cx));
        cx.simulate_resize(size(px(560.), px(400.)));
        cx.run_until_parked();
        cx.simulate_click(point(px(40.), px(80.)), Modifiers::none());
        cx.simulate_click(point(px(545.), px(14.)), Modifiers::none());
        let edited = view.read_with(cx, |v, _| serde_json::from_str::<Value>(&v.raw).unwrap());
        assert_eq!(edited["selected"], "2024-01-01");
        assert_eq!(edited["month"], "2024-02");
    }

    #[test]
    fn weekdays_leap_years_and_navigation() {
        let feb = Month::parse("2024-02").unwrap();
        assert_eq!(feb.offset(), 3);
        assert_eq!(feb.day("2024-02-29"), Some(29));
        assert_eq!(feb.day("2024-03-01"), None);
        assert_eq!(Month::parse("1900-02").unwrap().days(), 28);
        assert_eq!(Month::parse("2000-02").unwrap().days(), 29);
        assert_eq!(
            Month::parse("2026-12").unwrap().adjacent(1).unwrap().key(),
            "2027-01"
        );
        assert_eq!(
            Month::parse("2027-01").unwrap().adjacent(-1).unwrap().key(),
            "2026-12"
        );
    }
    #[test]
    fn dates_are_strict_and_bounded() {
        for s in ["0000-01", "2024-00", "2024-13", "2024-1", "2024-+1", "🙂"] {
            assert!(Month::parse(s).is_none());
        }
        assert_eq!(Month::parse("0001-01").unwrap().adjacent(-1), None);
        assert_eq!(Month::parse("9999-12").unwrap().adjacent(1), None);
        assert_eq!(Month::parse("2025-02").unwrap().day("2025-02-29"), None);
    }
}

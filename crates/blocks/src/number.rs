//! German number formatting, round axis ticks, and reading numbers from untidy JSON.

use serde_json::Value;

/// Reads 12, "12", "1.234,5", "1,234.5" and "18 %".
pub fn lenient(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64().filter(|n| n.is_finite()),
        Value::String(text) => parse(text),
        _ => None,
    }
}

fn parse(text: &str) -> Option<f64> {
    let cleaned: String = text
        .trim()
        .replace('−', "-")
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\'')
        .collect();
    let start = cleaned.find(|c: char| c.is_ascii_digit() || c == '-' || c == '.')?;
    let number = &cleaned[start..];
    let end = number
        .char_indices()
        .find(|(i, c)| {
            let exponent = matches!(c, 'e' | 'E')
                && number[i + 1..].starts_with(|c: char| c.is_ascii_digit() || c == '-');
            !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-') || exponent)
        })
        .map_or(number.len(), |(i, _)| i);
    let number = &number[..end];
    let dots = number.matches('.').count();
    let commas = number.matches(',').count();
    let plain = match (number.rfind('.'), number.rfind(',')) {
        (Some(dot), Some(comma)) if comma > dot => number.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => number.replace(',', ""),
        (None, Some(_)) if commas == 1 => number.replace(',', "."),
        (None, Some(_)) => number.replace(',', ""),
        (Some(_), None) if dots > 1 => number.replace('.', ""),
        _ => number.to_owned(),
    };
    plain.parse().ok().filter(|n: &f64| n.is_finite())
}

/// Fixed decimals with German separators.
pub fn fixed(value: f64, decimals: usize) -> String {
    let text = format!("{:.*}", decimals, value.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    if value < 0. && text.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        out.push('−');
    }
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(digit);
    }
    if !fraction.is_empty() {
        out.push(',');
        out.push_str(fraction);
    }
    out
}

/// A single value as exact as is useful: 1.234,5 or 0,0312.
pub fn value(value: f64) -> String {
    let size = value.abs();
    if size >= 1e15 || (size > 0. && size < 1e-4) {
        return scientific(value);
    }
    let decimals = match size {
        s if s >= 1. || s == 0. => 2,
        s => (2 - s.log10().floor() as i32).clamp(2, 6) as usize,
    };
    let text = fixed(value, decimals);
    if text.contains(',') {
        text.trim_end_matches('0').trim_end_matches(',').to_owned()
    } else {
        text
    }
}

fn scientific(value: f64) -> String {
    let text = format!("{value:.2e}");
    let (number, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let number = number.trim_end_matches('0').trim_end_matches('.');
    let exponent: String = exponent
        .chars()
        .map(|c| match c {
            '-' => '⁻',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            c => c
                .to_digit(10)
                .and_then(|d| char::from_u32(0x2070 + d))
                .unwrap_or(c),
        })
        .collect();
    format!("{}·10{exponent}", number.replace('.', ",").replace('-', "−"))
}

/// Puts the unit behind a number. A percent sign and words get a narrow gap, a degree sign none.
pub fn with_unit(number: String, unit: &str) -> String {
    match unit.trim() {
        "" => number,
        unit @ ("°" | "′" | "″") => format!("{number}{unit}"),
        unit => format!("{number}\u{a0}{unit}"),
    }
}

/// Like `value`, but money keeps both cents.
pub fn amount(number: f64, unit: &str) -> String {
    let money = matches!(unit.trim(), "€" | "$" | "£" | "CHF" | "EUR" | "USD");
    let text = if money && number.fract() != 0. && (0.01..1e6).contains(&number.abs()) {
        fixed(number, 2)
    } else {
        value(number)
    };
    with_unit(text, unit)
}

/// Round values from `min` to `max`, both included if they are multiples of the step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ticks {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl Ticks {
    /// Widens the range to round values with about `count` steps.
    /// A fixed end stays exactly where it is.
    pub fn nice(min: f64, max: f64, count: usize, fixed: (Option<f64>, Option<f64>)) -> Self {
        let mut lo = fixed.0.unwrap_or(min);
        let mut hi = fixed.1.unwrap_or(max);
        if !(lo.is_finite() && hi.is_finite()) || hi < lo {
            (lo, hi) = (0., 1.);
        }
        // A flat line still needs a range around it.
        if hi - lo <= hi.abs().max(lo.abs()) * 1e-9 {
            let pad = if hi == 0. { 1. } else { hi.abs() * 0.5 };
            (lo, hi) = (lo - pad, hi + pad);
        }
        let step = round_step((hi - lo) / count.max(1) as f64);
        if fixed.0.is_none() {
            lo = (lo / step + 1e-9).floor() * step;
        }
        if fixed.1.is_none() {
            hi = (hi / step - 1e-9).ceil() * step;
        }
        Self { min: lo, max: hi, step }
    }

    pub fn values(&self) -> Vec<f64> {
        let first = (self.min / self.step - 1e-6).ceil();
        (0..100)
            .map(|i| (first + f64::from(i)) * self.step)
            .take_while(|v| *v <= self.max + self.step * 1e-6)
            .map(|v| if v.abs() < self.step * 1e-6 { 0. } else { v })
            .collect()
    }

    /// All labels share decimals and magnitude: 0,5 Mio. next to 1,0 Mio.
    pub fn label(&self, value: f64) -> String {
        let size = self.min.abs().max(self.max.abs());
        if size >= 1e15 || size < 1e-4 {
            return if value == 0. { "0".into() } else { scientific(value) };
        }
        let (factor, suffix) = match size {
            s if s >= 1e12 => (1e12, "\u{a0}Bio."),
            s if s >= 1e9 => (1e9, "\u{a0}Mrd."),
            s if s >= 1e6 => (1e6, "\u{a0}Mio."),
            _ => (1., ""),
        };
        if value == 0. {
            return "0".into();
        }
        format!("{}{suffix}", fixed(value / factor, decimals(self.step / factor)))
    }
}

/// Decimals needed to tell multiples of `step` apart.
pub fn decimals(step: f64) -> usize {
    (0..8)
        .find(|d| {
            let scaled = step.abs() * 10f64.powi(*d);
            (scaled - scaled.round()).abs() < 1e-6 * scaled.max(1.)
        })
        .unwrap_or(8) as usize
}

fn round_step(raw: f64) -> f64 {
    let power = 10f64.powf(raw.log10().floor());
    let factor = [1., 2., 2.5, 5., 10.]
        .into_iter()
        .find(|f| f * power >= raw * 0.999)
        .unwrap_or(10.);
    factor * power
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn formats_german() {
        assert_eq!(fixed(1234567.891, 2), "1.234.567,89");
        assert_eq!(fixed(-1234.5, 1), "−1.234,5");
        assert_eq!(fixed(-0.001, 1), "0,0");
        assert_eq!(fixed(100., 0), "100");
        assert_eq!(value(1234.5), "1.234,5");
        assert_eq!(value(0.03126), "0,0313");
        assert_eq!(value(0.), "0");
        assert_eq!(value(18.), "18");
        assert_eq!(value(1.25e-7), "1,25·10⁻⁷");
        assert_eq!(amount(18.5, "€"), "18,50\u{a0}€");
        assert_eq!(amount(18., " km"), "18\u{a0}km");
        assert_eq!(amount(21.5, "°"), "21,5°");
    }

    #[test]
    fn reads_untidy_numbers() {
        for (text, expected) in [
            (json!(12), Some(12.)),
            (json!("12"), Some(12.)),
            (json!("1.234,5"), Some(1234.5)),
            (json!("1,234.5"), Some(1234.5)),
            (json!("1.234.567"), Some(1234567.)),
            (json!("18,5 %"), Some(18.5)),
            (json!("€ -3"), Some(-3.)),
            (json!("1e3"), Some(1000.)),
            (json!("4 Eier"), Some(4.)),
            (json!("n/a"), None),
            (json!(""), None),
            (json!(null), None),
            (json!(true), None),
        ] {
            assert_eq!(lenient(&text), expected, "{text}");
        }
    }

    #[test]
    fn ticks_are_round_and_cover_the_data() {
        let ticks = Ticks::nice(0., 97., 5, (None, None));
        assert_eq!(ticks.values(), [0., 20., 40., 60., 80., 100.]);
        let ticks = Ticks::nice(-3.2, 7.9, 5, (None, None));
        assert!(ticks.min <= -3.2 && ticks.max >= 7.9);
        assert!(ticks.values().contains(&0.));
        // Already round ends are not widened.
        assert_eq!(Ticks::nice(0., 100., 5, (None, None)).max, 100.);
        // Fixed ends stay.
        let ticks = Ticks::nice(0., 90., 5, (Some(3.), Some(77.)));
        assert_eq!((ticks.min, ticks.max), (3., 77.));
        assert_eq!(ticks.values(), [20., 40., 60.]);
        // Degenerate input still gives something to draw.
        for (a, b) in [(5., 5.), (0., 0.), (f64::NAN, 1.), (1., f64::INFINITY), (9., 2.)] {
            let ticks = Ticks::nice(a, b, 5, (None, None));
            assert!(ticks.max > ticks.min && ticks.values().len() >= 2, "{ticks:?}");
        }
    }

    #[test]
    fn tick_labels_share_their_decimals() {
        let ticks = Ticks::nice(0., 1.2e6, 5, (None, None));
assert_eq!(ticks.label(500_000.), "0,50\u{a0}Mio.");
        let ticks = Ticks::nice(0., 1., 5, (None, None));
        assert_eq!(ticks.values().iter().map(|v| ticks.label(*v)).collect::<Vec<_>>(), ["0", "0,2", "0,4", "0,6", "0,8", "1,0"]);
        let ticks = Ticks::nice(0., 250_000., 5, (None, None));
        assert_eq!(ticks.label(50_000.), "50.000");
    }
}

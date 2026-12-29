//! Normalized coordinates keep drawings independent of the canvas zoom.
use super::{MAX_FIELDS, formula};
use crate::{
    chart::pen::{Pen, Xy},
    theme,
};
use gpui::{AnyElement, ContentMask, canvas, prelude::*, px};
use serde_json::{Value, json};

enum Shape {
    Line(Xy, Xy),
    Box(Xy, Xy),
    Dot(Xy, f32),
    Text(Xy, String),
}

fn shape(spec: &Value, vars: &Value) -> Option<Shape> {
    let number = |name: &str| {
        let value = &spec[name];
        value
            .as_f64()
            .or_else(|| {
                let expr = value.as_str()?;
                if expr.len() > 160 {
                    return None;
                }
                formula(expr, vars)
            })
            .map(|v| v.clamp(0., 100.) as f32)
    };
    let xy = (number("x")?, number("y")?);
    Some(match spec["type"].as_str()? {
        "dot" => Shape::Dot(xy, number("r").unwrap_or(4.).clamp(1., 40.)),
        "line" => Shape::Line(xy, (number("x2")?, number("y2")?)),
        "box" => Shape::Box(xy, (number("w")?, number("h")?)),
        "text" => Shape::Text(xy, super::text(&spec["value"]).chars().take(80).collect()),
        _ => return None,
    })
}

pub(super) fn render(
    shapes: &[Value],
    state: &Value,
    scale: f32,
    seconds: f32,
    running: bool,
) -> Result<AnyElement, &'static str> {
    let mut vars = json!({"t": seconds});
    for (name, value) in state.as_object().into_iter().flatten().take(MAX_FIELDS - 1) {
        if name != "t" && name.len() <= 64 && (value.is_number() || value.is_boolean()) {
            vars[name] = value.clone();
        }
    }
    let shapes: Vec<Shape> = shapes
        .iter()
        .map(|spec| shape(spec, &vars))
        .collect::<Option<_>>()
        .ok_or("Ungültige Form oder Koordinate.")?;
    Ok(canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            if running {
                window.request_animation_frame();
            }
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                let mut pen = Pen {
                    origin: bounds.origin,
                    s: scale,
                    window,
                    cx,
                };
                let at = |(x, y): Xy| {
                    (
                        x * f32::from(bounds.size.width) / 100.,
                        y * f32::from(bounds.size.height) / 100.,
                    )
                };
                for item in &shapes {
                    match item {
                        Shape::Dot(p, r) => pen.dot(at(*p), *r * scale, 0., theme::accent()),
                        Shape::Line(p, q) => {
                            pen.line(&[at(*p), at(*q)], 1.75 * scale, theme::muted())
                        }
                        Shape::Box(p, size) => pen.rounded(
                            at(*p),
                            at(*size),
                            [4. * scale; 4],
                            theme::accent().opacity(0.14),
                        ),
                        Shape::Text(p, value) => {
                            let (x, y) = at(*p);
                            let label = pen.small(value);
                            pen.text(&label, x, y);
                        }
                    }
                }
            });
        },
    )
    .w_full()
    .h(px(196. * scale))
    .into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coordinates_take_time_and_state_but_no_external_actions() {
        let vars = json!({"t":2,"speed":5});
        let dot = json!({"type":"dot","x":"t*speed", "y":130,"r":200});
        let Some(Shape::Dot(xy, r)) = shape(&dot, &vars) else {
            panic!()
        };
        assert_eq!(xy, (10., 100.));
        assert_eq!(r, 40.);
        assert!(shape(&json!({"type":"dot","x":"1/0","y":5}), &vars).is_none());
        assert!(shape(&json!({"type":"script","x":1,"y":1}), &vars).is_none());
    }
}

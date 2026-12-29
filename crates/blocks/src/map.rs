//! Offline route sketch. Geographic coordinates are projected locally. No tile requests.

use crate::{
    BlockView,
    chart::pen::{Pen, Xy, width},
    theme,
};
use gpui::{
    AnyElement, ContentMask, Context, DispatchPhase, FontWeight, HitboxBehavior, MouseButton,
    MouseDownEvent, Window, canvas, div, prelude::*, px,
};
use serde_json::Value;

const MAX_ZOOM: f64 = 32.;

#[derive(Clone, Copy, Debug)]
struct Geo {
    lat: f64,
    lon: f64,
}

impl Geo {
    fn parse(lat: &Value, lon: &Value) -> Option<Self> {
        let (lat, lon) = (lat.as_f64()?, lon.as_f64()?);
        (lat.abs() <= 90. && lon.abs() <= 180.).then_some(Self { lat, lon })
    }

    fn north(self) -> f64 {
        self.lat
            .clamp(-85.05112878, 85.05112878)
            .to_radians()
            .tan()
            .asinh()
            .to_degrees()
    }

    fn km(self, other: Self) -> f64 {
        let half = |v: f64| (v.to_radians() / 2.).sin().powi(2);
        let a = half(self.lat - other.lat)
            + self.lat.to_radians().cos()
                * other.lat.to_radians().cos()
                * half(self.lon - other.lon);
        12742. * a.clamp(0., 1.).sqrt().asin()
    }
}

struct Stop {
    at: Geo,
    label: String,
    detail: String,
}

struct Map {
    stops: Vec<Stop>,
    path: Vec<Geo>,
    selected: usize,
    zoom: f64,
}

impl Map {
    fn read(value: &Value) -> Option<Self> {
        let markers = value["markers"].as_array()?;
        if !(1..=128).contains(&markers.len()) {
            return None;
        }
        let stops = markers
            .iter()
            .map(|m| {
                Some(Stop {
                    at: Geo::parse(&m["lat"], &m["lon"])?,
                    label: m["label"].as_str()?.chars().take(128).collect(),
                    detail: m["detail"].as_str().unwrap_or("").to_owned(),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let path = if value["route"] == false {
            Vec::new()
        } else if let Some(points) = value["path"].as_array() {
            if points.len() > 4096 {
                return None;
            }
            points
                .iter()
                .map(|p| Geo::parse(&p[0], &p[1]))
                .collect::<Option<Vec<_>>>()?
        } else {
            stops.iter().map(|s| s.at).collect()
        };
        let selected = (value["selected"].as_u64().unwrap_or(0) as usize).min(stops.len() - 1);
        let zoom = value["zoom"].as_f64().unwrap_or(1.).clamp(1., MAX_ZOOM);
        Some(Self {
            stops,
            path,
            selected,
            zoom,
        })
    }
}

/// One scale for both axes. Discard the largest longitude gap to fit routes
/// across the date line, such as a crossing between Fiji and Samoa.
struct Projection {
    center: (f64, f64),
    midpoint: Xy,
    pixels: f64,
}

fn wrap(lon: f64) -> f64 {
    (lon + 180.).rem_euclid(360.) - 180.
}

impl Projection {
    fn fit(map: &Map, w: f32, h: f32, scale: f32) -> Self {
        let mut longitudes = Vec::new();
        let (mut south, mut north) = (f64::INFINITY, f64::NEG_INFINITY);
        for geo in map
            .stops
            .iter()
            .map(|s| s.at)
            .chain(map.path.iter().copied())
        {
            longitudes.push(geo.lon);
            south = south.min(geo.north());
            north = north.max(geo.north());
        }
        longitudes.sort_by(f64::total_cmp);
        longitudes.push(longitudes[0] + 360.);
        let gap = longitudes
            .windows(2)
            .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
            .unwrap();
        let dx = 360. - (gap[1] - gap[0]);
        let dy = north - south;
        let focus = map.stops[map.selected].at;
        let center = if map.zoom > 1. {
            (focus.lon, focus.north())
        } else {
            (wrap(gap[1] + dx / 2.), (north + south) / 2.)
        };
        let sx = f64::from((w - 72. * scale).max(1.)) / dx.max(0.005);
        let sy = f64::from((h - 92. * scale).max(1.)) / dy.max(0.005);
        let pixels = if dx.abs() < 1e-10 && dy == 0. {
            f64::from(h) / 12.
        } else {
            sx.min(sy)
        };
        Self {
            center,
            midpoint: (w / 2., h / 2.),
            pixels: pixels * map.zoom,
        }
    }

    /// Resolution along the centre parallel. Mercator has a latitude-dependent scale.
    fn metres_per_pixel(&self) -> f64 {
        let latitude = self.center.1.to_radians().sinh().atan();
        6_371_000. * 1_f64.to_radians() * latitude.cos() / self.pixels
    }

    fn xy(&self, geo: Geo) -> Xy {
        (
            self.midpoint.0 + (wrap(geo.lon - self.center.0) * self.pixels) as f32,
            self.midpoint.1 - ((geo.north() - self.center.1) * self.pixels) as f32,
        )
    }
}

// Original schematic outlines in (longitude, latitude). Omit at local scales:
// approximate coasts are for orientation only, not for street-level navigation.
const LAND: &[&[(i16, i16)]] = &[
    &[
        (-168, 66),
        (-155, 71),
        (-130, 69),
        (-96, 73),
        (-83, 64),
        (-94, 57),
        (-79, 52),
        (-76, 62),
        (-60, 56),
        (-53, 47),
        (-65, 45),
        (-74, 40),
        (-81, 25),
        (-83, 30),
        (-95, 29),
        (-97, 22),
        (-91, 19),
        (-87, 22),
        (-87, 16),
        (-83, 10),
        (-78, 9),
        (-78, 7),
        (-90, 13),
        (-105, 20),
        (-112, 30),
        (-124, 41),
        (-127, 51),
        (-140, 60),
        (-162, 56),
        (-157, 62),
    ],
    &[
        (-80, 8),
        (-71, 12),
        (-61, 10),
        (-50, 1),
        (-35, -6),
        (-39, -17),
        (-44, -23),
        (-52, -28),
        (-58, -38),
        (-65, -43),
        (-67, -54),
        (-74, -52),
        (-72, -36),
        (-70, -20),
        (-81, -5),
    ],
    &[
        (-73, 78),
        (-46, 83),
        (-16, 77),
        (-22, 70),
        (-44, 60),
        (-51, 64),
        (-55, 73),
    ],
    &[
        (-17, 15),
        (-10, 29),
        (-5, 36),
        (10, 37),
        (12, 33),
        (21, 32),
        (32, 31),
        (42, 12),
        (51, 11),
        (42, -2),
        (39, -12),
        (35, -22),
        (31, -30),
        (20, -35),
        (16, -30),
        (11, -16),
        (9, 3),
        (-5, 5),
        (-15, 10),
    ],
    &[(44, -13), (50, -12), (47, -25), (43, -23)],
    &[
        (-10, 36),
        (-9, 44),
        (-2, 44),
        (-5, 49),
        (4, 52),
        (8, 55),
        (12, 54),
        (19, 55),
        (27, 60),
        (20, 66),
        (18, 58),
        (14, 56),
        (5, 60),
        (13, 68),
        (26, 71),
        (41, 67),
        (68, 72),
        (102, 77),
        (123, 73),
        (142, 72),
        (178, 68),
        (177, 61),
        (161, 59),
        (157, 51),
        (153, 60),
        (136, 54),
        (141, 48),
        (129, 42),
        (129, 35),
        (126, 35),
        (121, 40),
        (122, 30),
        (109, 20),
        (108, 11),
        (104, 10),
        (99, 15),
        (103, 1),
        (96, 15),
        (91, 22),
        (88, 22),
        (80, 9),
        (77, 8),
        (68, 24),
        (58, 25),
        (49, 30),
        (57, 23),
        (52, 17),
        (43, 13),
        (35, 29),
        (35, 36),
        (29, 36),
        (26, 40),
        (23, 37),
        (20, 40),
        (14, 45),
        (18, 40),
        (16, 38),
        (11, 43),
        (7, 44),
        (3, 43),
        (0, 38),
    ],
    &[
        (-6, 50),
        (1, 51),
        (1, 53),
        (-3, 56),
        (-2, 58),
        (-6, 58),
        (-5, 55),
        (-4, 53),
    ],
    &[(-11, 52), (-7, 55), (-6, 52)],
    &[(-24, 64), (-16, 66), (-14, 64)],
    &[
        (130, 32),
        (136, 35),
        (141, 41),
        (145, 44),
        (141, 36),
        (133, 33),
    ],
    &[(95, 6), (106, -5), (115, -8), (106, -7)],
    &[(109, 1), (117, 7), (119, -3), (111, -3)],
    &[(131, -1), (147, -6), (151, -11), (137, -5)],
    &[
        (113, -22),
        (122, -18),
        (130, -12),
        (137, -17),
        (142, -11),
        (147, -19),
        (153, -27),
        (150, -37),
        (144, -39),
        (135, -34),
        (129, -32),
        (115, -35),
    ],
    &[(167, -46), (176, -38), (174, -35), (179, -39), (171, -46)],
];

fn legend(projection: &Projection, w: f32, h: f32, pen: &mut Pen) {
    let s = pen.s;
    let resolution = projection.metres_per_pixel();
    let target = resolution * f64::from(80. * s);
    let unit = 10_f64.powf(target.log10().floor());
    let distance = if target >= 5. * unit {
        5. * unit
    } else if target >= 2. * unit {
        2. * unit
    } else {
        unit
    };
    let label = if distance >= 1000. {
        format!("{} km", distance / 1000.)
    } else {
        format!("{distance} m")
    };
    let (left, right, base) = (
        12. * s,
        12. * s + (distance / resolution) as f32,
        h - 10. * s,
    );
    let text = pen.small(&label);
    pen.text(&text, left, base - 14. * s);
    pen.line(
        &[
            (left, base - 4. * s),
            (left, base),
            (right, base),
            (right, base - 4. * s),
        ],
        pen.hair(),
        theme::muted(),
    );
    let north = pen.small("N");
    let x = w - 16. * s;
    pen.text(&north, x - width(&north) / 2., base - 5. * s);
    pen.polygon(
        &[
            (x - 4. * s, base - 15. * s),
            (x, base - 27. * s),
            (x + 4. * s, base - 15. * s),
        ],
        theme::muted(),
    );
}

fn paint(map: &Map, w: f32, h: f32, pen: &mut Pen) -> Vec<Xy> {
    let s = pen.s;
    let projection = Projection::fit(map, w, h, s);
    let pixels = projection.pixels;
    let span = f64::from(h) / pixels;
    pen.rect(0., 0., w, h, theme::subtle());
    if span > 9. {
        for &land in LAND {
            for shift in [-360., 0., 360.] {
                let points = land
                    .iter()
                    .map(|&(lon, lat)| {
                        let geo = Geo {
                            lon: f64::from(lon),
                            lat: f64::from(lat),
                        };
                        let x = w / 2. + ((geo.lon + shift - projection.center.0) * pixels) as f32;
                        (x, projection.xy(geo).1)
                    })
                    .collect::<Vec<_>>();
                pen.polygon(&points, theme::surface());
                pen.line(&points, pen.hair(), theme::border());
            }
        }
    }
    // Graticule interval is chosen in degrees for the current zoom.
    let target = 78. * f64::from(s) / pixels;
    let unit = 10_f64.powf(target.log10().floor());
    let step = (target / unit).ceil() * unit;
    for i in -32..=32 {
        let lon = (projection.center.0 / step).round() * step + f64::from(i) * step;
        let x = w / 2. + ((lon - projection.center.0) * pixels) as f32;
        if x > 0. && x < w {
            pen.line(&[(x, 0.), (x, h)], pen.hair(), theme::border());
        }
        let lat = projection.center.1.to_radians().sinh().atan().to_degrees();
        let lat = (lat / step).round() * step + f64::from(i) * step;
        if lat.abs() < 85. {
            let y = projection.xy(Geo { lat, lon }).1;
            if y > 0. && y < h {
                pen.line(&[(0., y), (w, y)], pen.hair(), theme::border());
            }
        }
    }
    let points: Vec<_> = map
        .stops
        .iter()
        .map(|stop| projection.xy(stop.at))
        .collect();
    let route: Vec<_> = map.path.iter().map(|at| projection.xy(*at)).collect();
    // Break the line at the projected seam instead of drawing across the world.
    let mut start = 0;
    for i in 1..=route.len() {
        if i == route.len() || (route[i].0 - route[i - 1].0).abs() > (180. * pixels) as f32 {
            if i - start > 1 {
                pen.line(&route[start..i], 2. * s, theme::accent());
            }
            start = i;
        }
    }
    legend(&projection, w, h, pen);
    let mut labels: Vec<(f32, f32, f32)> = Vec::new();
    for i in std::iter::once(map.selected).chain((0..points.len()).filter(|&i| i != map.selected)) {
        let (x, y) = points[i];
        if x < 0. || y < 0. || x > w || y > h {
            continue;
        }
        let color = if i == map.selected {
            theme::accent()
        } else {
            theme::text()
        };
        let line = pen.fit(
            &map.stops[i].label,
            (w - 24. * s).clamp(1., 154. * s),
            |t| pen.shape(t, 12., color, FontWeight::MEDIUM),
        );
        let size = width(&line) + 12. * s;
        let left = (x - size / 2.).clamp(0., (w - size).max(0.));
        let top = if y > 38. * s {
            y - 36. * s
        } else {
            y + 12. * s
        };
        if labels
            .iter()
            .any(|&(a, b, c)| left < b && left + size > a && (top - c).abs() < 24. * s)
        {
            continue;
        }
        labels.push((left, left + size, top));
        pen.rounded((left, top), (size, 22. * s), [5. * s; 4], theme::surface());
        pen.text(&line, left + 6. * s, top + 11. * s);
    }
    for &point in &points {
        pen.dot(point, 4. * s, 2. * s, theme::accent());
    }
    pen.dot(points[map.selected], 7. * s, 3. * s, theme::accent());
    pen.dot(points[map.selected], 2.5 * s, 0., theme::surface());
    points
}

pub(super) fn render(
    json: &Value,
    scale: f32,
    _: &mut Window,
    cx: &mut Context<BlockView>,
) -> AnyElement {
    let Some(map) = Map::read(json) else {
        return crate::note(
            "Die Karte braucht gültige Orte mit Namen und Koordinaten.",
            scale,
        );
    };
    let s = move |v| px(v * scale);
    let selected = map.selected;
    let count = map.stops.len();
    let stop = &map.stops[selected];
    let length: f64 = map.path.windows(2).map(|p| p[0].km(p[1])).sum();
    let info = format!("{:.4}°, {:.4}°", stop.at.lat, stop.at.lon);
    let action = |id: &'static str, text: String, key: &'static str, value: Value| {
        div()
            .id(id)
            .px(s(9.))
            .py(s(3.))
            .rounded(s(6.))
            .cursor_pointer()
            .hover(|el| el.bg(theme::subtle()))
            .text_color(theme::accent())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |view, _, _, cx| view.edit(key, value.clone(), cx)))
            .child(text)
    };
    let toolbar = div()
        .flex()
        .flex_wrap()
        .justify_between()
        .items_center()
        .child(div().text_color(theme::muted()).child(if length > 0. {
            format!("Luftlinie · {length:.1} km")
        } else {
            "Orte".into()
        }))
        .child(
            div()
                .flex()
                .items_center()
                .child(action(
                    "map-out",
                    "−".into(),
                    "/zoom",
                    (map.zoom / 2.).max(1.).into(),
                ))
                .child(action("map-fit", "Übersicht".into(), "/zoom", 1.into()))
                .child(action(
                    "map-in",
                    "+".into(),
                    "/zoom",
                    (map.zoom * 2.).min(MAX_ZOOM).into(),
                )),
        );
    let detail = div()
        .flex()
        .flex_col()
        .gap(s(4.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(s(15.))
                        .child(stop.label.clone()),
                )
                .when(count > 1, |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .child(action(
                                "map-prev",
                                "←".into(),
                                "/selected",
                                ((selected + count - 1) % count).into(),
                            ))
                            .child(format!("{} / {}", selected + 1, count))
                            .child(action(
                                "map-next",
                                "→".into(),
                                "/selected",
                                ((selected + 1) % count).into(),
                            )),
                    )
                }),
        )
        .child(div().text_color(theme::muted()).child(info))
        .when(!stop.detail.is_empty(), |el| el.child(stop.detail.clone()));
    let view = cx.entity();
    let plot = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            let points = window.with_content_mask(Some(ContentMask { bounds }), |window| {
                let mut pen = Pen {
                    origin: bounds.origin,
                    s: scale,
                    window,
                    cx,
                };
                paint(
                    &map,
                    bounds.size.width.into(),
                    bounds.size.height.into(),
                    &mut pen,
                )
            });
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble
                    || event.button != MouseButton::Left
                    || !hitbox.is_hovered(window)
                {
                    return;
                }
                let p = event.position - bounds.origin;
                let nearest = points
                    .iter()
                    .enumerate()
                    .map(|(i, &(x, y))| (i, (f32::from(p.x) - x).hypot(f32::from(p.y) - y)))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((i, d)) = nearest
                    && d < 15. * scale
                {
                    cx.stop_propagation();
                    window.prevent_default();
                    view.update(cx, |v, cx| v.edit("/selected", i.into(), cx));
                }
            });
        },
    )
    .w_full()
    .h(s(286.));
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(s(8.))
        .text_size(s(13.))
        .line_height(s(19.))
        .child(toolbar)
        .child(div().w_full().rounded(s(9.)).overflow_hidden().child(plot))
        .child(detail)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn higher_latitudes_have_smaller_ground_resolution() {
        let projection = |lat| Projection {
            center: (0., Geo { lat, lon: 0. }.north()),
            midpoint: (0., 0.),
            pixels: 100.,
        };
        let equator = projection(0.).metres_per_pixel();
        assert!((equator - 1111.95).abs() < 0.1);
        assert!((projection(60.).metres_per_pixel() - equator / 2.).abs() < 0.1);
    }

    #[test]
    fn fits_across_the_date_line() {
        let map = Map::read(
            &json!({"markers":[{"lat":0,"lon":179,"label":"A"},{"lat":0,"lon":-179,"label":"B"}]}),
        )
        .unwrap();
        let p = Projection::fit(&map, 500., 280., 1.);
        let a = p.xy(map.path[0]);
        let b = p.xy(map.path[1]);
        assert!(a.0 > 0. && b.0 < 500. && b.0 - a.0 > 400.);
        assert!((map.path[0].km(map.path[1]) - 222.39).abs() < 0.1);
    }

    #[test]
    fn validates_coordinates_and_clamps_controls() {
        assert!(Map::read(&json!({"markers":[{"lat":91,"lon":0,"label":"invalid"}]})).is_none());
        let map=Map::read(&json!({"markers":[{"lat":90,"lon":20,"label":"A"}],"zoom":100,"selected":9,"route":false})).unwrap();
        assert_eq!((map.selected, map.zoom), (0, MAX_ZOOM));
        assert!(map.path.is_empty());
        let p = Projection::fit(&map, 200., 280., 1.);
        assert_eq!(p.xy(map.stops[0].at), (100., 140.));
    }
}

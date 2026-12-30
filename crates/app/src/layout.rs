//! Places blocks on the canvas. All sizes are canvas pixels at 100 % zoom.

use agentix_core::model::{Block, DashboardRow, Kind, Pin, Space, Width};

pub const COLUMN: f32 = 1200.;
pub const GAP: f32 = 32.;
/// Longest comfortable line for text that spans the whole column.
const MEASURE: f32 = 760.;
const COLUMNS: u32 = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn grow(&self, by: f32) -> Self {
        Self {
            x: self.x - by,
            y: self.y - by,
            w: self.w + 2. * by,
            h: self.h + 2. * by,
        }
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
    pub fn union(&self, other: &Rect) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self {
            x,
            y,
            w: self.right().max(other.right()) - x,
            h: self.bottom().max(other.bottom()) - y,
        }
    }
}

/// What the layout needs to know about a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    span: u32,
    editor: bool,
    pub width: f32,
    pin: Option<(f32, f32)>,
    space: Option<Space>,
    dashboard: Option<DashboardRow>,
}

impl Cell {
    pub fn of(block: &Block) -> Self {
        let editor = block.kind == Kind::Tool;
        let span = match block.width {
            _ if editor && block.pin.is_none() => 12,
            Width::Third => 4,
            Width::Half => 6,
            Width::TwoThirds => 8,
            Width::Full => 12,
        };
        let natural = if block.kind == Kind::Text {
            span_width(span).min(MEASURE)
        } else {
            span_width(span)
        };
        Self {
            span,
            editor,
            width: block.pin.and_then(|p| p.w).unwrap_or(natural),
            pin: block.pin.map(|p| (p.x, p.y)),
            space: block.space,
            dashboard: block.dashboard,
        }
    }
}

fn span_width(span: u32) -> f32 {
    let column = (COLUMN - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32;
    column * span as f32 + GAP * (span - 1) as f32
}

/// Pack in reading order. Test a few row widths around the ideal area for
/// the current viewport, keeping the arrangement with the largest fit zoom.
/// The renderer reconciles row heights as images and editors finish loading.
pub fn auto_rows(sizes: &[(f32, f32)], aspect: f32) -> Vec<(Pin, DashboardRow)> {
    let area: f32 = sizes.iter().map(|(w, h)| (w + GAP) * (h + GAP)).sum();
    let ideal = (area * aspect).sqrt();
    // Keep natural half- and third-width layouts together on wide screens.
    let minimum = COLUMN * aspect.min(1.);
    let mut best = Vec::new();
    let mut score = f32::INFINITY;
    for limit in [COLUMN, ideal * 0.85, ideal, ideal * 1.25, ideal * 1.5] {
        let mut rows = Vec::with_capacity(sizes.len());
        let (mut row, mut x, mut y) = (0, 0., 0.);
        let (mut right, mut bottom) = (0_f32, 0_f32);
        for &(w, h) in sizes {
            if x > 0. && x + w > limit.max(minimum) + 0.01 {
                row += 1;
                x = 0.;
                y = bottom + GAP;
            }
            rows.push((
                Pin { x, y, w: Some(w) },
                DashboardRow {
                    id: 0,
                    row,
                    gap: GAP,
                },
            ));
            right = right.max(x + w);
            bottom = bottom.max(y + h);
            x += w + GAP;
        }
        let cost = (right / aspect).max(bottom);
        if cost < score {
            best = rows;
            score = cost;
        }
    }
    best
}

/// Find the first free row, examining only the bottom edges of obstacles.
/// Within a row prefer the natural width and the original column when possible.
fn vacancy(space: Space, occupied: &[Rect], width: f32, min: f32, h: f32) -> Rect {
    let mut y = space.top;
    loop {
        let mut x = space.left;
        let mut next = f32::INFINITY;
        let mut best = Rect {
            y,
            h,
            ..Default::default()
        };
        let mut consider = |left: f32, right: f32| {
            let w = width.min(right - left);
            if w < min - 0.01 {
                return;
            }
            let start = 0_f32.clamp(left, (right - w).max(left));
            if w > best.w || (w == best.w && start.abs() < best.x.abs()) {
                best.x = start;
                best.w = w;
            }
        };
        for r in occupied {
            if r.right() + GAP <= x
                || r.x - GAP >= space.right
                || r.bottom() + GAP <= y
                || r.y - GAP >= y + h
            {
                continue;
            }
            consider(x, r.x - GAP);
            x = r.right() + GAP;
            next = next.min(r.bottom() + GAP);
        }
        consider(x, space.right);
        if best.w > 0. {
            return best;
        }
        if !next.is_finite() {
            return Rect {
                x: space.left,
                y,
                w: width,
                h,
            };
        }
        y = next;
    }
}

/// Keep saved legacy rows and manual pins as obstacles. Each newer cell uses
/// its own viewport snapshot, never the current camera during a pan or zoom.
pub fn arrange(cells: &[Cell], mut measure: impl FnMut(usize, f32) -> f32) -> Vec<Rect> {
    let mut rects = vec![Rect::default(); cells.len()];
    let mut occupied = Vec::new();
    let mut dashboards = Vec::new();
    let mut column = 0;
    let mut top = 0.;
    let mut row: f32 = 0.;
    for (i, cell) in cells.iter().enumerate() {
        if cell.space.is_some() && cell.pin.is_none() {
            continue;
        }
        let w = cell.width;
        let h = measure(i, w);
        let rect = if let Some((x, y)) = cell.pin {
            Rect { x, y, w, h }
        } else {
            if column + cell.span > COLUMNS {
                top += row + GAP;
                column = 0;
                row = 0.;
            }
            let x = if column == 0 {
                0.
            } else {
                span_width(column) + GAP
            };
            column += cell.span;
            row = row.max(h);
            Rect { x, y: top, w, h }
        };
        rects[i] = rect;
        if let (Some(row), Some(_)) = (cell.dashboard, cell.pin) {
            dashboards.push((row, i));
        } else {
            occupied.push(rect);
        }
    }

    // Agent-specified order may differ from document order. Use actual heights
    // at the new column widths, even on the first frame after a streamed reply.
    dashboards.sort_by_key(|(row, _)| (row.id, row.row));
    let mut previous: Option<DashboardRow> = None;
    let mut bottom: f32 = 0.;
    for (row, i) in dashboards {
        let rect = &mut rects[i];
        if let Some(last) = previous
            && last.id == row.id
        {
            if row.row != last.row {
                top = bottom + row.gap.clamp(0., 1024.);
            }
        } else {
            top = rect.y;
            bottom = top;
        }
        rect.y = top;
        bottom = bottom.max(rect.bottom());
        occupied.push(*rect);
        previous = Some(row);
    }
    occupied.sort_by(|a, b| a.x.total_cmp(&b.x));
    for (i, cell) in cells.iter().enumerate() {
        let (Some(space), None) = (cell.space, cell.pin) else {
            continue;
        };
        // Zooming around the centre also reveals space above the first row.
        // Align with that row first, then try the upper gap before scrolling.
        let aligned = if space.top < 0. && space.bottom > 0. {
            Space { top: 0., ..space }
        } else {
            space
        };
        // Inspect a shallow strip before measuring. A wide chart may use a
        // smaller side gap, but never shrink into an unreadable sliver.
        let width = cell.width.min((space.right - space.left).max(180.));
        let min = width.min(if cell.editor { 840. } else { 360. });
        let hint = vacancy(aligned, &occupied, width, min, 96.);
        let w = if hint.y < space.bottom { hint.w } else { width };
        let h = measure(i, w);
        let mut rect = vacancy(aligned, &occupied, w, w, h);
        if rect.bottom() > space.bottom && aligned.top != space.top {
            rect = vacancy(space, &occupied, w, w, h);
        }
        rects[i] = rect;
        occupied.insert(occupied.partition_point(|r| r.x < rect.x), rect);
    }
    rects
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auto_rows_keep_widths_and_reflow_after_content_grows() {
        let sizes = [(584., 128.), (584., 200.), (760., 160.)];
        let plan = auto_rows(&sizes, 1.65);
        let cells = plan
            .iter()
            .map(|&(pin, row)| {
                let mut c = cell(Kind::Chart, Width::Full, Some(pin));
                c.dashboard = Some(row);
                c
            })
            .collect::<Vec<_>>();
        let rects = flow(&cells, &[440., 200., 160.]);
        assert_eq!(rects[1].x, rects[0].right() + GAP);
        assert_eq!(rects[2].y, rects[0].bottom() + GAP);
        for (i, rect) in rects.iter().enumerate() {
            assert_eq!(rect.w, sizes[i].0);
            assert!(rects[..i].iter().all(|other| !other.intersects(rect)));
        }
    }

    #[test]
    fn tools_use_a_readable_width_but_respect_manual_sizes() {
        let mut tool = cell(Kind::Tool, Width::Third, None);
        tool.space = Some(Space {
            left: 0.,
            top: 0.,
            right: 1100.,
            bottom: 800.,
        });
        let pin = cell(
            Kind::Chart,
            Width::Half,
            Some(Pin {
                x: 0.,
                y: 0.,
                w: Some(580.),
            }),
        );
        let result = flow(&[pin, tool], &[250., 500.]);
        assert_eq!(result[1].w, 1100.);
        assert!(result[1].y >= 250.);
        assert_eq!(
            cell(
                Kind::Tool,
                Width::Full,
                Some(Pin {
                    x: 0.,
                    y: 0.,
                    w: Some(516.)
                })
            )
            .width,
            516.
        );
    }

    fn flow(cells: &[Cell], heights: &[f32]) -> Vec<Rect> {
        arrange(cells, |i, _| heights[i])
    }

    fn cell(kind: Kind, width: Width, pin: Option<Pin>) -> Cell {
        Cell::of(&Block {
            kind,
            width,
            pin,
            ..Default::default()
        })
    }

    #[test]
    fn new_dashboard_rows_follow_real_heights_even_out_of_document_order() {
        use agentix_core::{model::Canvas, protocol::Parser};
        use std::collections::HashMap;

        let mut canvas = Canvas::default();
        let mut parser = Parser::default();
        let input = "<block id=a>A</block>\n<block id=b>B</block>\n<block id=c>C</block>\n\
                     <layout action=dashboard ids=b,c,a columns=2 gap=20/>\n";
        for op in parser.feed(input) {
            canvas.apply_spatial(op, &HashMap::new(), None);
        }
        let mut cells: Vec<_> = canvas.blocks.iter().map(Cell::of).collect();
        let before = flow(&cells, &[70., 220., 80.]);
        assert_eq!(before[0].y, 240.);
        let after = flow(&cells, &[70., 220., 490.]);
        assert_eq!(after[0].y, 510.);
        assert_eq!(after[1].y, after[2].y);
        assert_eq!(after[2].x, after[1].right() + 20.);

        // A dragged card no longer participates in the dashboard.
        cells[2].dashboard = None;
        cells[2].pin = Some((1500., 10.));
        let dragged = flow(&cells, &[70., 220., 490.]);
        assert_eq!(dragged[0].y, 240.);
        assert_eq!(dragged[2].y, 10.);
    }

    #[test]
    fn zoom_and_pan_open_a_new_lane_without_moving_old_blocks() {
        let mut camera = crate::camera::Camera::new((1280., 800.));
        let mut first = cell(Kind::Chart, Width::Full, None);
        first.space = Some(camera.placement_space(130.));
        let old = flow(&[first], &[800.])[0];
        camera.zoom_at((0., 0.), 0.5);
        camera.pan(-100., 0.);
        let mut new = first;
        new.space = Some(camera.placement_space(130.));
        let rects = flow(&[first, new, new], &[800., 200., 300.]);
        assert_eq!(rects[0], old);
        assert_eq!(rects[1].x, old.right() + GAP);
        assert!(rects[1].y < old.bottom());
        assert_eq!(rects[2].y, rects[1].bottom() + GAP);
        assert!(rects[2].bottom() <= new.space.unwrap().bottom);
    }

    #[test]
    fn centre_zoom_prefers_the_side_but_can_use_space_above() {
        let old = cell(Kind::Chart, Width::Full, None);
        let mut new = old;
        new.space = Some(Space {
            left: -200.,
            top: -350.,
            right: 1900.,
            bottom: 600.,
        });
        let rects = flow(&[old, new], &[600., 250.]);
        assert_eq!((rects[1].x, rects[1].y), (COLUMN + GAP, 0.));
        new.space.as_mut().unwrap().right = COLUMN;
        let rects = flow(&[old, new], &[600., 250.]);
        assert_eq!(rects[1].y, -350.);
    }

    #[test]
    fn side_gap_limits_width_before_measurement_and_skips_pins() {
        let mut chart = cell(Kind::Chart, Width::Full, None);
        chart.space = Some(Space {
            left: 0.,
            top: 100.,
            right: 1800.,
            bottom: 900.,
        });
        let pin = cell(
            Kind::Chart,
            Width::Full,
            Some(Pin {
                x: 0.,
                y: 80.,
                w: None,
            }),
        );
        let rects = arrange(&[chart, pin], |i, width| {
            if i == 0 {
                assert_eq!(width, 568.);
            }
            500.
        });
        assert_eq!(rects[0].x, 1232.);
        assert_eq!(rects[0].y, 100.);
        assert_eq!(rects[0].right(), 1800.);
        assert!(!rects[0].intersects(&rects[1]));
    }

    #[test]
    fn fills_a_gap_on_the_left_and_wraps_if_both_sides_are_full() {
        let old = cell(Kind::Chart, Width::Full, None);
        let mut new = old;
        new.space = Some(Space {
            left: -650.,
            top: 0.,
            right: 1200.,
            bottom: 500.,
        });
        let rects = flow(&[old, new, new], &[400., 400., 100.]);
        assert_eq!(rects[1].x, -650.);
        assert_eq!(rects[1].right(), -GAP);
        assert_eq!(rects[2].y, 400. + GAP);
    }

    #[test]
    fn spans_fill_the_column() {
        assert!((span_width(12) - COLUMN).abs() < 0.01);
        assert!((3. * span_width(4) + 2. * GAP - COLUMN).abs() < 0.01);
        assert!((2. * span_width(6) + GAP - COLUMN).abs() < 0.01);
    }

    #[test]
    fn rows_wrap_and_use_the_tallest_height() {
        let half = cell(Kind::Chart, Width::Half, None);
        let third = cell(Kind::Chart, Width::Third, None);
        let rects = flow(&[half, half, third], &[100., 300., 50.]);
        assert_eq!((rects[0].x, rects[0].y), (0., 0.));
        assert!((rects[1].right() - COLUMN).abs() < 0.01);
        assert_eq!(rects[1].y, 0.);
        assert_eq!((rects[2].x, rects[2].y), (0., 300. + GAP));
    }

    #[test]
    fn a_cell_that_does_not_fit_starts_a_row() {
        let wide = cell(Kind::Chart, Width::TwoThirds, None);
        let half = cell(Kind::Chart, Width::Half, None);
        let rects = flow(&[wide, half], &[100., 100.]);
        assert_eq!((rects[1].x, rects[1].y), (0., 100. + GAP));
    }

    #[test]
    fn pinned_cells_leave_the_flow() {
        let half = cell(Kind::Chart, Width::Half, None);
        let pin = Pin {
            x: -50.,
            y: 900.,
            w: Some(200.),
        };
        let pinned = cell(Kind::Chart, Width::Full, Some(pin));
        let rects = flow(&[half, pinned, half], &[100., 100., 100.]);
        assert_eq!(
            rects[1],
            Rect {
                x: -50.,
                y: 900.,
                w: 200.,
                h: 100.
            }
        );
        assert_eq!(rects[2].y, 0.);
    }

    #[test]
    fn full_width_text_stays_readable() {
        assert_eq!(cell(Kind::Text, Width::Full, None).width, MEASURE);
        assert_eq!(cell(Kind::Svg, Width::Full, None).width, COLUMN);
    }
}

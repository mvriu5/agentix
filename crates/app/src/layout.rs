//! Places blocks on the canvas. All sizes are canvas pixels at 100 % zoom.

use agentix_core::model::{Block, Kind, Width};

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
    pub width: f32,
    pin: Option<(f32, f32)>,
}

impl Cell {
    pub fn of(block: &Block) -> Self {
        let span = match block.width {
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
            width: block.pin.and_then(|p| p.w).unwrap_or(natural),
            pin: block.pin.map(|p| (p.x, p.y)),
        }
    }
}

fn span_width(span: u32) -> f32 {
    let column = (COLUMN - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32;
    column * span as f32 + GAP * (span - 1) as f32
}

/// Pinned cells stay where they are. The others flow from left to right and wrap,
/// each row as high as its tallest cell.
pub fn flow(cells: &[Cell], heights: &[f32]) -> Vec<Rect> {
    let mut column = 0;
    let mut top = 0.;
    let mut row: f32 = 0.;
    cells
        .iter()
        .zip(heights)
        .map(|(cell, &h)| {
            let w = cell.width;
            if let Some((x, y)) = cell.pin {
                return Rect { x, y, w, h };
            }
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
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentix_core::model::Pin;

    fn cell(kind: Kind, width: Width, pin: Option<Pin>) -> Cell {
        Cell::of(&Block {
            kind,
            width,
            pin,
            ..Default::default()
        })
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
        assert_eq!(rects[1], Rect { x: -50., y: 900., w: 200., h: 100. });
        assert_eq!(rects[2].y, 0.);
    }

    #[test]
    fn full_width_text_stays_readable() {
        assert_eq!(cell(Kind::Text, Width::Full, None).width, MEASURE);
        assert_eq!(cell(Kind::Svg, Width::Full, None).width, COLUMN);
    }
}

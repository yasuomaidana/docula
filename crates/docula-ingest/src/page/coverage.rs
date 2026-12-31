//! Which parts of a page pictures cover, counted on a grid of points. The strips and tiles that many scanners write add
//! up, overlaps count once, and the work does not grow with the number of parts.

use super::geometry::Rect;
use std::ops::Range;

/// The grid has so many points in each direction.
const POINTS: usize = 100;

/// The points that lie under at least one picture.
pub(super) struct Coverage {
    rows: Vec<[bool; POINTS]>,
}

/// Covered points that are neighbours: one picture, or several that touch.
pub(super) struct Patch {
    /// Holds all of it, and at most two hundredths of the page more on each side.
    pub area: Rect,
    /// The share of the page that it covers, from 0 to 1.
    pub share: f32,
    points: Vec<(usize, usize)>,
}

/// The cells of the grid that belong to a patch: those of its points and their neighbours, because the edge of a picture
/// can lie up to half a step beyond its last point.
pub(super) struct Cells {
    rows: Vec<[bool; POINTS]>,
}

impl Cells {
    pub fn touch(&self, area: Rect) -> bool {
        let (columns, rows) = area.grid_cells(POINTS);
        let rows = self.rows.get(rows).unwrap_or_default();
        let row = |row: &[bool; POINTS]| row[columns.clone()].contains(&true);
        columns.start < columns.end && rows.iter().any(row)
    }

    /// The rest of `area`, as rectangles.
    pub fn gaps(&self, area: Rect) -> Vec<Rect> {
        let (columns, rows) = area.grid_cells(POINTS);
        let mut gaps: Vec<(Range<usize>, Range<usize>)> = Vec::new();
        // Those that reach down to the row before.
        let mut open = 0..0;
        for row in rows {
            let first = gaps.len();
            let mut is_same = true;
            let found = free_ranges(&self.rows[row], columns.clone());
            for (i, range) in found.iter().enumerate() {
                is_same &= gaps[open.clone()].get(i).is_some_and(|gap| gap.0 == *range);
            }
            if is_same && found.len() == open.len() {
                for gap in &mut gaps[open.clone()] {
                    gap.1.end = row + 1;
                }
                continue;
            }
            gaps.extend(found.into_iter().map(|range| (range, row..row + 1)));
            open = first..gaps.len();
        }
        let of_cells = |(columns, rows): &(_, _)| Rect::of_grid_cells(columns, rows, POINTS);
        gaps.iter().map(of_cells).collect()
    }
}

/// The parts of `columns` in which no cell is set.
fn free_ranges(row: &[bool; POINTS], columns: Range<usize>) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for column in columns.filter(|column| !row[*column]) {
        match ranges.last_mut() {
            Some(last) if last.end == column => last.end += 1,
            _ => ranges.push(column..column + 1),
        }
    }
    ranges
}

impl Patch {
    pub fn cells(&self) -> Cells {
        let mut rows = vec![[false; POINTS]; POINTS];
        for (column, row) in &self.points {
            let around = |point: usize| point.saturating_sub(1)..(point + 2).min(POINTS);
            for row in &mut rows[around(*row)] {
                row[around(*column)].fill(true);
            }
        }
        Cells { rows }
    }
}

impl Coverage {
    pub fn of(areas: impl Iterator<Item = Rect>) -> Self {
        let mut rows = vec![[false; POINTS]; POINTS];
        for area in areas {
            let (across, down) = area.grid_points(POINTS);
            for row in &mut rows[down] {
                row[across.clone()].fill(true);
            }
        }
        Self { rows }
    }

    /// The share of the page that is covered, from 0 to 1.
    pub fn share(&self) -> f32 {
        share(self.rows.iter().flatten().filter(|point| **point).count())
    }

    /// From the top of the page to its foot.
    pub fn patches(mut self) -> Vec<Patch> {
        let points = (0..POINTS).flat_map(|row| (0..POINTS).map(move |column| (column, row)));
        points.filter_map(|start| self.take_patch(start)).collect()
    }

    /// Removes the patch with this point.
    fn take_patch(&mut self, start: (usize, usize)) -> Option<Patch> {
        let mut open = vec![start];
        let (mut columns, mut rows) = (start.0..start.0 + 1, start.1..start.1 + 1);
        let mut points = Vec::new();
        while let Some((column, row)) = open.pop() {
            let Some(point) = self.rows.get_mut(row).and_then(|row| row.get_mut(column)) else {
                continue;
            };
            if !std::mem::take(point) {
                continue;
            }
            points.push((column, row));
            columns = widened(&columns, column);
            rows = widened(&rows, row);
            open.extend([(column + 1, row), (column, row + 1)]);
            open.extend(column.checked_sub(1).map(|column| (column, row)));
            open.extend(row.checked_sub(1).map(|row| (column, row)));
        }
        (!points.is_empty()).then(|| Patch {
            area: Rect::around_grid_points(columns, rows, POINTS),
            share: share(points.len()),
            points,
        })
    }
}

fn widened(range: &Range<usize>, point: usize) -> Range<usize> {
    range.start.min(point)..range.end.max(point + 1)
}

fn share(points: usize) -> f32 {
    points as f32 / (POINTS * POINTS) as f32
}

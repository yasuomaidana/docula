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
        let mut count = 0;
        while let Some((column, row)) = open.pop() {
            let Some(point) = self.rows.get_mut(row).and_then(|row| row.get_mut(column)) else {
                continue;
            };
            if !std::mem::take(point) {
                continue;
            }
            count += 1;
            columns = widened(&columns, column);
            rows = widened(&rows, row);
            open.extend([(column + 1, row), (column, row + 1)]);
            open.extend(column.checked_sub(1).map(|column| (column, row)));
            open.extend(row.checked_sub(1).map(|row| (column, row)));
        }
        (count > 0).then(|| Patch {
            area: Rect::around_grid_points(columns, rows, POINTS),
            share: share(count),
        })
    }
}

fn widened(range: &Range<usize>, point: usize) -> Range<usize> {
    range.start.min(point)..range.end.max(point + 1)
}

fn share(points: usize) -> f32 {
    points as f32 / (POINTS * POINTS) as f32
}

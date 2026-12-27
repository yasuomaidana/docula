//! Tells a long receipt from a strip of table, such as a board between two dark joints or a stripe of a cloth.

use crate::regions::Region;
use crate::sheet::Labels;

/// Width divided by height. What is within is judged by its size only.
const COMMON_SHAPES: std::ops::RangeInclusive<f64> = 0.15..=6.0;
/// A receipt has at least this many lines of text.
const MIN_LINES: usize = 3;
/// Ink is darker than the paper by at least this share, and by more than the paper varies: `MIN_SPREADS` times the
/// distance from the middle brightness to the brightest tenth. Grain and noise stay below that.
const MIN_CONTRAST: f64 = 0.12;
const MIN_SPREADS: f64 = 3.0;
/// The strip is measured in pieces that are so many times as long as it is wide.
const PIECE_LENGTH: u32 = 2;
/// What is left out at each end of a line, where the light and the shadow of the table are.
const EDGE_SHARE: u32 = 8;
/// A line of text is longer than a quarter of the way over the strip, and lower than a third of the strip's width.
const MIN_LENGTH_SHARE: u32 = 6;
const MAX_HEIGHT_SHARE: u32 = 3;

/// A region much longer than wide, without lines of text. On a receipt they run across the strip, on a label along it.
pub(crate) fn is_blank_strip(region: &Region, labels: &Labels) -> bool {
    let (width, height) = region.size();
    let Some(label) = region.label else {
        return false;
    };
    if COMMON_SHAPES.contains(&(f64::from(width) / f64::from(height))) {
        return false;
    }
    let levels: Vec<_> = pieces(region)
        .map(|piece| ink_level(&piece, label, labels))
        .collect();
    let has_text = [true, false].into_iter().any(|is_upright| {
        let lines = Lines {
            region,
            label,
            labels,
            levels: &levels,
            is_upright,
        };
        lines.count() >= MIN_LINES
    });
    !has_text
}

/// How many pixels of the strip share one level of ink.
fn piece_length(region: &Region) -> u32 {
    let (width, height) = region.size();
    PIECE_LENGTH * width.min(height)
}

/// The strip from its start to its end. The light can be different at both.
fn pieces(region: &Region) -> impl Iterator<Item = Region> + '_ {
    let (left, top, right, bottom) = region.corners;
    let (width, height) = region.size();
    let step = piece_length(region);
    (0..width.max(height))
        .step_by(step as usize)
        .map(move |start| {
            let corners = if height > width {
                let from = top + start;
                (left, from, right, bottom.min(from + step - 1))
            } else {
                let from = left + start;
                (from, top, right.min(from + step - 1), bottom)
            };
            Region { corners, ..*region }
        })
}

/// What is darker than this is ink.
fn ink_level(region: &Region, label: u32, labels: &Labels) -> f64 {
    let (left, top, right, bottom) = region.corners;
    let mut counts = [0_u64; 256];
    for (x, y) in (top..=bottom).flat_map(|y| (left..=right).map(move |x| (x, y))) {
        let (of_pixel, luma) = labels.pixel(x, y);
        counts[usize::from(luma)] += u64::from(of_pixel == label);
    }
    let total: u64 = counts.iter().sum();
    let brightness = |tenths: u64| {
        let mut below = 0;
        let is_reached = |count: &u64| {
            below += count;
            10 * below >= tenths * total
        };
        counts.iter().position(is_reached).unwrap_or(0) as f64
    };
    let middle = brightness(5);
    let spread = brightness(9) - middle;
    middle - (MIN_CONTRAST * middle).max(MIN_SPREADS * spread)
}

/// The lines of text in one direction.
struct Lines<'a> {
    region: &'a Region,
    label: u32,
    labels: &'a Labels,
    /// For each of the [`pieces`].
    levels: &'a [f64],
    /// The lines are rows of the picture, else columns.
    is_upright: bool,
}

impl Lines<'_> {
    /// How long a line can be, and how many pixels there are below each other.
    fn size(&self) -> (u32, u32) {
        let (width, height) = self.region.size();
        if self.is_upright {
            (width, height)
        } else {
            (height, width)
        }
    }

    /// Label and brightness, `along` pixels into the line at `down`.
    fn pixel(&self, along: u32, down: u32) -> (u32, u8) {
        let (left, top, ..) = self.region.corners;
        if self.is_upright {
            self.labels.pixel(left + along, top + down)
        } else {
            self.labels.pixel(left + down, top + along)
        }
    }

    fn level(&self, along: u32, down: u32) -> f64 {
        let (length, depth) = self.size();
        let from_start = if length > depth { along } else { down };
        self.levels[(from_start / piece_length(self.region)) as usize]
    }

    /// From where to where there is ink.
    fn ink(&self, down: u32) -> Option<(u32, u32)> {
        let (length, _) = self.size();
        let edge = (length / EDGE_SHARE).max(3);
        let is_paper = |along: &u32| self.pixel(*along, down).0 == self.label;
        // The paper of a tilted strip begins further inside.
        let first = (0..length).find(is_paper)? + edge;
        let last = (0..length).rev().find(is_paper)?.saturating_sub(edge);
        let is_ink = |along: &u32| f64::from(self.pixel(*along, down).1) < self.level(*along, down);
        let start = (first..=last).find(is_ink)?;
        let end = (start..=last).rev().find(is_ink)?;
        Some((start, end))
    }

    fn count(&self) -> usize {
        let (length, depth) = self.size();
        let ink: Vec<_> = (0..depth).map(|down| self.ink(down)).collect();
        let is_line = |line: &&[Option<(u32, u32)>]| {
            let start = line.iter().flatten().map(|ink| ink.0).min();
            let end = line.iter().flatten().map(|ink| ink.1).max();
            let reach = end.zip(start).map_or(0, |(end, start)| end - start + 1);
            line.len() >= 2
                && MAX_HEIGHT_SHARE * line.len() as u32 <= length.min(depth)
                && MIN_LENGTH_SHARE * reach >= length
        };
        ink.split(Option::is_none).filter(is_line).count()
    }
}

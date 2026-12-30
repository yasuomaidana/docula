//! Says when a page may be a table with several receipts that were not told apart.
//!
//! A table with a dark mat and a page with a dark box look the same in two cases, and the page wins both: no receipt on
//! the mat has a block of legible text while the table has grain or a pattern, and the mat is seen around the receipts
//! by no more than a printed line is wide. All is one document then. Nothing here changes that; it only finds out
//! whether the caller has to be told.

use crate::regions::Region;
use crate::sheet::{Corners, Hole, Labels, has_block_of_text, is_flat_row};
use serde::{Deserialize, Serialize};

/// One receipt in a box is one document. It takes two to join them.
const MIN_PARTS: usize = 2;
/// Paper that is brighter or darker than the paper around its box by this share is another sheet. A field of a form
/// is the same paper as the form.
const OTHER_PAPER: f64 = 0.06;
/// On wood and stone, and in the noise of a dim photo, two places `STEP` pixels apart differ by more than this share of
/// their brightness. On paper they do not, also if the light falls off from one side to the other.
const ROUGH: f64 = 0.04;
const STEP: u32 = 4;
/// How far around a box the paper is measured: this share of the picture (the square root of its pixels).
const AROUND_SHARE: f64 = 0.03;

/// Why a document may be several receipts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum JoinReason {
    /// The receipts lie on something dark with a wide margin, but the table around it has grain or a pattern, or is of
    /// another brightness than they are, and none of them has a few lines of legible text. That looks like a page with
    /// a dark panel.
    NoLegibleText,
    /// The dark ground is seen around the receipts by less than 1 % of the picture (the square root of its pixels).
    /// That looks like boxes printed on a page.
    NarrowMargin,
}

impl JoinReason {
    /// What to tell whoever took the picture.
    #[must_use]
    pub const fn sentence(self) -> &'static str {
        match self {
            Self::NoLegibleText => {
                "this may be several receipts: none of them has a few lines of legible text, and the table is not plain"
            }
            Self::NarrowMargin => {
                "this may be several receipts: the dark ground around them is narrower than 1 % of the picture"
            }
        }
    }
}

/// A returned document that may be several receipts, which could not be told apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinedDocument {
    /// Its place among the documents or results, from 0 on.
    pub index: usize,
    pub reason: JoinReason,
}

/// The reason to report a page, if it has one. `has_print` tells whether the page has print outside of `holes`, which
/// are its boxes with regions inside.
pub(crate) fn reason<'a, 'b: 'a>(
    paper: u32,
    has_print: bool,
    holes: impl Iterator<Item = &'a Hole<'b>>,
    labels: &Labels,
) -> Option<JoinReason> {
    let mut suspects = Vec::new();
    for hole in holes {
        let Some(sheet) = Paper::of(labels, around(hole.bounds, labels), paper) else {
            continue;
        };
        let suspect = |part: &&Region| sheet.suspect(hole.has_lines, has_print, part, labels);
        suspects.extend(hole.parts.iter().filter_map(suspect));
    }
    let reason = if suspects.contains(&JoinReason::NarrowMargin) {
        JoinReason::NarrowMargin
    } else {
        JoinReason::NoLegibleText
    };
    (suspects.len() >= MIN_PARTS).then_some(reason)
}

/// The box and a band around it, within the picture.
fn around((left, top, right, bottom): Corners, labels: &Labels) -> Corners {
    let pixels = labels.of_pixels.len();
    let height = (pixels / labels.width.max(1) as usize) as u32;
    let band = (AROUND_SHARE * (pixels as f64).sqrt()).max(1.0) as u32;
    (
        left.saturating_sub(band),
        top.saturating_sub(band),
        (right + band).min(labels.width.saturating_sub(1)),
        (bottom + band).min(height.saturating_sub(1)),
    )
}

/// The middle value of what was counted.
fn median(counts: &[u64; 256]) -> Option<f64> {
    let total: u64 = counts.iter().sum();
    let mut below = 0;
    let is_reached = |count: &u64| {
        below += count;
        2 * below >= total
    };
    let at = counts.iter().position(is_reached)?;
    (total > 0).then_some(at as f64)
}

/// The pixels of one region in a box of the picture.
struct Paper {
    /// How bright it is, in the middle.
    level: f64,
    /// By how much two places `STEP` pixels apart differ, in the middle.
    roughness: f64,
}

impl Paper {
    fn of(labels: &Labels, (left, top, right, bottom): Corners, label: u32) -> Option<Self> {
        let luma_at = |x: u32, y: u32| {
            let (of_pixel, luma) = labels.pixel(x.min(right), y.min(bottom));
            (x <= right && y <= bottom && of_pixel == label).then_some(luma)
        };
        let (mut levels, mut steps) = ([0_u64; 256], [0_u64; 256]);
        for (x, y) in (top..=bottom).flat_map(|y| (left..=right).map(move |x| (x, y))) {
            let Some(luma) = luma_at(x, y) else {
                continue;
            };
            levels[usize::from(luma)] += 1;
            let others = [luma_at(x + STEP, y), luma_at(x, y + STEP)];
            for other in others.into_iter().flatten() {
                steps[usize::from(luma.abs_diff(other))] += 1;
            }
        }
        Some(Self {
            level: median(&levels)?,
            roughness: median(&steps).unwrap_or(0.0),
        })
    }

    /// Why `part`, which lies in a box of this paper, may be a receipt on a mat. `has_lines` says that the dark around
    /// it is no wider than a printed line.
    fn suspect(
        &self,
        has_lines: bool,
        has_print: bool,
        part: &Region,
        labels: &Labels,
    ) -> Option<JoinReason> {
        let other = Self::of(labels, part.corners, part.label?)?;
        let differs = (other.level - self.level).abs() > OTHER_PAPER * self.level;
        let is_rough = self.roughness > ROUGH * self.level;
        if !has_lines {
            // With a block of text it would have been a receipt on a mat, and the page a table.
            (differs || is_rough).then_some(JoinReason::NoLegibleText)
        } else if has_block_of_text(part, labels) {
            // A page with print of its own has framed paragraphs, which are the same paper as the page.
            (differs || !has_print).then_some(JoinReason::NarrowMargin)
        } else {
            // The cells of a ruled table are the same paper as their page, and a shaded one lies on smooth paper.
            (differs && is_rough && !is_flat_row(part)).then_some(JoinReason::NoLegibleText)
        }
    }
}

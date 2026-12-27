//! Which bright regions of a photo are documents, and what happened to the others.

use crate::joined::{JoinReason, JoinedDocument};
use crate::segment::{SegmentationConfig, SegmentedSubDocument};
use crate::sheet::{Labels, Sheet};
use crate::strip::is_blank_strip;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// At most this many documents are cut out of one picture, the largest ones.
const MAX_DOCUMENTS: usize = 32;
/// Regions of fewer pixels cannot hold a line of text; they are dust and not counted.
pub(crate) const SPECK_AREA: u32 = 30;
/// A region that fills less of its box is a frame around something else and not a sheet of paper. The margins of a
/// form that is ruled all over fill more.
const MIN_PAPER_FILL: f64 = 0.15;

/// The documents found in a picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Segmentation {
    /// In reading order. The whole picture, if no region of it looks like a document.
    pub documents: Vec<SegmentedSubDocument>,
    /// Regions whose text, if they have any, is in none of the documents.
    pub dropped: DroppedRegions,
    /// Those of the documents that may be several receipts, which could not be told apart. A caller that reads one
    /// receipt from each document refuses them or sends them to review. A sheet of paper on a plain ground is never
    /// among them.
    pub joined: Vec<JoinedDocument>,
}

/// How many regions of a picture were left out, by reason. Specks of less than 30 pixels and regions within a document
/// that was kept, such as the cells of a ruled table, are not counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DroppedRegions {
    /// Below [`SegmentationConfig::min_area_ratio`]. A bright spot on the table counts too.
    pub too_small: usize,
    /// Above [`SegmentationConfig::max_area_ratio`].
    pub too_large: usize,
    /// Outside [`SegmentationConfig::aspect_ratio_range`], or outside 0.15 to 6 and without lines of text, such as a
    /// board of the table.
    pub wrong_shape: usize,
    /// Smaller than the 32 largest, which are kept.
    pub over_limit: usize,
    /// Width and height in pixels of the largest of them. Bright spots are small: this tells whether a document may
    /// be among many regions that are too small.
    pub largest: Option<(u32, u32)>,
}

impl DroppedRegions {
    #[must_use]
    pub const fn total(&self) -> usize {
        self.too_small + self.too_large + self.wrong_shape + self.over_limit
    }

    /// A sentence for each reason that applies, and one with the size of the largest region.
    #[must_use]
    pub fn reasons(&self) -> Vec<String> {
        let sentence = |count: usize, one: &str, many: &str| match count {
            0 => None,
            1 => Some(format!("1 region was left out: {one}")),
            n => Some(format!("{n} regions were left out: {many}")),
        };
        let limit = format!("only the {MAX_DOCUMENTS} largest are kept");
        [
            sentence(self.too_small, "it is too small", "they are too small"),
            sentence(
                self.too_large,
                "it covers almost the whole picture",
                "they cover almost the whole picture",
            ),
            sentence(
                self.wrong_shape,
                "it is too narrow or too flat for a document, or a long strip without text",
                "they are too narrow or too flat for a document, or long strips without text",
            ),
            sentence(self.over_limit, &limit, &limit),
            self.largest
                .map(|(width, height)| format!("the largest has {width} x {height} pixels")),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// A bright region of the picture.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Region {
    /// `(x_min, y_min, x_max, y_max)`, all inclusive.
    pub corners: (u32, u32, u32, u32),
    pub confidence: f64,
    pub is_too_small: bool,
    /// Long and narrow, without lines of text. Set by [`select`].
    pub is_blank_strip: bool,
    /// Its number in the [`Labels`], if it has one.
    pub label: Option<u32>,
    /// Why it may be several receipts. Set by [`select`].
    pub joined: Option<JoinReason>,
}

impl Region {
    pub fn size(&self) -> (u32, u32) {
        let (x_min, y_min, x_max, y_max) = self.corners;
        (
            x_max.saturating_sub(x_min) + 1,
            y_max.saturating_sub(y_min) + 1,
        )
    }

    fn area(&self) -> f64 {
        let (width, height) = self.size();
        f64::from(width) * f64::from(height)
    }

    pub fn contains(&self, other: &Self) -> bool {
        let (a, b) = (self.corners, other.corners);
        a.0 <= b.0 && a.1 <= b.1 && a.2 >= b.2 && a.3 >= b.3
    }

    /// The counter for the reason to leave this region out, if there is one.
    fn fault<'a>(
        &self,
        canvas_area: f64,
        config: &SegmentationConfig,
        dropped: &'a mut DroppedRegions,
    ) -> Option<&'a mut usize> {
        let (width, height) = self.size();
        let share = self.area() / canvas_area;
        let shape = f64::from(width) / f64::from(height);
        let (narrowest, flattest) = config.aspect_ratio_range;
        if self.is_too_small || share < config.min_area_ratio {
            Some(&mut dropped.too_small)
        } else if share > config.max_area_ratio {
            Some(&mut dropped.too_large)
        } else if shape < narrowest || shape > flattest || self.is_blank_strip {
            Some(&mut dropped.wrong_shape)
        } else {
            None
        }
    }
}

/// The regions that are documents, the largest first, and the count of the others. If there is no document, the
/// caller takes the whole picture, and nothing is lost; the reason that comes last says whether that picture may be
/// several receipts.
///
/// What lies on a page belongs to it: the rows and cells of a table, the box around a total, also receipts on a sheet
/// that is as bright as they are. What lies on a bright table, for example on a dark mat, does not; see [`Sheet`]. A
/// page is never left out in favour of what is on it.
pub(crate) fn select(
    mut regions: Vec<Region>,
    labels: &Labels,
    canvas_area: f64,
    config: &SegmentationConfig,
) -> (Vec<Region>, DroppedRegions, Option<JoinReason>) {
    let mut unused = DroppedRegions::default();
    for region in &mut regions {
        let is_usable = region.fault(canvas_area, config, &mut unused).is_none();
        region.is_blank_strip = is_usable && is_blank_strip(region, labels);
    }
    let (mut candidates, others): (Vec<_>, Vec<_>) = regions
        .into_iter()
        .partition(|region| region.fault(canvas_area, config, &mut unused).is_none());
    candidates.sort_by(|a, b| b.area().total_cmp(&a.area()));

    let mut on_pages = HashSet::new();
    // Paper that fills the picture. The whole picture is the document then, if there is no other one.
    let mut pages = Vec::new();
    for region in &others {
        let is_paper = region.confidence >= MIN_PAPER_FILL;
        if is_paper && region.area() / canvas_area > config.max_area_ratio {
            let sheet = Sheet::of(region, &candidates, labels);
            if sheet.is_page {
                on_pages.extend(sheet.parts);
                let joined = sheet.joined;
                pages.push(Region { joined, ..*region });
            }
        }
    }
    let mut documents: Vec<Region> = Vec::new();
    for region in &candidates {
        if !on_pages.contains(&region.corners) {
            let sheet = Sheet::of(region, &candidates, labels);
            if sheet.is_page {
                on_pages.extend(sheet.parts);
            }
            let joined = sheet.joined;
            documents.push(Region { joined, ..*region });
        }
    }
    let mut dropped = DroppedRegions::default();
    if documents.is_empty() {
        let joined = pages.iter().find_map(|page| page.joined);
        return (documents, dropped, joined);
    }
    documents.splice(0..0, pages);
    let over_limit = documents.split_off(documents.len().min(MAX_DOCUMENTS));

    let is_lost = |region: &&Region| !documents.iter().any(|kept| kept.contains(region));
    for region in others.iter().chain(&over_limit).filter(is_lost) {
        match region.fault(canvas_area, config, &mut dropped) {
            Some(count) => *count += 1,
            None => dropped.over_limit += 1,
        }
        let is_larger = |(width, height)| region.area() > f64::from(width) * f64::from(height);
        if dropped.largest.is_none_or(is_larger) {
            dropped.largest = Some(region.size());
        }
    }
    (documents, dropped, None)
}

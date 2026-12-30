//! The sheet of paper around a text, by its brightness: a dark sheet on a dark table, a bright one on a bright table.

use crate::text::{Block, Corners, Photo, area, height, inverted, joined, shared, width};
use image::{GrayImage, Luma, imageops::crop_imm};
use oxipix::imgproc::arith::add_weighted;
use oxipix::imgproc::components::{Connectivity, connected_components_with_stats};
use oxipix::imgproc::median::median_blur;
use oxipix::imgproc::threshold::{histogram, threshold_binary};

/// How far the brightness of the paper may be from its middle, as shares of it, the widest first.
const SPREADS: [f64; 5] = [0.35, 0.25, 0.16, 0.1, 0.06];
const MIN_SPREAD: f64 = 4.0;
/// A sheet fills this share of its box, also when it lies askew.
const MIN_FILL: f64 = 0.5;
/// The sheet is at most so many times as long and as wide as the text on it.
const MARGIN: u32 = 4;
/// So far outside of the sheet, in pixels of the reduced photo, the table has another brightness. A printed box has
/// paper on both sides of its line.
const OUTSIDE: [u32; 2] = [8, 18];
const MIN_STEP: f64 = 0.07;
const MIN_SIDES: usize = 3;

/// A sheet of paper with text.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Paper {
    /// The sheet and all of the text, in the reduced photo.
    pub corners: Corners,
    /// The sheet alone. Text can go on beside it, when it is a card on a page.
    pub sheet: Corners,
    /// How far the lines of text on it go down to the right, for each pixel.
    pub slope: f64,
    /// The share of its box that it fills.
    pub fill: f64,
    /// Darker than what is around it.
    pub is_darker: bool,
}

/// One side of a sheet.
struct Side {
    /// The outermost place of the sheet in every fourth row or column.
    edges: Vec<(u32, u32)>,
    /// The step to the outside.
    way: (i64, i64),
}

/// The part of the photo around a text.
struct Window {
    luma: GrayImage,
    /// Where it begins in the photo.
    from: (u32, u32),
    /// The text in the window.
    text: Corners,
    paper_level: f64,
}

impl Paper {
    /// `None` when the sheet cannot be told from what is around it.
    pub fn around(block: &Block, photo: &Photo) -> Option<Self> {
        let window = Window::new(block, &photo.luma);
        let found = SPREADS.iter().find_map(|spread| window.sheet(*spread))?;
        let (dx, dy) = window.from;
        let place = |of: Corners| (of.0 + dx, of.1 + dy, of.2 + dx, of.3 + dy);
        Some(Self {
            corners: place(found.corners),
            sheet: place(found.sheet),
            slope: block.slope(),
            ..found
        })
    }
}

impl Window {
    fn new(block: &Block, photo: &GrayImage) -> Self {
        let (left, top, right, bottom) = block.corners;
        let reach = MARGIN * width(block.corners).max(height(block.corners)) / 2;
        let from = (left.saturating_sub(reach), top.saturating_sub(reach));
        let to = (
            (right + reach).min(photo.width() - 1),
            (bottom + reach).min(photo.height() - 1),
        );
        let part = crop_imm(photo, from.0, from.1, to.0 - from.0 + 1, to.1 - from.1 + 1);
        let luma = median_blur(&part.to_image(), 2);
        let text = (left - from.0, top - from.1, right - from.0, bottom - from.1);
        let inside = crop_imm(&luma, text.0, text.1, width(text), height(text)).to_image();
        // Most of the block is paper.
        let share = if block.is_dark_on_bright { 0.65 } else { 0.35 };
        let paper_level = level(inside.as_raw(), share);
        Self {
            luma,
            from,
            text,
            paper_level,
        }
    }

    fn sheet(&self, spread: f64) -> Option<Paper> {
        let reach = (spread * self.paper_level).max(MIN_SPREAD);
        // A level of 0 would leave out what is quite black.
        let (low, high) = (self.paper_level - reach, self.paper_level + reach);
        let too_bright = self.above(high);
        let paper = if low <= 0.0 {
            GrayImage::from_pixel(self.luma.width(), self.luma.height(), Luma([255]))
        } else {
            self.above(low)
        };
        let mask = add_weighted(&paper, &too_bright, (1.0, -1.0, 0.0))?;
        let (labels, found) = connected_components_with_stats(&mask, Connectivity::Four);
        let largest = found
            .iter()
            .zip(1_u32..)
            .filter(|(stats, _)| {
                let (left, top, width, height) = stats.bbox;
                let columns = shared((left, left + width - 1), (self.text.0, self.text.2));
                let rows = shared((top, top + height - 1), (self.text.1, self.text.3));
                f64::from(columns) * f64::from(rows) >= 0.8 * area(self.text)
            })
            .max_by_key(|(stats, _)| stats.area)?;
        let (stats, label) = largest;
        let (left, top, across, down) = stats.bbox;
        let corners = (left, top, left + across - 1, top + down - 1);
        let fill = f64::from(stats.area) / area(corners);
        let is_small = across <= MARGIN * width(self.text) && down <= MARGIN * height(self.text);
        let whole = joined(corners, self.text);
        if fill < MIN_FILL || !is_small {
            return None;
        }
        let steps = self.steps(corners, label, &labels);
        let brighter = steps.iter().filter(|is_brighter| **is_brighter).count();
        (steps.len() >= MIN_SIDES).then_some(Paper {
            corners: whole,
            sheet: corners,
            slope: 0.0,
            fill,
            is_darker: 2 * brighter > steps.len(),
        })
    }

    /// White where the photo is brighter than this level.
    fn above(&self, level: f64) -> GrayImage {
        threshold_binary(&self.luma, level.clamp(0.0, 255.0) as u8)
    }

    /// Whether it is brighter outside of the sheet, for each side with another brightness there in most rows or columns.
    fn steps(&self, corners: Corners, label: u32, labels: &[u32]) -> Vec<bool> {
        let (left, top, right, bottom) = corners;
        let across = self.luma.width() as usize;
        let is_sheet = |x: u32, y: u32| labels[y as usize * across + x as usize] == label;
        let across_sheet = |y: u32| (left..=right).filter(move |&x| is_sheet(x, y));
        let down_sheet = |x: u32| (top..=bottom).filter(move |&y| is_sheet(x, y));
        let rows = || (top..=bottom).step_by(4);
        let columns = || (left..=right).step_by(4);
        let edges = |places: &mut dyn Iterator<Item = Option<(u32, u32)>>, way| Side {
            edges: places.flatten().collect(),
            way,
        };
        let sides = [
            edges(
                &mut rows().map(|y| Some((across_sheet(y).next()?, y))),
                (-1, 0),
            ),
            edges(
                &mut rows().map(|y| Some((across_sheet(y).next_back()?, y))),
                (1, 0),
            ),
            edges(
                &mut columns().map(|x| Some((x, down_sheet(x).next()?))),
                (0, -1),
            ),
            edges(
                &mut columns().map(|x| Some((x, down_sheet(x).next_back()?))),
                (0, 1),
            ),
        ];
        let least = (MIN_STEP * self.paper_level).max(MIN_SPREAD);
        let brighter = self.above(self.paper_level + least);
        let darker = inverted(&self.above(self.paper_level - least));
        // Whether the place at both distances outside of this edge is white.
        let is_step = |mask: &GrayImage, edge: (u32, u32), way: (i64, i64)| {
            OUTSIDE.iter().all(|&far| {
                let x = u32::try_from(i64::from(edge.0) + way.0 * i64::from(far));
                let y = u32::try_from(i64::from(edge.1) + way.1 * i64::from(far));
                let place = x.ok().zip(y.ok());
                place.and_then(|(x, y)| mask.get_pixel_checked(x, y)) == Some(&Luma([255]))
            })
        };
        let side = |Side { edges, way }: &Side| {
            let count = |mask| {
                edges
                    .iter()
                    .filter(|edge| is_step(mask, **edge, *way))
                    .count()
            };
            let (up, down) = (count(&brighter), count(&darker));
            (2 * (up + down) > edges.len()).then_some(up > down)
        };
        sides.iter().filter_map(side).collect()
    }
}

/// The brightness that this share of the pixels does not exceed.
fn level(pixels: &[u8], share: f64) -> f64 {
    let limit = share * pixels.len() as f64;
    let mut below = 0.0;
    let counts = histogram(pixels);
    let is_reached = |count: &u32| {
        below += f64::from(*count);
        below >= limit
    };
    counts.iter().position(is_reached).unwrap_or(0) as f64
}

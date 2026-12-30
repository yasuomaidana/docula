//! The digits of a line as boxes of ink, and what was read there.

use super::recognize::Glyph;
use image::{DynamicImage, GenericImageView, GrayImage, RgbImage};
use oxipix::imgproc::arith::convert_scale;
use oxipix::imgproc::components::{ComponentStats, Connectivity, connected_components_with_stats};
use oxipix::imgproc::threshold::{histogram, otsu_level, threshold_binary};
use oxipix::mosaic::rgba_to_luma_vec;

/// Marks lower than this part of the line are points, accents or dirt.
const MIN_HEIGHT: f32 = 0.17;
/// The space that a digit has on each side, in parts of its size.
pub(super) const MARGIN: f32 = 0.1;
/// Digits are not narrower or wider than this, in parts of their own height. Wider ones are two that touch, or low 0, 1 and 2 of a
/// font with old-style figures, which look like small cents.
const MIN_WIDTH: f32 = 0.4;
const MAX_WIDTH: f32 = 0.8;
const MAX_WIDTH_OF_ONE: f32 = 0.58;
const MAX_WIDTH_OF_FOUR: f32 = 0.9;

pub(super) fn is_digit(glyph: &Glyph) -> bool {
    glyph.text.starts_with(char::is_numeric)
}

pub(super) fn is_separator(glyph: &Glyph) -> bool {
    matches!(glyph.text.as_str(), "." | "," | "'")
}

pub(super) fn is_space(glyph: &Glyph) -> bool {
    glyph.text.trim().is_empty()
}

pub(super) fn is_currency(glyph: &Glyph) -> bool {
    matches!(glyph.text.as_str(), "$" | "€" | "£" | "¥")
}

/// The box of connected ink in the strip, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Mark {
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) right: f32,
    pub(super) bottom: f32,
    /// The width of the widest mark in it, and how many marks it is made of.
    widest: f32,
    count: usize,
    has_gap: bool,
    /// It holds characters side by side and another one above or below them.
    pub(super) is_stacked: bool,
    /// The glyph that was read there.
    pub(super) glyph: Option<usize>,
}

impl Mark {
    fn of(component: &ComponentStats) -> Self {
        let (left, top, width, height) = component.bbox;
        Self {
            left: left as f32,
            top: top as f32,
            right: (left + width) as f32,
            bottom: (top + height) as f32,
            widest: width as f32,
            count: 1,
            has_gap: false,
            is_stacked: false,
            glyph: None,
        }
    }

    /// Finds the glyph whose centre is nearest in a line of this width.
    fn with_glyph(self, glyphs: &[Glyph], width: f32) -> Self {
        let at = (self.left + self.right) / 2.0 / width;
        let printed = glyphs
            .iter()
            .enumerate()
            .filter(|(_, glyph)| !is_space(glyph));
        let distance = |glyph: &Glyph| (glyph.at - at).abs();
        let nearest = printed.min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)));
        Self {
            glyph: nearest.map(|(i, _)| i),
            ..self
        }
    }

    /// The part of it between two places, which was read as this digit. Its edges are left out, because they can hold ink of
    /// the digits beside it.
    fn slice(&self, (left, right): (f32, f32), glyph: usize, ink: &GrayImage) -> Self {
        let margin = MARGIN * (right - left);
        let (from, to) = ((left + margin) as u32, (right - margin) as u32);
        let height = (self.bottom - self.top) as u32;
        let part = ink.view(from, self.top as u32, (to - from).max(1), height);
        let (_, components) =
            connected_components_with_stats(&part.to_image(), Connectivity::Eight);
        let edges = components.iter().map(|component| component.bbox);
        let edges = edges.map(|(_, top, _, height)| (top, top + height));
        let (top, bottom) = edges
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
            .unwrap_or((0, height));
        Self {
            left,
            right,
            top: self.top + top as f32,
            bottom: self.top + bottom as f32,
            glyph: Some(glyph),
            ..*self
        }
    }

    pub(super) fn height(&self) -> f32 {
        self.bottom - self.top
    }

    fn is_above_or_below(&self, other: &Self) -> bool {
        let shared = self.right.min(other.right) - self.left.max(other.left);
        shared > 0.3 * (self.right - self.left).min(other.right - other.left)
    }

    /// Takes in a mark above or below it, such as the other half of a broken digit.
    fn join(&mut self, other: &Self) {
        self.has_gap |= self.bottom < other.top || other.bottom < self.top;
        self.left = self.left.min(other.left);
        self.right = self.right.max(other.right);
        self.widest = self.widest.max(other.widest);
        self.count += other.count;
        let is_wide = self.right - self.left > 1.3 * self.widest;
        self.is_stacked = self.has_gap && is_wide && self.count > 2;
        self.top = self.top.min(other.top);
        self.bottom = self.bottom.max(other.bottom);
    }

    /// Whether it is a single digit, and not a low one of a font with old-style figures.
    pub(super) fn is_slim(&self, glyphs: &[Glyph]) -> bool {
        let limit = match self.glyph.map(|glyph| glyphs[glyph].text.as_str()) {
            Some("1") => MAX_WIDTH_OF_ONE,
            Some("4") => MAX_WIDTH_OF_FOUR,
            _ => MAX_WIDTH,
        };
        self.right - self.left <= limit * self.height()
    }
}

/// The marks of the size of characters in a line that was read as `glyphs`, from left to right. Each digit has one of its
/// own where possible, and separators have none.
pub(super) fn marks(strip: RgbImage, glyphs: &[Glyph]) -> Vec<Mark> {
    let ink = ink(strip);
    let width = ink.width() as f32;
    let marks = components(&ink)
        .into_iter()
        .map(|mark| mark.with_glyph(glyphs, width))
        .filter(|mark| !mark.glyph.is_some_and(|glyph| is_separator(&glyphs[glyph])))
        .collect();
    cut_digits(marks, glyphs, &ink)
}

/// The connected ink of the size of characters.
fn components(ink: &GrayImage) -> Vec<Mark> {
    let height = ink.height() as f32;
    let (_, components) = connected_components_with_stats(ink, Connectivity::Eight);
    let mut marks: Vec<Mark> = components
        .iter()
        .map(Mark::of)
        // What reaches the edge belongs to the rows above and below, or is a border.
        .filter(|mark| mark.top > 0.0 && mark.bottom < height)
        .filter(|mark| mark.height() >= MIN_HEIGHT * height)
        .collect();
    marks.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut columns: Vec<Mark> = Vec::with_capacity(marks.len());
    for mark in marks {
        match columns
            .last_mut()
            .filter(|last| last.is_above_or_below(&mark))
        {
            Some(last) => last.join(&mark),
            None => columns.push(mark),
        }
    }
    columns
}

/// Cuts marks that hold several digits, which touch where the print is blurred, into one for each.
fn cut_digits(marks: Vec<Mark>, glyphs: &[Glyph], ink: &GrayImage) -> Vec<Mark> {
    let width = ink.width() as f32;
    let mut digits = vec![Vec::new(); marks.len()];
    for (i, glyph) in glyphs
        .iter()
        .enumerate()
        .filter(|(_, glyph)| is_digit(glyph))
    {
        let at = glyph.at * width;
        let distance = |mark: &Mark| (mark.left - at).max(at - mark.right).max(0.0);
        let nearest =
            (0..marks.len()).min_by(|a, b| distance(&marks[*a]).total_cmp(&distance(&marks[*b])));
        // A digit that has a mark of its own belongs to that one.
        let own = marks.iter().position(|mark| mark.glyph == Some(i));
        if let Some(mark) = own.or(nearest) {
            digits[mark].push(i);
        }
    }
    let cut = |(mark, digits): (Mark, Vec<usize>)| {
        let part = (mark.right - mark.left) / digits.len().max(1) as f32;
        if digits.len() < 2 || mark.is_stacked || part < MIN_WIDTH * mark.height() {
            return vec![mark];
        }
        let slices = digits.iter().enumerate().map(|(i, glyph)| {
            let left = mark.left + i as f32 * part;
            mark.slice((left, left + part), *glyph, ink)
        });
        slices.collect()
    };
    marks.into_iter().zip(digits).flat_map(cut).collect()
}

/// White where the strip has ink: on the fewer ones of the dark and the bright pixels.
fn ink(strip: RgbImage) -> GrayImage {
    let (width, height) = strip.dimensions();
    let grey = rgba_to_luma_vec(&DynamicImage::ImageRgb8(strip).into_rgba8());
    let grey = GrayImage::from_raw(width, height, grey).expect("one grey level per pixel");
    let level = otsu_level(&grey);
    let bright = threshold_binary(&grey, level);
    let dark = histogram(&bright)[0];
    if dark * 2 <= width * height {
        convert_scale(&bright, -1.0, 255.0)
    } else {
        bright
    }
}

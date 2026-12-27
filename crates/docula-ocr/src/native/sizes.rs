//! Finds digits of two sizes side by side in one line, such as the raised cents of "$1" and "99".
//!
//! The recognition network reads such a line as "$199", and is sure of it. It can also lose a digit where the size
//! changes. So the heights of the digits are measured in the picture.

use super::geometry::Quad;
use super::recognize::Glyph;
use image::{RgbImage, imageops};
use std::ops::Range;

/// The height at which a line is measured.
const STRIP_HEIGHT: u32 = 64;
/// Marks lower than this part of the line are points, accents or dirt.
const MIN_HEIGHT: f32 = 0.17;
/// Digits whose heights have a ratio above this have one size. On creased paper it goes down to 0.8.
const SAME_SIZE: f32 = 0.78;
/// Digits whose upper and lower ends are both this much higher, in parts of the height of the larger, are raised.
const SHIFT: f32 = 0.2;
/// Digits stand on one line if their lower ends differ by less than this.
const LEVEL: f32 = 0.12;
/// Digits further apart than this, in parts of the height of the larger, are two numbers.
const MAX_GAP: f32 = 0.7;
/// The width of a digit in parts of its height is below the first number, that of a "1" below the second.
const MAX_WIDTH: f32 = 0.88;
const MAX_WIDTH_OF_ONE: f32 = 0.6;
/// In fonts with old-style figures 0, 1 and 2 are only as high as "x", at least this part of the others.
const OLD_STYLE_RATIO: f32 = 0.6;
/// The others are as high as each other there, up to this ratio.
const OLD_STYLE_HEIGHT: f32 = 0.9;
/// The width of a low 0 or 2 there is above this; it is 0.84 or more in Georgia and Hoefler, and 0.80 in Verdana Bold.
const MIN_OLD_STYLE_WIDTH: f32 = 0.82;

/// What the digits of a line look like.
#[derive(Debug, PartialEq)]
pub(super) enum Sizes {
    One,
    /// The parts of the line, each with digits of one size.
    Several(Vec<Quad>),
    /// They seem to have several, but where one ends cannot be told.
    Unclear,
}

/// Measures the digits of the line in `quad`, which was read as `glyphs`.
pub(super) fn measure(image: &RgbImage, quad: &Quad, glyphs: &[Glyph]) -> Sizes {
    let is_pair = |pair: &[Glyph]| pair.iter().all(is_digit);
    let has_neighbours = glyphs.windows(2).any(is_pair)
        || glyphs
            .windows(3)
            .any(|three| is_digit(&three[0]) && is_space(&three[1]) && is_digit(&three[2]));
    if !has_neighbours {
        return Sizes::One;
    }
    let ratio = quad.width() / quad.height().max(1.0);
    let width = (STRIP_HEIGHT as f32 * ratio).ceil().clamp(8.0, 8192.0) as u32;
    let strip = quad.crop(image, width, STRIP_HEIGHT);
    let size = (width as f32, STRIP_HEIGHT as f32);
    let mut marks = marks(&strip);
    marks.retain(|mark| {
        let glyph = nearest(glyphs, mark, size.0);
        !glyph.is_some_and(|glyph| is_separator(&glyphs[glyph]))
    });
    let mut small: Vec<Range<usize>> = Vec::new();
    for number in numbers(&marks, glyphs, size.0) {
        match small_part(&marks, number, glyphs, size.0) {
            Change::None => {}
            Change::To(run) => small.push(run),
            Change::Unclear => return Sizes::Unclear,
        }
    }
    if small.is_empty() {
        return Sizes::One;
    }
    Sizes::Several(parts(&marks, &small, size, quad))
}

fn is_digit(glyph: &Glyph) -> bool {
    glyph.text.starts_with(char::is_numeric)
}

fn is_separator(glyph: &Glyph) -> bool {
    matches!(glyph.text.as_str(), "." | "," | "'")
}

fn is_space(glyph: &Glyph) -> bool {
    glyph.text.trim().is_empty()
}

/// The box of connected ink in the strip, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mark {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    /// The width of the widest mark in it, and how many marks it is made of.
    widest: f32,
    count: usize,
    has_gap: bool,
    /// It holds characters side by side and another one above or below them.
    is_stacked: bool,
}

impl Mark {
    fn height(&self) -> f32 {
        self.bottom - self.top
    }

    /// Whether it is smaller than another one and ends higher.
    fn is_raised_beside(&self, other: &Self) -> bool {
        self.height() < SAME_SIZE * other.height()
            && other.bottom - self.bottom >= SHIFT * other.height()
    }

    /// Whether it stands higher than another one, with both ends.
    fn is_shifted(&self, other: &Self, by: f32) -> bool {
        other.top - self.top >= by && other.bottom - self.bottom >= by
    }

    /// Whether two digits differ in size or height.
    fn differs(&self, other: &Self) -> bool {
        let larger = self.height().max(other.height());
        let by = SHIFT * larger;
        self.height().min(other.height()) < SAME_SIZE * larger
            || self.is_shifted(other, by)
            || other.is_shifted(self, by)
    }

    /// The width in parts of the height.
    fn shape(&self) -> f32 {
        (self.right - self.left) / self.height()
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
}

/// The marks of the size of characters, from left to right.
fn marks(strip: &RgbImage) -> Vec<Mark> {
    let (width, height) = strip.dimensions();
    let mut ink = ink(strip);
    let mut marks: Vec<Mark> = Vec::new();
    for x in 0..width {
        for y in 0..height {
            let Some(mark) = take_mark(&mut ink, (width, height), (x, y)) else {
                continue;
            };
            // What reaches the edge belongs to the rows above and below, or is a border.
            let is_inside = mark.top > 0.0 && mark.bottom < height as f32;
            if is_inside && mark.height() >= MIN_HEIGHT * height as f32 {
                marks.push(mark);
            }
        }
    }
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

/// Which pixels hold ink: the fewer ones of the dark and the bright.
fn ink(strip: &RgbImage) -> Vec<bool> {
    let grey = imageops::grayscale(strip).into_raw();
    let limit = threshold(&grey);
    let dark = grey.iter().filter(|value| **value <= limit).count();
    let is_dark = dark * 2 <= grey.len();
    grey.iter()
        .map(|value| (*value <= limit) == is_dark)
        .collect()
}

/// The value that divides the pixels best into dark and bright ones (Otsu).
fn threshold(grey: &[u8]) -> u8 {
    let mut counts = [0.0_f64; 256];
    for value in grey {
        counts[usize::from(*value)] += 1.0;
    }
    let all: f64 = counts.iter().sum();
    let sum: f64 = (0..).zip(&counts).map(|(i, n)| f64::from(i) * n).sum();
    let (mut dark, mut dark_sum) = (0.0, 0.0);
    let mut best = (0.0, 0);
    for (value, count) in (0..=u8::MAX).zip(&counts) {
        dark += count;
        dark_sum += f64::from(value) * count;
        let bright = all - dark;
        if dark == 0.0 || bright == 0.0 {
            continue;
        }
        let contrast = dark * bright * (dark_sum / dark - (sum - dark_sum) / bright).powi(2);
        if contrast > best.0 {
            best = (contrast, value);
        }
    }
    best.1
}

/// Removes the connected ink around a pixel and gives its box.
fn take_mark(ink: &mut [bool], (width, height): (u32, u32), start: (u32, u32)) -> Option<Mark> {
    let at = |(x, y): (u32, u32)| (y * width + x) as usize;
    if !std::mem::take(&mut ink[at(start)]) {
        return None;
    }
    let (mut min, mut max) = (start, start);
    let mut open = vec![start];
    while let Some((x, y)) = open.pop() {
        min = (min.0.min(x), min.1.min(y));
        max = (max.0.max(x), max.1.max(y));
        for near_y in y.saturating_sub(1)..=(y + 1).min(height - 1) {
            for near_x in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                if std::mem::take(&mut ink[at((near_x, near_y))]) {
                    open.push((near_x, near_y));
                }
            }
        }
    }
    Some(Mark {
        left: min.0 as f32,
        top: min.1 as f32,
        right: (max.0 + 1) as f32,
        bottom: (max.1 + 1) as f32,
        widest: (max.0 + 1 - min.0) as f32,
        count: 1,
        has_gap: false,
        is_stacked: false,
    })
}

enum Change {
    None,
    /// These marks are the smaller digits.
    To(Range<usize>),
    Unclear,
}

/// The marks of each number with at least two digits.
fn numbers(marks: &[Mark], glyphs: &[Glyph], width: f32) -> Vec<Range<usize>> {
    let goes_on = |a: &Mark, b: &Mark| {
        let (Some(from), Some(to)) = (nearest(glyphs, a, width), nearest(glyphs, b, width)) else {
            return false;
        };
        let between = glyphs.get(from + 1..to).unwrap_or_default();
        let is_of_number =
            |glyph: &Glyph| is_digit(glyph) || is_separator(glyph) || is_space(glyph);
        is_digit(&glyphs[from])
            && is_digit(&glyphs[to])
            && between.iter().all(is_of_number)
            && b.left - a.right <= MAX_GAP * a.height().max(b.height())
    };
    let mut start = 0;
    let mut numbers = Vec::new();
    for number in marks.chunk_by(goes_on) {
        let end = start + number.len();
        if number.len() > 1 {
            numbers.push(start..end);
        }
        start = end;
    }
    numbers
}

/// Looks for small digits at one end of a number. Digits that differ in other ways are badly printed or creased.
fn small_part(marks: &[Mark], number: Range<usize>, glyphs: &[Glyph], width: f32) -> Change {
    // "99" above "EUR". Stacked marks in other places are the halves of broken digits.
    if marks[number.end - 1].is_stacked && !marks[number.end - 2].is_stacked {
        return Change::Unclear;
    }
    let glyph_of = |mark: &Mark| nearest(glyphs, mark, width);
    let is_printed = |at: usize| {
        glyph_of(&marks[at - 1])
            .zip(glyph_of(&marks[at]))
            .and_then(|(from, to)| glyphs.get(from + 1..to))
            .is_some_and(|between| between.iter().any(is_separator))
    };
    let digits: Vec<Digit> = marks[number.clone()]
        .iter()
        .map(|mark| Digit {
            mark: *mark,
            text: glyph_of(mark).map_or("", |glyph| glyphs[glyph].text.as_str()),
        })
        .collect();
    let differs = |i: &usize| digits[i - 1].mark.differs(&digits[*i].mark);
    let changes: Vec<usize> = (1..digits.len()).filter(differs).collect();
    match changes[..] {
        [] => Change::None,
        [at] if is_printed(number.start + at) => Change::None,
        [at] => match has_old_style(&digits) {
            Some(true) => Change::None,
            Some(false) => Change::Unclear,
            None => change_at(&digits, at, number.start),
        },
        _ if fits_old_style(&digits) => Change::None,
        // In a font with old-style figures the raised digits differ too.
        _ => match raised_end(&digits) {
            Some(at) if is_printed(number.start + at) => Change::None,
            Some(at) if digits[at..].iter().all(Digit::is_slim) => {
                Change::To(number.start + at..number.end)
            }
            Some(_) => Change::Unclear,
            None => Change::None,
        },
    }
}

struct Digit<'a> {
    mark: Mark,
    text: &'a str,
}

impl Digit<'_> {
    /// Whether it is no two digits that touch.
    fn is_single(&self) -> bool {
        self.is_slim() || self.text != "1" && self.mark.shape() <= MAX_WIDTH
    }

    /// Whether it is also narrower than in a font with old-style figures.
    fn is_slim(&self) -> bool {
        let limit = match self.text {
            "1" => MAX_WIDTH_OF_ONE,
            "0" | "2" => MIN_OLD_STYLE_WIDTH,
            _ => MAX_WIDTH,
        };
        self.mark.shape() <= limit
    }

    /// How far its top and bottom are from those of a low digit in a font with old-style figures.
    fn old_style_ends(&self) -> Option<(i32, i32)> {
        match self.text {
            "0" | "1" | "2" => Some((0, 0)),
            "6" | "8" => Some((1, 0)),
            "3" | "4" | "5" | "7" | "9" => Some((0, 1)),
            _ => None,
        }
    }
}

/// Judges a number whose digits differ at one place.
fn change_at(digits: &[Digit], at: usize, start: usize) -> Change {
    let (before, behind) = (&digits[at - 1].mark, &digits[at].mark);
    let is_first = before.height() < behind.height();
    let (small, digit, large) = if is_first {
        (0..at, before, behind)
    } else {
        (at..digits.len(), behind, before)
    };
    let rise = (large.bottom - digit.bottom) / large.height();
    let is_raised = rise >= SHIFT;
    // A single low digit on the line, or low ones in front, are not whole.
    if !is_raised && (small.len() == 1 || is_first) {
        return Change::None;
    }
    // Two digits that have the same places in every font.
    let is_same_kind = digits[at - 1].old_style_ends() == digits[at].old_style_ends();
    let is_whole = digits[small.clone()].iter().all(|digit| {
        if is_same_kind {
            digit.is_single()
        } else {
            digit.is_slim()
        }
    });
    if is_whole && (is_raised || rise.abs() <= LEVEL) {
        Change::To(start + small.start..start + small.end)
    } else {
        Change::Unclear
    }
}

/// Where the digits begin that are smaller and higher than those before them.
fn raised_end(digits: &[Digit]) -> Option<usize> {
    (1..digits.len()).find(|at| {
        let (before, behind) = digits.split_at(*at);
        let (last, first) = (&digits[at - 1], &digits[*at]);
        // Digits of one kind have the same places in every font.
        let is_raised_in_kind = last.old_style_ends() == first.old_style_ends()
            && first.mark.is_raised_beside(&last.mark)
            && fits_old_style(before)
            && fits_old_style(behind);
        let marks = before.iter().map(|digit| digit.mark);
        let height = marks.clone().map(|mark| mark.height()).fold(0.0, f32::max);
        let bottom = marks.map(|mark| mark.bottom).fold(f32::MAX, f32::min);
        is_raised_in_kind
            || behind.iter().all(|digit| {
                bottom - digit.mark.bottom >= SHIFT * height
                    && digit.mark.height() < OLD_STYLE_HEIGHT * height
            })
    })
}

/// Whether every digit stands as in a font with old-style figures: 0, 1 and 2 are low, 6 and 8 rise above them, and the
/// others go below the line.
fn fits_old_style(digits: &[Digit]) -> bool {
    let fits = |distance: f32, expected: i32, height: f32| match expected {
        0 => distance.abs() <= LEVEL * height,
        _ => distance * expected as f32 > LEVEL * height,
    };
    digits.windows(2).all(|pair| {
        let (a, b) = (&pair[0].mark, &pair[1].mark);
        let (Some(from), Some(to)) = (pair[0].old_style_ends(), pair[1].old_style_ends()) else {
            return false;
        };
        let height = a.height().max(b.height());
        let is_change = (from == (0, 0)) != (to == (0, 0));
        let ratio = if is_change {
            OLD_STYLE_RATIO
        } else {
            OLD_STYLE_HEIGHT
        };
        fits(a.top - b.top, to.0 - from.0, height)
            && fits(b.bottom - a.bottom, to.1 - from.1, height)
            && a.height().min(b.height()) >= ratio * height
    })
}

/// Whether a number that changes once is printed in such a font. Small cents can stand in the same places, but are not as
/// wide as the low digits there. `None` when they are cents, or do not fit; `Some(false)` when it cannot be told.
fn has_old_style(digits: &[Digit]) -> Option<bool> {
    if !fits_old_style(digits) {
        return None;
    }
    let is_low = |digit: &&Digit| digit.old_style_ends() == Some((0, 0));
    let mut low = digits.iter().filter(is_low).peekable();
    if low.peek().is_none() {
        return Some(true);
    }
    if low.clone().all(Digit::is_slim) {
        return None;
    }
    let is_wide = low
        .clone()
        .all(|digit| digit.text == "1" || !digit.is_slim());
    let is_last = digits.last().as_ref().is_some_and(is_low);
    let has_zero = low.any(|digit| digit.mark.shape() > MAX_WIDTH);
    Some(is_wide && (has_zero || !is_last))
}

/// The glyph whose centre is nearest to that of a mark in a line of this width.
fn nearest(glyphs: &[Glyph], mark: &Mark, width: f32) -> Option<usize> {
    let at = (mark.left + mark.right) / 2.0 / width;
    let printed = glyphs
        .iter()
        .enumerate()
        .filter(|(_, glyph)| !is_space(glyph));
    let distance = |glyph: &Glyph| (glyph.at - at).abs();
    printed
        .min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)))
        .map(|(i, _)| i)
}

/// Cuts the line around each run of small digits. A small part is as high above and below its digits as the line is
/// around the larger ones, in proportion.
fn parts(
    marks: &[Mark],
    small: &[Range<usize>],
    (width, height): (f32, f32),
    quad: &Quad,
) -> Vec<Quad> {
    let cut_before = |i: usize| match i {
        0 => 0.0,
        i if i == marks.len() => 1.0,
        i => (marks[i - 1].right + marks[i].left) / 2.0 / width,
    };
    let extent = |marks: &[Mark]| {
        let top = marks.iter().map(|mark| mark.top).fold(height, f32::min);
        let bottom = marks.iter().map(|mark| mark.bottom).fold(0.0, f32::max);
        (top / height, bottom / height)
    };
    let mut parts = Vec::new();
    let mut end = 0;
    for run in small {
        if run.start > end {
            parts.push(quad.slice(cut_before(end), cut_before(run.start)));
        }
        let neighbour = if run.start > 0 {
            run.start - 1
        } else {
            run.end
        };
        let (top, bottom) = extent(&marks[run.clone()]);
        let (large_top, large_bottom) = extent(&marks[neighbour..=neighbour]);
        let scale = (bottom - top) / (large_bottom - large_top);
        let part = quad.slice(cut_before(run.start), cut_before(run.end));
        let from = (top - large_top * scale).max(0.0);
        let to = (bottom + (1.0 - large_bottom) * scale).min(1.0);
        parts.push(part.slice_across(from, to));
        end = run.end;
    }
    if end < marks.len() {
        parts.push(quad.slice(cut_before(end), 1.0));
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    use rstest::rstest;

    /// The characters of a line with the boxes of their ink: left, top, width and height in pixels.
    type Printed = (&'static str, [u32; 4]);

    /// Draws a hollow box for each character on a line of 200 x 64 pixels.
    fn sizes(printed: &[Printed], paper: u8) -> Sizes {
        let mut image = RgbImage::from_pixel(200, 64, Rgb([paper; 3]));
        for (_, [left, top, width, height]) in printed {
            for (x, y) in (0..*width).flat_map(|x| (0..*height).map(move |y| (x, y))) {
                let is_edge = x < 2 || y < 2 || x + 2 >= *width || y + 2 >= *height;
                if is_edge {
                    image.put_pixel(left + x, top + y, Rgb([255 - paper; 3]));
                }
            }
        }
        let glyphs: Vec<Glyph> = printed
            .iter()
            .filter(|(text, _)| !text.is_empty())
            .map(|(text, [left, _, width, _])| Glyph {
                text: (*text).to_string(),
                score: 1.0,
                at: (*left as f32 + *width as f32 / 2.0) / 200.0,
            })
            .collect();
        let quad = Quad([(0.0, 0.0), (200.0, 0.0), (200.0, 64.0), (0.0, 64.0)]);
        measure(&image, &quad, &glyphs)
    }

    const ONE: Printed = ("1", [30, 12, 12, 40]);
    const RAISED: [Printed; 2] = [("9", [46, 12, 14, 22]), ("9", [64, 12, 14, 22])];

    #[rstest]
    #[case::dark_on_bright(250)]
    #[case::bright_on_dark(5)]
    fn raised_digits_are_a_part_of_their_own(#[case] paper: u8) {
        let Sizes::Several(parts) = sizes(&[ONE, RAISED[0], RAISED[1]], paper) else {
            panic!("two sizes");
        };
        let [large, small] = parts[..] else {
            panic!("{parts:?}");
        };
        assert_eq!(
            large.0,
            [(0.0, 0.0), (44.0, 0.0), (44.0, 64.0), (0.0, 64.0)]
        );
        // 22 of 40 pixels high, so the margins are 22/40 of 12 pixels.
        let expected = [(44.0, 5.4), (200.0, 5.4), (200.0, 40.6), (44.0, 40.6)];
        for (corner, expected) in small.0.iter().zip(expected) {
            assert!(
                (corner.0 - expected.0).abs() < 0.1 && (corner.1 - expected.1).abs() < 0.1,
                "{small:?}"
            );
        }
    }

    #[test]
    fn text_behind_the_small_digits_is_a_third_part() {
        let printed = [ONE, RAISED[0], RAISED[1], ("k", [120, 12, 20, 40])];
        assert!(matches!(sizes(&printed, 250), Sizes::Several(parts) if parts.len() == 3));
    }

    /// `<sup>` of a browser makes the cents hardly smaller.
    #[rstest]
    #[case::large_but_raised(&[ONE, ("9", [46, 2, 20, 33]), ("9", [70, 2, 20, 33])], 2)]
    #[case::on_the_line(&[ONE, ("9", [46, 30, 14, 22]), ("9", [64, 30, 14, 22])], 2)]
    #[case::footnote(&[ONE, ("5", [46, 12, 24, 40]), ("3", [74, 12, 12, 20])], 2)]
    #[case::raised_beside_a_deep_digit(&[("5", [30, 12, 24, 40]), ("0", [58, 12, 14, 24]), ("0", [76, 12, 14, 24])], 2)]
    #[case::large_and_raised_beside_a_deep_digit(&[("5", [30, 14, 24, 40]), ("6", [58, 4, 20, 33]), ("8", [82, 4, 20, 33])], 2)]
    #[case::wide_after_a_digit_of_its_kind(&[("2", [30, 12, 30, 40]), ("2", [64, 12, 19, 22]), ("5", [86, 12, 14, 22])], 2)]
    #[case::faint_and_raised(&[ONE, ("2", [46, 12, 9, 12]), ("5", [59, 13, 10, 17])], 2)]
    #[case::very_small(&[ONE, ("9", [46, 12, 8, 13]), ("9", [58, 12, 8, 13])], 2)]
    #[case::two_amounts(&[ONE, RAISED[0], ("-", [90, 30, 4, 4]), ("1", [110, 12, 12, 40]), ("5", [126, 12, 14, 22])], 4)]
    fn several_sizes(#[case] printed: &[Printed], #[case] parts: usize) {
        assert!(matches!(sizes(printed, 250), Sizes::Several(found) if found.len() == parts));
    }

    #[test]
    fn a_digit_that_was_not_read_counts() {
        let printed = [ONE, RAISED[0], ("", RAISED[1].1)];
        assert!(matches!(sizes(&printed, 250), Sizes::Several(parts) if parts.len() == 2));
    }

    #[rstest]
    #[case::one_size(&[ONE, ("5", [46, 13, 24, 39])], true)]
    #[case::separator_between(&[ONE, (".", [46, 46, 6, 6]), ("9", [56, 30, 14, 22])], true)]
    #[case::letters(&[("T", [30, 12, 20, 40]), ("o", [54, 30, 14, 22]), ("1", [90, 12, 12, 40]), ("2", [106, 12, 24, 40])], true)]
    #[case::two_columns(&[ONE, ("9", [100, 30, 14, 22]), ("9", [118, 30, 14, 22])], true)]
    #[case::old_style_figures(&[("3", [30, 20, 24, 40]), ("0", [58, 20, 26, 28]), ("0", [88, 20, 26, 28])], true)]
    #[case::old_style_low_and_deep(&[("2", [30, 24, 26, 28]), ("7", [60, 24, 24, 40])], true)]
    #[case::old_style_high_and_deep(&[("5", [30, 20, 24, 40]), ("6", [58, 8, 24, 40])], true)]
    #[case::old_style_with_a_one(&[("0", [30, 20, 26, 28]), ("1", [60, 20, 12, 28]), ("3", [76, 20, 24, 40])], true)]
    #[case::a_creased_digit(&[ONE, ("5", [46, 28, 24, 24]), ("2", [74, 12, 24, 40])], true)]
    #[case::a_creased_digit_behind_a_comma(&[ONE, (",", [46, 40, 6, 16]), ("5", [56, 18, 14, 24]), ("0", [74, 18, 22, 38])], true)]
    #[case::a_faint_last_digit(&[ONE, ("2", [46, 12, 24, 40]), ("5", [74, 28, 16, 24])], true)]
    #[case::ink_of_the_row_above(&[ONE, ("2", [46, 12, 24, 40]), ("5", [74, 0, 16, 24])], true)]
    #[case::wide_ones(&[("1", [30, 12, 28, 40]), ("1", [62, 12, 20, 28]), ("1", [86, 12, 20, 28])], false)]
    #[case::ones_beside_a_deep_digit(&[("9", [30, 20, 24, 40]), ("1", [58, 20, 18, 28]), ("1", [80, 20, 18, 28])], false)]
    #[case::hardly_wide_beside_a_deep_digit(&[("9", [30, 12, 30, 40]), ("0", [64, 12, 24, 29])], false)]
    #[case::raised_old_style(&[("2", [30, 22, 24, 28]), ("2", [60, 18, 14, 17]), ("5", [80, 18, 15, 23])], false)]
    #[case::raised_old_style_with_a_deep_digit(&[("1", [30, 18, 17, 23]), ("2", [51, 18, 23, 23]), ("2", [78, 15, 17, 17]), ("5", [99, 15, 16, 23])], false)]
    #[case::digits_grown_together(&[ONE, ("9", [46, 12, 34, 20]), ("9", [46, 12, 34, 20])], false)]
    #[case::something_below(&[ONE, RAISED[0], RAISED[1], ("", [50, 38, 24, 16])], false)]
    fn other_lines(#[case] printed: &[Printed], #[case] is_one: bool) {
        let expected = if is_one { Sizes::One } else { Sizes::Unclear };
        assert_eq!(sizes(printed, 250), expected);
    }
}

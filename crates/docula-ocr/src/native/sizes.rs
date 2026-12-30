//! Finds digits of two sizes side by side in one line, such as the raised cents of "$1" and "99".
//!
//! The recognition network reads such a line as "$199", and is sure of it. It can also lose a digit where the size
//! changes. So the heights of the digits are measured in the picture. Only a plain change from one size to another is
//! taken for two parts. An amount whose digits differ in another way is unclear, unless its cents are printed behind a
//! separator: then it is complete, and the digits are those of a font with old-style figures, or creased.

use super::geometry::Quad;
use super::marks::{MARGIN, Mark, is_currency, is_digit, is_separator, is_space, marks};
use super::recognize::Glyph;
use image::RgbImage;
use std::ops::Range;

/// The height at which a line is measured.
const STRIP_HEIGHT: u32 = 64;
/// All distances below are in parts of the height of the larger digits.
///
/// Small digits are not higher than this.
const SMALL: f32 = 0.78;
/// No digit of the same font is as low as this beside another one.
const VERY_SMALL: f32 = 0.62;
/// Digits lower than this are not of the same size.
const SAME_SIZE: f32 = 0.88;
/// Digits stand on one line if their lower ends differ by less than this.
const LEVEL: f32 = 0.12;
/// Digits whose lower ends are this much higher are raised.
const RAISED: f32 = 0.2;
/// The space around a digit is up to this, and a blank between words is wider.
const WORD_GAP: f32 = 0.35;
/// What the digits of a line look like.
#[derive(Debug, PartialEq)]
pub(super) enum Sizes {
    One,
    /// The parts of the line, each with digits of one size. Their edges are those of the digits, so that the gap
    /// between them is the printed one.
    Several {
        parts: Vec<Quad>,
        /// Two small digits stand right behind larger ones, as cents do.
        has_small_cents: bool,
    },
    /// They seem to have several, but where one ends cannot be told.
    Unclear,
}

/// Measures the digits of the line in `quad`, which was read as `glyphs`.
pub(super) fn measure(image: &RgbImage, quad: &Quad, glyphs: &[Glyph]) -> Sizes {
    if glyphs.iter().filter(|glyph| is_digit(glyph)).count() < 2 {
        return Sizes::One;
    }
    let ratio = quad.width() / quad.height().max(1.0);
    let width = (STRIP_HEIGHT as f32 * ratio).ceil().clamp(8.0, 8192.0) as u32;
    let strip = quad.crop(image, width, STRIP_HEIGHT);
    let size = (width as f32, STRIP_HEIGHT as f32);
    let marks = marks(strip, glyphs);
    let numbers = numbers(&marks, glyphs);
    if has_lost_digits(&marks, glyphs) {
        return Sizes::Unclear;
    }
    let mut small: Vec<Range<usize>> = Vec::new();
    let mut has_small_cents = false;
    for number in numbers {
        match small_part(&Number::of(&marks[number.clone()], glyphs)) {
            Change::None => {}
            Change::To(run) => small.push(number.start + run.start..number.start + run.end),
            Change::Cents(run) => {
                has_small_cents = true;
                small.push(number.start + run.start..number.start + run.end);
            }
            Change::Unclear => return Sizes::Unclear,
        }
    }
    if small.is_empty() {
        return Sizes::One;
    }
    Sizes::Several {
        parts: parts(&marks, &small, size, quad),
        has_small_cents,
    }
}

/// Whether a number was read behind this glyph, a currency.
fn is_amount_behind(glyphs: &[Glyph], at: usize) -> bool {
    glyphs[..at]
        .iter()
        .rfind(|glyph| !is_space(glyph))
        .is_some_and(is_currency)
}

/// Whether a currency was read behind a number that ends before `end`, and no other number behind that.
fn is_amount_before(glyphs: &[Glyph], end: usize) -> bool {
    let mut behind = glyphs[end..].iter().filter(|glyph| !is_space(glyph));
    behind.next().is_some_and(is_currency) && !behind.next().is_some_and(is_digit)
}

/// Small raised "00" that touch are read as this.
fn is_degree(glyph: Option<&Glyph>) -> bool {
    glyph.is_some_and(|glyph| matches!(glyph.text.as_str(), "°" | "º"))
}

/// Whether an amount without printed cents has not one mark for each of its digits: some touch, or were not read.
fn has_lost_digits(marks: &[Mark], glyphs: &[Glyph]) -> bool {
    let of_number = |glyph: &Glyph| is_digit(glyph) || is_separator(glyph);
    let mut start = 0;
    glyphs
        .chunk_by(|a, b| of_number(a) == of_number(b))
        .any(|run| {
            let place = start..start + run.len();
            start = place.end;
            let digits = run.iter().filter(|glyph| is_digit(glyph)).count();
            let printed = marks
                .iter()
                .filter(|mark| mark.glyph.is_some_and(|glyph| place.contains(&glyph)));
            digits > 1
                && (is_amount_behind(glyphs, place.start) || is_amount_before(glyphs, place.end))
                && !has_cents(run.iter().map(is_separator))
                && (is_degree(glyphs.get(place.end)) || printed.count() < digits)
        })
}

/// Whether the last separator of a number has two digits behind it.
fn has_cents(is_separator: impl DoubleEndedIterator<Item = bool> + ExactSizeIterator) -> bool {
    is_separator.rev().position(|is_separator| is_separator) == Some(2)
}

enum Change {
    None,
    /// These digits are the smaller ones.
    To(Range<usize>),
    /// These two digits are smaller and stand right behind the others.
    Cents(Range<usize>),
    Unclear,
}

/// The marks of each number with at least two digits.
fn numbers(marks: &[Mark], glyphs: &[Glyph]) -> Vec<Range<usize>> {
    let goes_on = |a: &Mark, b: &Mark| {
        let (Some(from), Some(to)) = (a.glyph, b.glyph) else {
            return false;
        };
        let between = glyphs.get(from + 1..to).unwrap_or_default();
        let is_of_number =
            |glyph: &Glyph| is_digit(glyph) || is_separator(glyph) || is_space(glyph);
        // Without a blank the network took them for one number, however far apart they are.
        let is_read_apart = between.iter().any(is_space)
            && b.left - a.right > WORD_GAP * a.height().max(b.height());
        is_digit(&glyphs[from])
            && is_digit(&glyphs[to])
            && between.iter().all(is_of_number)
            && !is_read_apart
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

impl Mark {
    /// Whether it is smaller than another digit and ends above it.
    fn is_raised_behind(&self, other: &Self) -> bool {
        let height = other.height();
        other.bottom - self.bottom > MARGIN * height && self.height() < SAME_SIZE * height
    }
}

struct Number<'a> {
    digits: &'a [Mark],
    glyphs: &'a [Glyph],
}

/// Digits of one size on one line.
struct Group {
    height: f32,
    bottom: f32,
    is_even: bool,
}

impl Group {
    /// How much higher these digits end than the larger ones.
    fn rise_over(&self, large: &Self) -> f32 {
        (large.bottom - self.bottom) / large.height
    }
}

impl<'a> Number<'a> {
    fn of(digits: &'a [Mark], glyphs: &'a [Glyph]) -> Self {
        Self { digits, glyphs }
    }

    fn group(&self, range: Range<usize>) -> Group {
        let digits = &self.digits[range];
        let count = digits.len() as f32;
        let (mut low, mut high) = ((f32::MAX, f32::MAX), (0.0_f32, 0.0_f32));
        for digit in digits {
            low = (low.0.min(digit.height()), low.1.min(digit.bottom));
            high = (high.0.max(digit.height()), high.1.max(digit.bottom));
        }
        Group {
            height: digits.iter().map(Mark::height).sum::<f32>() / count,
            bottom: digits.iter().map(|digit| digit.bottom).sum::<f32>() / count,
            is_even: low.0 >= SAME_SIZE * high.0 && high.1 - low.1 <= LEVEL * high.0,
        }
    }

    /// The gap before a digit.
    fn gap(&self, at: usize) -> f32 {
        let (before, behind) = (&self.digits[at - 1], &self.digits[at]);
        (behind.left - before.right) / before.height().max(behind.height())
    }

    fn has_separator_before(&self, at: usize) -> bool {
        let glyph = |at: usize| self.digits[at].glyph;
        let between = glyph(at - 1).zip(glyph(at));
        let between = between.and_then(|(from, to)| self.glyphs.get(from + 1..to));
        between.is_some_and(|between| between.iter().any(is_separator))
    }

    /// The number as it was read, also the digits without a mark, and what stands behind it.
    fn read(&self) -> (&[Glyph], &[Glyph]) {
        let first = self.digits[0].glyph.unwrap_or(self.glyphs.len());
        let read = &self.glyphs[first..];
        let of_number = |glyph: &&Glyph| is_digit(glyph) || is_separator(glyph);
        read.split_at(read.iter().take_while(of_number).count())
    }

    /// Whether cents were read behind a separator, also where two digits touch.
    fn has_cents(&self) -> bool {
        has_cents(self.read().0.iter().map(is_separator))
    }

    fn has_currency(&self) -> bool {
        let first = self.digits[0].glyph;
        first.is_some_and(|first| {
            let end = first + self.read().0.len();
            is_amount_behind(self.glyphs, first) || is_amount_before(self.glyphs, end)
        })
    }

    /// Whether it can be an amount: no "500 g" or "750 ml", and no "004711".
    fn may_be_amount(&self) -> bool {
        let (read, behind) = self.read();
        let unit = behind.iter().find(|glyph| !is_space(glyph));
        let is_measured = unit.is_some_and(|glyph| matches!(glyph.text.as_str(), "g" | "m"));
        let is_padded = read.len() > 3 && read[0].text == "0" && is_digit(&read[1]);
        self.has_currency() || !is_measured && !is_padded
    }

    fn is_slim(&self, range: Range<usize>) -> bool {
        self.digits[range]
            .iter()
            .all(|digit| digit.is_slim(self.glyphs))
    }

    /// Judges the digits before and from `at` on. `None` if they are not two groups of different size.
    fn change(&self, at: usize) -> Option<Change> {
        let count = self.digits.len();
        let (before, behind) = (self.group(0..at), self.group(at..count));
        let is_first = before.height < behind.height;
        let (run, small, large) = if is_first {
            (0..at, before, behind)
        } else {
            (at..count, behind, before)
        };
        if !small.is_even || !large.is_even || self.has_separator_before(at) {
            return None;
        }
        // Two words that were read as one number.
        if self.gap(at) > WORD_GAP && small.height < SAME_SIZE * large.height {
            let is_raised = !is_first && small.rise_over(&large) >= RAISED;
            return Some(if is_raised && run.len() == 2 {
                Change::Cents(run)
            } else {
                Change::To(run)
            });
        }
        // Low ones in front are no cents, and they are common in fonts with old-style figures.
        if is_first || small.height > SMALL * large.height {
            return None;
        }
        self.change_behind(run, &small, &large)
    }

    /// Judges the smaller digits of `run` at the end of the number.
    fn change_behind(&self, run: Range<usize>, small: &Group, large: &Group) -> Option<Change> {
        let rise = small.rise_over(large);
        let is_raised = rise >= RAISED;
        let has_currency = self.has_currency();
        // A low digit behind a deep one looks raised in such a font: "750".
        let may_be_low = is_raised && !has_currency && small.height > VERY_SMALL * large.height;
        if may_be_low && run.len() != 2 || run.len() == 1 && !is_raised {
            return None;
        }
        if (is_raised || rise.abs() <= LEVEL) && self.is_slim(run.clone()) {
            Some(if run.len() == 2 {
                Change::Cents(run)
            } else {
                Change::To(run)
            })
        } else {
            (self.may_be_amount() && !self.has_cents()).then_some(Change::Unclear)
        }
    }

    /// Whether one of the last two digits is smaller and higher than one of its kind before them.
    fn has_smaller_kind(&self) -> bool {
        let (before, end) = self.digits.split_at(self.digits.len().saturating_sub(2));
        let kind = |digit: &Mark| digit.glyph.map(|glyph| kind(&self.glyphs[glyph].text));
        end.iter().any(|digit| {
            let mut same = before.iter().filter(|other| kind(other) == kind(digit));
            same.any(|other| digit.is_raised_behind(other))
        })
    }

    /// Whether the last two digits are smaller and higher than the one before them. "500" in a font with old-style figures
    /// looks so too.
    fn has_raised_end(&self) -> bool {
        let [.., before, tens, ones] = self.digits else {
            return false;
        };
        [tens, ones]
            .into_iter()
            .all(|digit| digit.is_raised_behind(before))
    }
}

/// In every font the digits of one kind have one height, also where the figures are old-style.
fn kind(digit: &str) -> u8 {
    match digit {
        "0" | "1" | "2" => 0,
        "6" | "8" => 1,
        _ => 2,
    }
}

/// Looks for small digits at one end of a number.
fn small_part(number: &Number) -> Change {
    let count = number.digits.len();
    // "99" above "EUR". Stacked marks in other places are the halves of broken digits.
    if number.digits[count - 1].is_stacked && !number.digits[count - 2].is_stacked {
        return Change::Unclear;
    }
    if let Some(change) = (1..count).find_map(|at| number.change(at)) {
        return change;
    }
    let is_complete = number.group(0..count).is_even || number.has_cents();
    if !is_complete
        && (number.has_currency()
            || number.may_be_amount() && (number.has_raised_end() || number.has_smaller_kind()))
    {
        Change::Unclear
    } else {
        Change::None
    }
}

/// Cuts the line around each run of small digits. A small part is as high above and below its digits as the line is
/// around the larger ones, in proportion.
fn parts(
    marks: &[Mark],
    small: &[Range<usize>],
    (width, height): (f32, f32),
    quad: &Quad,
) -> Vec<Quad> {
    // Where the part before a mark ends, and where the one that starts with it begins.
    let cut = |at: usize| {
        if at == 0 {
            return (0.0, 0.0);
        }
        let Some(behind) = marks.get(at) else {
            return (1.0, 1.0);
        };
        let before = &marks[at - 1];
        let gap = behind.left - before.right;
        let margin = (gap / 2.0).min(MARGIN * before.height().max(behind.height()));
        (
            (before.right + margin) / width,
            (behind.left - margin) / width,
        )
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
            parts.push(quad.slice(cut(end).1, cut(run.start).0));
        }
        let neighbour = if run.start > 0 {
            run.start - 1
        } else {
            run.end
        };
        let (top, bottom) = extent(&marks[run.clone()]);
        let (large_top, large_bottom) = extent(&marks[neighbour..=neighbour]);
        let scale = (bottom - top) / (large_bottom - large_top);
        let part = quad.slice(cut(run.start).1, cut(run.end).0);
        let from = (top - large_top * scale).max(0.0);
        let to = (bottom + (1.0 - large_bottom) * scale).min(1.0);
        parts.push(part.slice_across(from, to));
        end = run.end;
    }
    if end < marks.len() {
        parts.push(quad.slice(cut(end).1, 1.0));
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
        let Sizes::Several { parts, .. } = sizes(&[ONE, RAISED[0], RAISED[1]], paper) else {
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
        assert!(matches!(sizes(&printed, 250), Sizes::Several { parts, .. } if parts.len() == 3));
    }

    #[rstest]
    #[case::on_the_line(&[ONE, ("9", [46, 30, 14, 22]), ("9", [64, 30, 14, 22])], 2)]
    #[case::footnote(&[ONE, ("5", [46, 12, 24, 40]), ("3", [74, 12, 12, 20])], 2)]
    #[case::raised_beside_a_deep_digit(&[("5", [30, 12, 24, 40]), ("0", [58, 12, 14, 24]), ("0", [76, 12, 14, 24])], 2)]
    #[case::wide_after_a_digit_of_its_kind(&[("2", [30, 12, 30, 40]), ("2", [64, 12, 16, 22]), ("5", [84, 12, 14, 22])], 2)]
    #[case::very_small(&[ONE, ("9", [46, 12, 8, 13]), ("9", [58, 12, 8, 13])], 2)]
    #[case::quantity_and_price(&[("3", [30, 12, 26, 40]), ("4", [68, 24, 18, 28]), (".", [89, 46, 5, 5]), ("1", [97, 24, 10, 28]), ("0", [110, 24, 18, 28])], 2)]
    #[case::two_words_far_apart(&[ONE, ("9", [80, 30, 14, 22]), ("9", [98, 30, 14, 22])], 2)]
    #[case::two_amounts(&[ONE, RAISED[0], ("-", [90, 30, 4, 4]), ("1", [110, 12, 12, 40]), ("5", [126, 12, 14, 22])], 4)]
    fn several_sizes(#[case] printed: &[Printed], #[case] parts: usize) {
        assert!(
            matches!(sizes(printed, 250), Sizes::Several { parts: found, .. } if found.len() == parts)
        );
    }

    #[test]
    fn a_digit_that_was_not_read_counts() {
        let printed = [ONE, RAISED[0], ("", RAISED[1].1)];
        assert!(matches!(sizes(&printed, 250), Sizes::Several { parts, .. } if parts.len() == 2));
    }

    #[rstest]
    #[case::one_size(&[ONE, ("5", [46, 13, 24, 39])], true)]
    #[case::separator_between(&[ONE, (".", [46, 46, 6, 6]), ("9", [56, 30, 14, 22])], true)]
    #[case::letters(&[("T", [30, 12, 20, 40]), ("o", [54, 30, 14, 22]), ("1", [90, 12, 12, 40]), ("2", [106, 12, 24, 40])], true)]
    #[case::old_style_low_last(&[("7", [30, 20, 24, 40]), ("5", [58, 20, 24, 40]), ("0", [86, 20, 22, 28])], true)]
    #[case::old_style_low_first(&[("2", [30, 20, 22, 28]), ("4", [56, 20, 26, 40])], true)]
    #[case::old_style_hundreds(&[("5", [30, 20, 24, 40]), ("0", [58, 20, 26, 28]), ("0", [88, 20, 26, 28])], false)]
    #[case::two_words(&[ONE, (" ", [50, 30, 1, 1]), ("5", [62, 22, 18, 30]), ("9", [84, 22, 18, 30])], true)]
    #[case::old_style_amount(&[("$", [6, 12, 20, 40]), ONE, ("3", [46, 20, 24, 40]), (".", [72, 46, 6, 6]), ("5", [82, 20, 24, 40]), ("0", [110, 20, 26, 28])], true)]
    #[case::old_style_wide_point(&[("7", [30, 12, 24, 40]), (".", [60, 34, 6, 6]), ("1", [74, 12, 14, 28]), ("0", [92, 12, 26, 28])], true)]
    #[case::cents_that_touch(&[("$", [2, 12, 20, 40]), ("4", [30, 12, 26, 40]), (".", [60, 46, 6, 6]), ("9", [72, 14, 40, 30]), ("9", [104, 0, 0, 0])], true)]
    #[case::old_style_date(&[("2", [30, 24, 26, 28]), ("7", [60, 24, 24, 38])], true)]
    #[case::a_creased_digit(&[ONE, ("5", [46, 28, 24, 24]), ("2", [74, 12, 24, 40])], true)]
    #[case::a_creased_digit_behind_a_comma(&[ONE, (",", [46, 40, 6, 16]), ("5", [56, 18, 14, 24]), ("0", [74, 18, 22, 38])], true)]
    #[case::a_faint_last_digit(&[ONE, ("2", [46, 12, 24, 40]), ("5", [74, 28, 16, 24])], true)]
    #[case::ink_of_the_row_above(&[ONE, ("2", [46, 12, 24, 40]), ("5", [74, 0, 16, 24])], true)]
    #[case::hardly_smaller(&[ONE, ("9", [46, 13, 18, 33]), ("9", [68, 13, 18, 33])], false)]
    #[case::faint_and_raised(&[ONE, ("2", [46, 12, 9, 12]), ("5", [59, 13, 10, 17])], false)]
    #[case::uneven_amount(&[("$", [6, 12, 20, 40]), ONE, ("5", [46, 12, 24, 40]), ("2", [74, 24, 24, 28])], false)]
    #[case::digits_that_touch(&[("$", [6, 12, 20, 40]), ONE, ("5", [46, 12, 24, 40]), ("2", [60, 0, 0, 0])], false)]
    #[case::bare_wide_cents(&[("7", [30, 10, 21, 30]), ("1", [60, 10, 16, 23]), ("0", [81, 10, 17, 23])], false)]
    #[case::bare_old_style_cents(&[("3", [30, 8, 22, 33]), ("5", [56, 10, 15, 21]), ("0", [73, 12, 16, 16])], false)]
    #[case::bare_old_style_cents_behind_low_digits(&[("1", [30, 7, 16, 28]), ("2", [51, 8, 23, 28]), ("2", [79, 9, 15, 17]), ("5", [96, 9, 15, 23])], false)]
    #[case::old_style_cents_with_a_deep_digit(&[("1", [9, 7, 14, 27]), ("2", [26, 7, 23, 27]), ("2", [54, 7, 17, 21]), ("5", [73, 6, 17, 28])], false)]
    #[case::old_style_cents_with_a_low_digit(&[("1", [11, 7, 14, 26]), ("2", [30, 7, 22, 26]), ("0", [54, 7, 25, 26]), ("4", [81, 7, 19, 26]), ("0", [102, 7, 19, 20])], false)]
    #[case::old_style_with_two_kinds(&[("1", [9, 14, 14, 20]), ("2", [26, 14, 20, 20]), ("2", [50, 14, 20, 20]), ("5", [73, 14, 17, 29])], true)]
    #[case::currency_behind(&[("1", [30, 8, 11, 31]), ("2", [49, 7, 16, 23]), ("2", [71, 6, 12, 13]), ("5", [86, 6, 11, 18]), ("€", [107, 5, 22, 31])], false)]
    #[case::currency_of_the_next_amount(&[("2", [30, 12, 22, 28]), ("5", [56, 12, 24, 40]), ("$", [100, 6, 20, 40]), ("4", [124, 6, 20, 40])], true)]
    #[case::old_style_size(&[("5", [30, 20, 24, 40]), ("0", [58, 20, 26, 28]), ("0", [88, 20, 26, 28]), ("g", [128, 20, 20, 40])], true)]
    #[case::old_style_receipt_number(&[("0", [10, 14, 20, 20]), ("0", [32, 14, 20, 20]), ("4", [54, 14, 20, 29]), ("7", [76, 14, 20, 29]), ("1", [98, 14, 9, 20]), ("1", [110, 14, 9, 20])], true)]
    #[case::old_style_thousands(&[("3", [30, 14, 20, 29]), ("0", [54, 14, 20, 20]), ("0", [76, 14, 20, 20]), ("0", [98, 14, 20, 20])], true)]
    #[case::zeros_read_as_a_degree(&[("$", [2, 12, 20, 40]), ONE, ("2", [46, 12, 24, 40]), ("°", [74, 12, 24, 20])], false)]
    #[case::wide_ones(&[("$", [2, 12, 20, 40]), ("1", [30, 12, 28, 40]), ("1", [62, 12, 20, 28]), ("1", [86, 12, 20, 28])], false)]
    #[case::old_style_ones(&[("9", [30, 20, 24, 40]), ("1", [58, 20, 18, 28]), ("1", [80, 20, 18, 28])], false)]
    #[case::old_style_ones_behind_a_currency(&[("$", [2, 12, 20, 40]), ("9", [30, 20, 24, 40]), ("1", [58, 20, 18, 28]), ("1", [80, 20, 18, 28])], false)]
    #[case::old_style_zero(&[("9", [30, 12, 30, 40]), ("0", [64, 12, 24, 29])], true)]
    #[case::digits_grown_together(&[ONE, ("9", [46, 12, 34, 20]), ("9", [46, 12, 34, 20])], false)]
    #[case::something_below(&[ONE, RAISED[0], RAISED[1], ("", [50, 38, 24, 16])], false)]
    fn other_lines(#[case] printed: &[Printed], #[case] is_one: bool) {
        let expected = if is_one { Sizes::One } else { Sizes::Unclear };
        assert_eq!(sizes(printed, 250), expected);
    }

    /// The boxes of the last two digits overlap, as in a blurred picture, so they are one mark.
    #[rstest]
    #[case::small(28, false)]
    #[case::as_high(40, true)]
    fn digits_that_grew_together(#[case] height: u32, #[case] is_one: bool) {
        let printed = [
            ("3", [30, 12, 24, 40]),
            ("5", [58, 12, 26, height]),
            ("0", [82, 12, 26, height]),
        ];
        let found = sizes(&printed, 250);
        assert_eq!(found == Sizes::One, is_one, "{found:?}");
    }

    #[rstest]
    #[case::raised_cents(&[ONE, RAISED[0], RAISED[1]], true)]
    #[case::quantity_and_price(&[("3", [30, 12, 26, 40]), ("4", [68, 24, 18, 28]), (".", [89, 46, 5, 5]), ("1", [97, 24, 10, 28]), ("0", [110, 24, 18, 28])], false)]
    #[case::raised_cents_far_apart(&[ONE, ("9", [80, 12, 14, 22]), ("9", [98, 12, 14, 22])], true)]
    #[case::two_words_far_apart(&[ONE, ("9", [80, 30, 14, 22]), ("9", [98, 30, 14, 22])], false)]
    fn small_cents_are_told_from_a_smaller_number(
        #[case] printed: &[Printed],
        #[case] expected: bool,
    ) {
        let found = sizes(printed, 250);
        assert!(
            matches!(found, Sizes::Several { has_small_cents, .. } if has_small_cents == expected),
            "{found:?}"
        );
    }

    /// A smaller price one blank behind a quantity, which was read as one number.
    #[test]
    fn the_gap_between_two_words_is_kept() {
        let price = [("5", [66, 22, 18, 30]), ("9", [88, 22, 18, 30])];
        let Sizes::Several { parts, .. } = sizes(&[ONE, price[0], price[1]], 250) else {
            panic!("two words");
        };
        let gap = parts[1].0[0].0 - parts[0].0[1].0;
        assert!((gap - 16.0).abs() < 0.1, "{parts:?}");
    }
}

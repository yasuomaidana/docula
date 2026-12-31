//! Decides whether a character continues the word before it. Only the distance on the page counts, not the operators
//! that made it: some writers place every character on its own, some make the blanks between words by moving on.
//!
//! All distances are in parts of the font size, that of the smaller font if there are two.

use super::super::geometry::Matrix;

/// From this distance on a blank stands between two characters. Kerning stays below about 0.12, and the blank of a
/// narrow font is about 0.2 wide.
pub(super) const WORD_GAP: f32 = 0.18;
/// From this move on, forward or back, the next character is in another column.
const COLUMN_GAP: f32 = 1.0;
/// A blank that leaves less than this between its neighbours is not seen: spacing took its width away.
const MIN_BLANK: f32 = 0.05;
/// Digits that are nearer or further apart than this, but not as far as two numbers are, may be one number or two.
const NUMBER_GAPS: std::ops::Range<f32> = -0.15..0.1;
const NUMBERS_APART: f32 = 0.2;
/// The same character this near to the one before it, or a quarter of its width if that is less, is painted again to
/// look bold. Digits side by side start at least 0.2 apart, even if they are narrow and set tightly.
const SAME_PLACE: f32 = 0.08;
/// How much two gaps may differ and still look the same.
const SAME_GAP: f32 = 0.03;
/// Digits whose sizes have a ratio below this are of two sizes, as in a price with small cents.
const SAME_SIZE: f32 = 0.9;
/// How far two characters of a line may differ in height.
pub(super) const BASELINE: f32 = 0.1;
/// How far their directions may differ, as a slope.
const SLOPE: f32 = 0.05;

/// The last character of a run.
#[derive(Clone, Copy, Debug)]
pub(super) struct End {
    /// From parts of the font size, counted from the right end of the character on the baseline, to the page.
    pub ink: Matrix,
    /// The same, counted from where the next character stands if nothing moves it.
    pub pen: Matrix,
    /// The same, counted from the left end of the character.
    pub place: Matrix,
    pub width: f32,
    pub character: char,
    /// Whether `width` and all before it are what the font says.
    pub has_known_width: bool,
    /// The character spacing after it may be a blank.
    pub is_in_spaced_pair: bool,
    /// The gap before the character, if it stands apart from a digit before it.
    pub gap: Option<f32>,
}

impl End {
    /// Whether what stands at `place` follows without a gap.
    pub fn is_next_to(&self, place: Matrix) -> bool {
        distance(self.pen, place).is_some_and(|gap| gap.abs() < WORD_GAP)
    }

    /// Whether `start` is this character painted again.
    pub fn is_repeated_by(&self, start: &Start) -> bool {
        let limit = SAME_PLACE.min(self.width / 4.0);
        self.character == start.character
            && self.has_known_width
            && distance(self.place, start.place).is_some_and(|move_by| move_by.abs() < limit)
    }
}

/// The character that comes next.
#[derive(Clone, Copy, Debug)]
pub(super) struct Start {
    /// From parts of the font size, counted from the left end of the character on the baseline, to the page.
    pub place: Matrix,
    pub character: char,
    /// Whether an operator placed it, and not the text before it.
    pub is_placed: bool,
    pub follows_blank: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Joint {
    /// The next character of the same word.
    Joined,
    /// A blank stands between them.
    Blank,
    /// Another column, line or place.
    Apart,
}

/// What stands between two characters.
#[derive(Clone, Copy, Debug)]
pub(super) struct Spacing {
    pub joint: Joint,
    /// They are digits, and it is not certain whether they belong to one number.
    pub is_doubtful: bool,
    /// The gap, if it stands in for a blank between two digits.
    pub gap: Option<f32>,
}

impl Spacing {
    const APART: Self = Self {
        joint: Joint::Apart,
        is_doubtful: false,
        gap: None,
    };

    pub fn between(end: &End, start: &Start) -> Self {
        if !start.is_placed && start.place.inverse().is_none() {
            // Text without a size, which nobody sees: there are no distances.
            return Self {
                joint: Joint::Joined,
                ..Self::APART
            };
        }
        let (Some(gap), Some(distance)) = (
            distance(end.pen, start.place),
            distance(end.ink, start.place),
        ) else {
            return Self::APART;
        };
        let are_digits = are_of_a_number(end.character, start.character);
        if start.is_placed && !end.has_known_width {
            return Self {
                is_doubtful: are_digits && gap.abs() < COLUMN_GAP,
                ..Self::APART
            };
        }
        if gap.abs() >= COLUMN_GAP || distance < -end.width / 2.0 {
            // Digits on top of each other: one may replace the other, or they are set very tightly.
            let is_on_top = (-1.5 * end.width..-0.5 * end.width).contains(&distance);
            return Self {
                is_doubtful: are_digits && is_on_top,
                ..Self::APART
            };
        }
        if are_in_two_sizes(end, start) && !start.follows_blank {
            // "1" with a small "99" is not 199. The layout step sees what is around them and decides.
            return Self::APART;
        }
        let made_gap = (are_digits && !start.follows_blank && gap >= WORD_GAP).then_some(gap);
        let is_doubtful = is_unclear(start.follows_blank, gap, distance)
            || end.is_in_spaced_pair
            || is_spaced_out(end, start, made_gap);
        Self {
            joint: joint(start, gap, distance),
            is_doubtful: are_digits && is_doubtful,
            gap: made_gap,
        }
    }
}

/// The move from `end` to `start` that no character made. `None` if they are not on one line, a blank is written there, or
/// they are digits in two sizes, which the layout step judges.
pub(super) fn made_gap(end: &End, start: &Start) -> Option<f32> {
    let is_judged_here = !start.follows_blank && !are_in_two_sizes(end, start);
    distance(end.pen, start.place).filter(|_| is_judged_here)
}

/// `gap` is the move that no character made, `distance` all that is between the two characters.
fn joint(start: &Start, gap: f32, distance: f32) -> Joint {
    if start.is_placed && gap >= WORD_GAP {
        Joint::Apart
    } else if start.follows_blank {
        let is_seen = distance >= MIN_BLANK;
        if is_seen { Joint::Blank } else { Joint::Joined }
    } else if gap >= WORD_GAP {
        Joint::Blank
    } else {
        Joint::Joined
    }
}

/// Whether digits with this space between them can be of one number or of two.
fn is_unclear(has_blank: bool, gap: f32, distance: f32) -> bool {
    if has_blank {
        (MIN_BLANK..NUMBER_GAPS.end).contains(&distance)
    } else {
        gap < NUMBERS_APART && !NUMBER_GAPS.contains(&gap)
    }
}

/// Whether the digits of a number may stand apart like the letters of a headline: "7 2 . 5 0". `gap` is the one
/// before the next character.
fn is_spaced_out(end: &End, start: &Start, gap: Option<f32>) -> bool {
    let Some(gap_before) = end.gap else {
        return false;
    };
    let is_decimal = matches!(end.character, '.' | ',') && start.character.is_ascii_digit();
    is_decimal || gap.is_some_and(|gap| (gap - gap_before).abs() < SAME_GAP)
}

/// How far `start` is to the right of `end`, `None` if they are not on one line.
fn distance(end: Matrix, start: Matrix) -> Option<f32> {
    // The end as seen from the start. `a` and `d` are the size of its font in parts of the other.
    let Matrix([a, b, c, d, x, y]) = end.then(start.inverse()?);
    let is_same_direction = a > 0.0 && d > 0.0 && b.abs() < SLOPE * a && c.abs() < SLOPE * d;
    let is_same_line = is_same_direction && y.abs() < BASELINE * d.min(1.0);
    is_same_line.then(|| -x / a.min(1.0))
}

/// Whether both are digits, and one is clearly smaller.
fn are_in_two_sizes(end: &End, start: &Start) -> bool {
    let Some(inverse) = start.place.inverse() else {
        return false;
    };
    let Matrix([.., ratio, _, _]) = end.ink.then(inverse);
    let is_one_size = (SAME_SIZE..=1.0 / SAME_SIZE).contains(&ratio);
    end.character.is_ascii_digit() && start.character.is_ascii_digit() && !is_one_size
}

/// Whether two characters can stand side by side in a number.
fn are_of_a_number(a: char, b: char) -> bool {
    let is_part = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',');
    is_part(a) && is_part(b) && (a.is_ascii_digit() || b.is_ascii_digit())
}

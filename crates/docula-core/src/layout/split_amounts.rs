//! Amounts whose digits are printed in two sizes or at two heights, such as "1" with a small raised "99".
//!
//! Each part comes as a span of its own. With a blank between them they would be two numbers, and without one a
//! hundred times the amount.

use super::amount_text::{
    ends_in_price, is_digits, is_separator, may_follow_amount, printed_cents, split_first_number,
    split_last_number, whole_number, without_currency_before, without_currency_behind,
};
use super::sideways::{find_sideways, length};
use crate::geometry::{BoundingBox, SpatialSpan};
use std::collections::HashSet;

/// Digits further apart than this, in parts of the smaller font size, belong to two numbers. A blank is 0.28 wide.
const NEAR: f32 = 0.7;
/// Up to this distance they touch.
const TOUCHING: f32 = 0.3;
/// How far boxes may overlap, in parts of the font size. An OCR engine puts a margin around the text.
const OVERLAP: f32 = 0.5;
/// Digits whose heights have a ratio above this are of one size.
const SAME_SIZE: f32 = 0.9;
/// Cents on the line of the amount, without a separator, are not larger than this.
const SMALL: f32 = 0.8;
/// Baselines further apart than this, in parts of the smaller height, are two.
const SAME_BASELINE: f32 = 0.08;
/// The part of a box that is below the baseline.
const DESCENT: f32 = 1.0 / 6.0;
/// With more words before it, a number stands in a sentence, and small digits behind it are rather a footnote.
const MAX_LABEL_WORDS: usize = 3;
/// So many printed prices above or below show that a number stands in a price column.
const MIN_PRICES: usize = 2;

/// A span, and the places of the spans it was made of in the list it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct JoinedSpan {
    pub span: SpatialSpan,
    pub sources: Vec<usize>,
}

/// Joins the parts of amounts that are printed in two sizes or at two heights: "$1" and a raised "99" become "$1.99".
///
/// Digits in two sizes that touch or nearly touch are either joined or, when it is not certain that they are one
/// amount, both get confidence 0, so that a person looks at them. They are one amount when
///
/// - the decimal separator is printed ("12" and a small ".50"), or
/// - the second part has two digits, the first is a whole number, and there is a currency beside them, or at least two
///   prices with printed cents end at the same place in other rows.
///
/// They are marked when more digits, a fraction or a word follow, or when more than three words stand before the number in
/// its span: small digits there can be a footnote. A footnote of two digits behind a whole amount in a table ("$25" with a
/// raised "12") cannot be told from cents.
///
/// The spans keep their order. Doing this twice gives the same as doing it once.
#[must_use]
pub fn join_split_amounts(spans: Vec<SpatialSpan>) -> Vec<JoinedSpan> {
    let Findings { joins, doubts } = Print::of(&spans).judge();
    let seconds: HashSet<usize> = joins.iter().map(|join| join.second).collect();
    let mut joined: Vec<JoinedSpan> = Vec::with_capacity(spans.len());
    let mut joins = joins.into_iter().peekable();
    let mut parts: Vec<Option<SpatialSpan>> = spans.into_iter().map(Some).collect();
    for first in 0..parts.len() {
        if seconds.contains(&first) {
            continue;
        }
        let Some(mut span) = parts[first].take() else {
            continue;
        };
        let mut sources = vec![first];
        if doubts.contains(&first) {
            span.confidence = 0.0;
        }
        if let Some(join) = joins.next_if(|join| join.first == first)
            && let Some(second) = parts[join.second].take()
        {
            span = join.apply(&span, &second);
            sources.push(join.second);
        }
        joined.push(JoinedSpan { span, sources });
    }
    joined
}

/// Two spans that are one amount.
struct Join {
    first: usize,
    second: usize,
    /// The decimal separator, if it is not printed.
    separator: Option<char>,
}

impl Join {
    fn apply(&self, first: &SpatialSpan, second: &SpatialSpan) -> SpatialSpan {
        let mut text = first.text.trim_end().to_string();
        text.extend(self.separator);
        text += second.text.trim_start();
        SpatialSpan {
            text,
            bbox: first.bbox.union(&second.bbox),
            page_index: first.page_index,
            confidence: first.known_confidence().min(second.known_confidence()),
        }
    }
}

/// What was found on a page.
#[derive(Default)]
struct Findings {
    /// In the order of the first spans.
    joins: Vec<Join>,
    doubts: HashSet<usize>,
}

/// The place of a span on its page.
#[derive(Clone, Copy)]
struct Place {
    page: usize,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    /// About the font size, in parts of the width of the page.
    em: f32,
}

impl Place {
    fn of(span: &SpatialSpan) -> Self {
        let BoundingBox {
            top_left,
            bottom_right,
        } = span.bbox;
        Self {
            page: span.page_index,
            left: top_left.x,
            right: bottom_right.x,
            top: top_left.y,
            bottom: bottom_right.y,
            em: span.bbox.width() / length(&span.text).max(f32::EPSILON),
        }
    }

    fn height(&self) -> f32 {
        self.bottom - self.top
    }

    fn middle(&self) -> f32 {
        (self.top + self.bottom) / 2.0
    }

    /// Whether the middle of one is within the height of the other.
    fn is_beside(&self, other: &Self) -> bool {
        let holds = |a: &Self, b: &Self| (a.top..=a.bottom).contains(&b.middle());
        holds(self, other) || holds(other, self)
    }

    fn has_baseline_of(&self, other: &Self) -> bool {
        let baseline = |place: &Self| place.bottom - DESCENT * place.height();
        let limit = SAME_BASELINE * self.height().min(other.height());
        (baseline(self) - baseline(other)).abs() <= limit
    }

    /// The gap to a place on the right, in parts of the smaller font size.
    fn gap_to(&self, next: &Self) -> f32 {
        (next.left - self.right) / self.em.min(next.em)
    }
}

/// What the neighbours of a possible amount say.
struct Surroundings {
    has_currency: bool,
    /// Something is there that does not follow an amount.
    goes_on: bool,
}

/// The spans of a document with their places.
struct Print<'a> {
    spans: &'a [SpatialSpan],
    places: Vec<Place>,
    /// The upright spans by page and left edge.
    by_left: Vec<usize>,
    /// The spans that end in an amount with printed cents, by page and right edge.
    prices: Vec<usize>,
    /// The decimal separator for amounts that show none.
    separator: char,
}

impl<'a> Print<'a> {
    fn of(spans: &'a [SpatialSpan]) -> Self {
        let places: Vec<Place> = spans.iter().map(Place::of).collect();
        let sideways = find_sideways(spans);
        let sorted_by = |edge: fn(&Place) -> f32, mut order: Vec<usize>| {
            let key = |i: &usize| (places[*i].page, edge(&places[*i]));
            order.sort_by(|a, b| {
                let (a, b) = (key(a), key(b));
                a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
            });
            order
        };
        let cents = |i: usize| {
            let text = spans[i].text.trim_end();
            let number = without_currency_behind(text).unwrap_or(text);
            printed_cents(split_last_number(number).1)
        };
        let is_upright = |i: &usize| !sideways[*i];
        let upright: Vec<usize> = (0..spans.len()).filter(is_upright).collect();
        let prices: Vec<usize> = upright
            .iter()
            .copied()
            .filter(|i| cents(*i).is_some())
            .collect();
        let has_only_commas = !prices.is_empty() && prices.iter().all(|i| cents(*i) == Some(','));
        Self {
            by_left: sorted_by(|place| place.left, upright),
            prices: sorted_by(|place| place.right, prices),
            separator: if has_only_commas { ',' } else { '.' },
            spans,
            places,
        }
    }

    /// The spans of `order` on the page whose `edge` lies between the two values.
    fn between(
        &self,
        order: &'a [usize],
        edge: fn(&Place) -> f32,
        page: usize,
        (from, to): (f32, f32),
    ) -> impl Iterator<Item = usize> {
        let is_before = |i: &usize| {
            let place = &self.places[*i];
            place.page < page || place.page == page && edge(place) < from
        };
        let start = order.partition_point(is_before);
        order[start..].iter().copied().take_while(move |i| {
            let place = &self.places[*i];
            place.page == page && edge(place) <= to
        })
    }

    /// The spans beside `row` that start between two places.
    fn starting_between(&'a self, row: &'a Place, span: (f32, f32)) -> impl Iterator<Item = usize> {
        self.between(&self.by_left, |place| place.left, row.page, span)
            .filter(|i| self.places[*i].is_beside(row))
    }

    fn judge(&self) -> Findings {
        let mut findings = Findings::default();
        for first in self.by_left.iter().copied() {
            let text = self.spans[first].text.trim_end();
            if !split_last_number(text).1.contains(is_digit) && !ends_in_price(text) {
                continue;
            }
            let seconds: Vec<usize> = self.digits_behind(first).collect();
            match *seconds {
                [] => {}
                [second] => match self.verdict(first, second) {
                    Verdict::Other => {}
                    Verdict::Doubt => findings.doubts.extend([first, second]),
                    Verdict::Amount(separator) => findings.joins.push(Join {
                        first,
                        second,
                        separator,
                    }),
                },
                // One above the other, as in a fraction.
                _ => {
                    findings.doubts.insert(first);
                    findings.doubts.extend(seconds);
                }
            }
        }
        findings.settle();
        findings
    }

    /// The spans that go on with digits directly behind a span, in another size or at another height.
    fn digits_behind(&'a self, first: usize) -> impl Iterator<Item = usize> {
        let place = &self.places[first];
        let reach = (
            place.right - OVERLAP * place.em,
            place.right + NEAR * place.em,
        );
        self.starting_between(place, reach).filter(move |second| {
            let next = &self.places[*second];
            let ratio = next.height() / place.height();
            let is_other_size = !(SAME_SIZE..=1.0 / SAME_SIZE).contains(&ratio);
            *second != first
                && split_first_number(&self.spans[*second].text)
                    .0
                    .contains(is_digit)
                && place.gap_to(next) <= NEAR
                && (is_other_size || !place.has_baseline_of(next))
        })
    }

    fn verdict(&self, first: usize, second: usize) -> Verdict {
        let (place, next) = (&self.places[first], &self.places[second]);
        let (before, whole) = split_last_number(&self.spans[first].text);
        let (cents, _) = split_first_number(&self.spans[second].text);
        let is_cents = is_digits(cents) && cents.len() == 2;
        let is_note = is_digits(cents) && !is_cents;
        if is_note && !whole.is_empty() && is_code(before) {
            return Verdict::Other;
        }
        let around = self.surroundings(first, second);
        let ratio = next.height() / place.height();
        if around.goes_on || place.gap_to(next) > TOUCHING || ratio > 1.0 / SAME_SIZE {
            return Verdict::Doubt;
        }
        let is_level = place.has_baseline_of(next);
        let has_separator = printed_cents(&format!("{whole}{cents}")).is_some();
        if has_separator && (cents.starts_with(is_separator) || is_level) {
            return Verdict::Amount(None);
        }
        let is_small = ratio <= SMALL || ratio < SAME_SIZE && !is_level;
        if !is_small || !is_cents || !self.is_price(first, second, &around) {
            return Verdict::Doubt;
        }
        if has_separator {
            return Verdict::Amount(None);
        }
        self.missing_separator(whole)
            .map_or(Verdict::Doubt, |separator| Verdict::Amount(Some(separator)))
    }

    /// The decimal separator to put behind a whole number: not the one between its thousands.
    fn missing_separator(&self, whole: &str) -> Option<char> {
        whole_number(whole).map(|thousands| match thousands {
            Some('.') => ',',
            Some(',') => '.',
            _ => self.separator,
        })
    }

    /// Whether a currency or a price column shows that a number is money, and no sentence or code goes before it.
    fn is_price(&self, first: usize, second: usize, around: &Surroundings) -> bool {
        let (before, whole) = split_last_number(&self.spans[first].text);
        let (_, behind) = split_first_number(&self.spans[second].text);
        let currency = without_currency_behind(before.trim_end_matches('-').trim_end());
        let is_money = currency.is_some()
            || around.has_currency
            || without_currency_before(behind.trim_start()).is_some()
            || whole != "10" && self.is_in_price_column(&self.places[first], &self.places[second]);
        let label = currency.unwrap_or(before);
        is_money
            && label.split_whitespace().count() <= MAX_LABEL_WORDS
            && (currency.is_some() || !is_code(label) && !label.trim_end().ends_with(is_digit))
    }

    /// Looks for a currency, and for text that goes on, around a number and the digits behind it.
    fn surroundings(&self, first: usize, second: usize) -> Surroundings {
        let (place, next) = (&self.places[first], &self.places[second]);
        let text = |i: usize| self.spans[i].text.trim();
        let mut around = Surroundings {
            // The longest currency has four characters.
            has_currency: split_last_number(text(first)).0.is_empty()
                && self
                    .starting_between(place, (place.left - 4.0 * place.em, place.left))
                    .filter(|i| *i != first)
                    .any(|i| {
                        let gap = place.left - self.places[i].right;
                        gap.abs() <= OVERLAP * place.em
                            && without_currency_behind(text(i)).is_some()
                    }),
            goes_on: !may_follow_amount(split_first_number(text(second)).1),
        };
        let reach = (
            place.right - OVERLAP * place.em,
            next.right + NEAR * place.em,
        );
        for i in self.starting_between(place, reach) {
            if i == first || i == second {
                continue;
            }
            let is_behind = self.places[i].left >= next.right - TOUCHING * next.em;
            around.has_currency |= without_currency_before(text(i)).is_some();
            around.goes_on |= if is_behind {
                !may_follow_amount(text(i))
            } else {
                // Above or below the small digits.
                text(i).starts_with(|c: char| c == '/' || is_digit(c))
            };
        }
        around
    }

    /// Whether prices in other rows end where `cents` end.
    fn is_in_price_column(&self, whole: &Place, cents: &Place) -> bool {
        let reach = OVERLAP * cents.em;
        let edge = (cents.right - reach, cents.right + reach);
        self.between(&self.prices, |place| place.right, whole.page, edge)
            .filter(|i| !self.places[*i].is_beside(whole))
            .nth(MIN_PRICES - 1)
            .is_some()
    }
}

enum Verdict {
    /// The parts are one amount, and this separator is missing between them.
    Amount(Option<char>),
    Doubt,
    /// Nobody takes them for an amount.
    Other,
}

impl Findings {
    /// A span is a part of one amount only, and not of a doubtful one.
    fn settle(&mut self) {
        let mut seen = HashSet::new();
        let parts = self.joins.iter().flat_map(|join| [join.first, join.second]);
        let repeated: Vec<usize> = parts.filter(|part| !seen.insert(*part)).collect();
        self.doubts.extend(repeated);
        // Each doubt can reach the next part of a chain.
        let mut count = usize::MAX;
        while self.joins.len() < count {
            count = self.joins.len();
            self.joins.retain(|Join { first, second, .. }| {
                let is_doubtful = self.doubts.contains(first) || self.doubts.contains(second);
                if is_doubtful {
                    self.doubts.extend([*first, *second]);
                }
                !is_doubtful
            });
        }
        self.joins.sort_by_key(|join| join.first);
    }
}

const fn is_digit(c: char) -> bool {
    c.is_ascii_digit()
}

/// Whether a number behind this text belongs to a word, a date or the like: "A4", "2025-12-24", "12/24".
fn is_code(before: &str) -> bool {
    let mut characters = before.chars().rev();
    match (characters.next(), characters.next()) {
        (Some('-' | ':'), Some(c)) => c.is_alphanumeric(),
        (Some(c), _) => {
            (c.is_alphabetic() || matches!(c, '/' | '#' | '_')) && !ends_in_currency(before)
        }
        (None, _) => false,
    }
}

fn ends_in_currency(text: &str) -> bool {
    without_currency_behind(text).is_some()
}

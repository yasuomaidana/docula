//! Amounts whose digits are printed in two sizes or at two heights, such as "1" with a small raised "99".
//!
//! Each part comes as a span of its own. With a blank between them they would be two numbers, and without one a
//! hundred times the amount.

use super::amount_text::{
    ends_in_price, is_digits, is_separator, is_whole_amount, may_follow_amount, printed_cents,
    split_currency, split_first_number, split_last_number, whole_number, without_currency_behind,
};
use super::sideways::{find_sideways, length};
use crate::geometry::{BoundingBox, SpatialSpan};
use std::collections::HashSet;

/// Digits further apart than this, in parts of the smaller font size, belong to two numbers. A blank is 0.28 wide.
const NEAR: f32 = 0.7;
/// Up to this distance they touch. Further apart there is a blank between them, also a narrow one.
const TOUCHING: f32 = 0.18;
/// How far boxes may overlap, in parts of the font size. An OCR engine puts a margin around the text.
const OVERLAP: f32 = 0.5;
/// Digits whose heights have a ratio above this are of one size.
const SAME_SIZE: f32 = 0.9;
/// Cents on the line of the amount, without a separator, are not larger than this.
const SMALL: f32 = 0.8;
/// Baselines further apart than this, in parts of the smaller height, are two.
const SAME_BASELINE: f32 = 0.08;
/// Digits behind a blank are raised if their baseline is this much higher, in parts of the height of the others. On a
/// page that leans a little, the next word is a little higher too.
const RAISED: f32 = 0.2;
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
/// Digits in two sizes that touch are either joined or, when it is not certain that they are one amount, both get
/// confidence 0, so that a person looks at them. They are one amount when
///
/// - the decimal separator is printed where they meet ("12" and a small ".50"), or
/// - the second part has two digits, the first is a whole number, and there is a currency before them, a currency behind
///   raised digits, or at least two prices with printed cents end at the same place in other rows.
///
/// They are marked when more digits, a fraction or a word follow, when more than three words stand before the number in
/// its span, or when another whole amount ends where the first part ends: small digits there can be a footnote. A footnote
/// of two digits behind a single whole amount ("$25" with a raised "12") cannot be told from cents.
///
/// Digits with a blank between them are never joined. They are marked if the second ones look like cents, and are two
/// numbers otherwise: a quantity and a smaller price, or a date and a time.
///
/// The spans keep their order. Give this function the spans as they were read: the box of a joined amount says less, so a
/// second run can mark more.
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

    fn has_size_of(&self, other: &Self) -> bool {
        (SAME_SIZE..=1.0 / SAME_SIZE).contains(&(other.height() / self.height()))
    }

    fn has_baseline_of(&self, other: &Self) -> bool {
        let limit = SAME_BASELINE * self.height().min(other.height());
        (self.baseline() - other.baseline()).abs() <= limit
    }

    fn baseline(&self) -> f32 {
        self.bottom - DESCENT * self.height()
    }

    /// Whether digits behind a blank are as small or as high as cents.
    fn has_small(&self, other: &Self) -> bool {
        let rise = (self.baseline() - other.baseline()) / self.height();
        other.height() <= SMALL * self.height() || rise >= RAISED
    }

    /// The gap to a place on the right, in parts of the smaller font size.
    fn gap_to(&self, next: &Self) -> f32 {
        (next.left - self.right) / self.em.min(next.em)
    }
}

/// What the neighbours of a possible amount say.
struct Surroundings {
    /// A currency stands before the number.
    has_currency: bool,
    /// What stands directly behind the small digits starts with this currency.
    currency_behind: Option<&'static str>,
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
    /// The spans that end in a whole number, by page and right edge.
    wholes: Vec<usize>,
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
        let is_whole = |i: &usize| {
            let (before, number) = split_last_number(&spans[*i].text);
            whole_number(number).is_some() && !is_code(before)
        };
        let wholes: Vec<usize> = upright.iter().copied().filter(is_whole).collect();
        let has_only_commas = !prices.is_empty() && prices.iter().all(|i| cents(*i) == Some(','));
        Self {
            by_left: sorted_by(|place| place.left, upright),
            prices: sorted_by(|place| place.right, prices),
            wholes: sorted_by(|place| place.right, wholes),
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
            let is_other_size = !place.has_size_of(next);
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
        if place.gap_to(next) > TOUCHING {
            return self.behind_a_blank(first, second, is_cents && !around.goes_on);
        }
        if around.goes_on || ratio > 1.0 / SAME_SIZE || is_whole_amount(cents) {
            return Verdict::Doubt;
        }
        let has_separator = printed_cents(&format!("{whole}{cents}")).is_some();
        let is_printed =
            has_separator && (cents.starts_with(is_separator) || place.has_baseline_of(next));
        let is_amount = is_printed || is_cents && self.has_evidence(first, second, &around);
        match (is_amount, has_separator) {
            (false, _) => Verdict::Doubt,
            (true, true) => Verdict::Amount(None),
            (true, false) => self.with_separator(first, &around),
        }
    }

    /// Judges digits with a blank before them, by whether two digits stand there alone.
    fn behind_a_blank(&self, first: usize, second: usize, has_two: bool) -> Verdict {
        let (before, whole) = split_last_number(&self.spans[first].text);
        let may_be_cents = has_two && whole_number(whole).is_some() && !is_code(before);
        if may_be_cents && self.places[first].has_small(&self.places[second]) {
            Verdict::Doubt
        } else {
            Verdict::Other
        }
    }

    /// Whether small digits that touch a number are its cents, by what else is printed.
    fn has_evidence(&self, first: usize, second: usize, around: &Surroundings) -> bool {
        let (place, next) = (&self.places[first], &self.places[second]);
        let (before, whole) = split_last_number(&self.spans[first].text);
        let ratio = next.height() / place.height();
        let is_level = place.has_baseline_of(next);
        let is_small = ratio <= SMALL || ratio < SAME_SIZE && !is_level;
        let is_amount = around.has_currency
            || around.currency_behind.is_some() && !is_level
            || whole != "10" && self.is_in_price_column(place, next);
        is_small && is_amount && is_label_of_price(before)
    }

    /// Judges cents without a printed separator.
    fn with_separator(&self, first: usize, around: &Surroundings) -> Verdict {
        let whole = split_last_number(&self.spans[first].text).1;
        if self.is_in_whole_column(first) {
            return Verdict::Doubt;
        }
        self.missing_separator(whole, around)
            .map_or(Verdict::Doubt, |separator| Verdict::Amount(Some(separator)))
    }

    /// The decimal separator to put behind a whole number: not the one between its thousands.
    fn missing_separator(&self, whole: &str, around: &Surroundings) -> Option<char> {
        whole_number(whole).map(|thousands| match thousands {
            Some('.') => ',',
            Some(',') => '.',
            // "1,99 €" is written so where the currency stands behind.
            _ if self.prices.is_empty() && around.currency_behind == Some("€") => ',',
            _ => self.separator,
        })
    }

    /// Looks for a currency, and for text that goes on, around a number and the digits behind it.
    fn surroundings(&self, first: usize, second: usize) -> Surroundings {
        let (place, next) = (&self.places[first], &self.places[second]);
        let text = |i: usize| self.spans[i].text.trim();
        let before = split_last_number(text(first)).0;
        let behind = split_first_number(text(second)).1;
        let mut around = Surroundings {
            // The longest currency has four characters.
            has_currency: currency_before(before).is_some()
                || before.is_empty()
                    && self
                        .starting_between(place, (place.left - 4.0 * place.em, place.left))
                        .filter(|i| *i != first)
                        .any(|i| {
                            let gap = place.left - self.places[i].right;
                            gap.abs() <= OVERLAP * place.em
                                && without_currency_behind(text(i)).is_some()
                        }),
            currency_behind: currency_at_start(behind),
            goes_on: !may_follow_amount(behind),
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
            if behind.trim().is_empty() {
                around.currency_behind = around.currency_behind.or(currency_at_start(text(i)));
            }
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

    /// Whether a whole amount of this size without small digits ends in another row where this one ends.
    fn is_in_whole_column(&self, whole: usize) -> bool {
        let place = &self.places[whole];
        let reach = TOUCHING * place.em;
        let edge = (place.right - reach, place.right + reach);
        self.between(&self.wholes, |place| place.right, place.page, edge)
            .filter(|i| !self.places[*i].is_beside(place) && place.has_size_of(&self.places[*i]))
            .any(|i| self.digits_behind(i).next().is_none())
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

/// The text before a currency with which it ends, and maybe a minus.
fn currency_before(text: &str) -> Option<&str> {
    without_currency_behind(text.trim_end_matches('-').trim_end())
}

fn currency_at_start(text: &str) -> Option<&'static str> {
    split_currency(text).map(|(sign, _)| sign)
}

/// Whether a text before a number can stand before a price: no sentence, no code and no other number.
fn is_label_of_price(before: &str) -> bool {
    let currency = currency_before(before);
    let label = currency.unwrap_or(before);
    label.split_whitespace().count() <= MAX_LABEL_WORDS
        && (currency.is_some() || !is_code(label) && !label.trim_end().ends_with(is_digit))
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

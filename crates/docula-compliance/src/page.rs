//! Card numbers that are cut into several spans: side by side, in the boxes of a form, or in rows below each other.

use crate::article::{is_amount, is_price, names_a_card};
use crate::finder::{Found, find, overlaps};
use docula_core::SpatialSpan;
use std::ops::Range;

/// Spans whose text is read in one go.
struct Joined {
    text: String,
    parts: Vec<Part>,
}

struct Part {
    range: Range<usize>,
    span: usize,
    row: usize,
}

/// For each span whether a card number, or a part of one, stands in it: `Some(true)` for a sure one, `Some(false)` for
/// one that may be another number.
///
/// Numbers on one row are judged like the text of one line, but they are often columns of a table. So no other digits
/// may stand beside them when they fail the check of card numbers, and unusual groups have to fill two spans. The name
/// of a card before them is enough instead. Numbers below each other are often the codes of a table,
/// so they have to pass the check of card numbers, no other digits may stand directly above or below, and the rows may
/// not all have a price. A name of a card on them or on the row above is enough instead of the last two.
pub(crate) fn split_cards(page: &[SpatialSpan]) -> Vec<Option<bool>> {
    let mut cards = vec![None; page.len()];
    let rows = rows(page);
    let mut has_price = Vec::new();
    let mut row_of = vec![0; page.len()];
    for (at, row) in rows.iter().enumerate() {
        row.iter().for_each(|&span| row_of[span] = at);
        has_price.push(row.iter().any(|&span| holds_price(&page[span].text)));
        let joined = Joined::new(page, row, &row_of);
        for number in find(&joined.text) {
            let parts = joined.parts_of(&number);
            let is_card = if number.is_usual {
                number.passes || number.is_whole
            } else {
                parts.len() == 2 && number.is_whole
            };
            if is_card || parts.len() == 1 || joined.is_card_named_at(parts) {
                mark(&mut cards, parts, number.is_sure);
            }
        }
    }
    let blocks = rows.chunk_by(|above, below| is_next_row(&page[above[0]], &page[below[0]]));
    let blocks = blocks.map(<[Vec<usize>]>::concat);
    for spans in blocks.chain(columns(page)) {
        let joined = Joined::new(page, &spans, &row_of);
        for number in find(&joined.text) {
            let parts = joined.parts_of(&number);
            let is_named = joined.is_card_named_at(parts);
            let is_table = parts.iter().all(|part| has_price[part.row]);
            let is_in_one_row = parts.iter().all(|part| part.row == parts[0].row);
            if !is_in_one_row && (is_named || number.passes && number.is_whole && !is_table) {
                mark(&mut cards, parts, is_named && number.is_sure);
            }
        }
    }
    cards
}

fn mark(cards: &mut [Option<bool>], parts: &[Part], is_sure: bool) {
    for part in parts {
        let card = &mut cards[part.span];
        *card = Some(is_sure || *card == Some(true));
    }
}

fn holds_price(text: &str) -> bool {
    let mut words = text.split_whitespace();
    words.any(|word| is_price(word) || is_amount(word))
}

impl Joined {
    fn new(page: &[SpatialSpan], spans: &[usize], row_of: &[usize]) -> Self {
        let mut joined = Self {
            text: String::new(),
            parts: Vec::new(),
        };
        for &span in spans {
            let start = joined.text.len();
            joined.text += &page[span].text;
            joined.parts.push(Part {
                range: start..joined.text.len(),
                span,
                row: row_of[span],
            });
            joined.text.push(' ');
        }
        joined
    }

    /// The parts that hold digits of this number.
    fn parts_of(&self, number: &Found) -> &[Part] {
        let is_part = |part: &Part| overlaps(&part.range, &number.range);
        let first = self.parts.iter().position(is_part).unwrap_or(0);
        let last = self.parts.iter().rposition(is_part).unwrap_or(first);
        &self.parts[first..=last]
    }

    /// Whether the name of a card stands in these parts, or on the row above the first of them.
    fn is_card_named_at(&self, parts: &[Part]) -> bool {
        let (first, last) = (&parts[0], &parts[parts.len() - 1]);
        let before = self
            .parts
            .iter()
            .filter(|part| part.range.start <= first.range.start && part.row + 1 >= first.row);
        let start = before.map(|part| part.range.start).min();
        names_a_card(&self.text[start.unwrap_or(first.range.start)..last.range.end])
    }
}

fn middle(span: &SpatialSpan) -> f32 {
    f32::midpoint(span.bbox.top_left.y, span.bbox.bottom_right.y)
}

/// Whether `other` stands on the row of `span`.
fn is_same_row(other: &SpatialSpan, span: &SpatialSpan) -> bool {
    other.page_index == span.page_index
        && (middle(span) - middle(other)).abs() < span.bbox.height() / 2.0
}

/// Whether `other` stands on the next rows above `span`.
fn is_next_row(other: &SpatialSpan, span: &SpatialSpan) -> bool {
    let above = middle(span) - middle(other);
    other.page_index == span.page_index && (0.0..3.0 * span.bbox.height()).contains(&above)
}

/// Whether `other` stands on the row of `span` to its left, or on the next rows above.
pub(crate) fn stands_before(other: &SpatialSpan, span: &SpatialSpan) -> bool {
    if is_same_row(other, span) {
        other.bbox.top_left.x < span.bbox.top_left.x
    } else {
        is_next_row(other, span)
    }
}

/// The spans in rows from the top, each from left to right.
fn rows(page: &[SpatialSpan]) -> Vec<Vec<usize>> {
    let place = |&at: &usize| (page[at].page_index, middle(&page[at]));
    let mut spans: Vec<usize> = (0..page.len()).collect();
    spans.sort_by(|a, b| {
        let ((page_a, y_a), (page_b, y_b)) = (place(a), place(b));
        page_a.cmp(&page_b).then(y_a.total_cmp(&y_b))
    });
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for span in spans {
        match rows.last_mut() {
            Some(row) if is_same_row(&page[row[0]], &page[span]) => row.push(span),
            _ => rows.push(vec![span]),
        }
    }
    let left = |&at: &usize| page[at].bbox.top_left.x;
    for row in &mut rows {
        row.sort_by(|a, b| left(a).total_cmp(&left(b)));
    }
    rows
}

/// The spans that stand below each other, from the top. A span can be in several columns.
fn columns(page: &[SpatialSpan]) -> Vec<Vec<usize>> {
    let below: Vec<Option<usize>> = page.iter().map(|span| next_below(page, span)).collect();
    let is_first = |span: &usize| !below.contains(&Some(*span));
    let firsts = (0..page.len()).filter(is_first);
    firsts
        .map(|first| std::iter::successors(Some(first), |&span| below[span]).collect())
        .collect()
}

fn next_below(page: &[SpatialSpan], span: &SpatialSpan) -> Option<usize> {
    let is_below = |other: &&SpatialSpan| {
        let (left, right) = (span.bbox.top_left.x, span.bbox.bottom_right.x);
        !is_same_row(span, other)
            && is_next_row(span, other)
            && middle(other) > middle(span)
            && other.bbox.top_left.x < right
            && left < other.bbox.bottom_right.x
    };
    let others = page.iter().enumerate();
    others
        .filter(|(_, other)| is_below(other))
        .min_by(|(_, a), (_, b)| middle(a).total_cmp(&middle(b)))
        .map(|(at, _)| at)
}

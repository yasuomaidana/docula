//! Card numbers that are cut into several spans: side by side, in the boxes of a form, or in rows below each other.

pub(crate) mod rows;

use self::rows::{columns, is_in_column, is_next_row, rows};
use crate::article::{is_amount, is_price, names_a_card};
use crate::digits::is_digit;
use crate::finder::{Found, find, find_near, is_card_number, overlaps};
use docula_core::SpatialSpan;
use std::ops::Range;

/// Parts of a number that OCR cut stand nearer together than this share of their height. The columns of a table do not.
const MAX_CUT: f32 = 0.6;
/// The gap beside a number in boxes is so many times as wide as those between its digits.
const WIDER: f32 = 1.5;

/// Spans whose text is read in one go.
struct Joined<'a> {
    page: &'a [SpatialSpan],
    text: String,
    parts: Vec<Part>,
    is_card_on_page: bool,
}

struct Part {
    range: Range<usize>,
    span: usize,
    row: usize,
}

/// For each span whether a card number, or a part of one, stands in it: `Some(true)` for a sure one, `Some(false)` for
/// one that may be another number.
///
/// Spans on one row, in rows below each other and in columns are judged like one text. But numbers beside or below each
/// other are often a table, so more is asked of them, see [`Joined::is_card_on_a_row`] and [`Joined::is_card_in_rows`].
/// The name of a card on them, before them or on the row above is always enough.
pub(crate) fn split_cards(page: &[SpatialSpan]) -> Vec<Option<bool>> {
    let mut cards = vec![None; page.len()];
    let is_card_on_page = page.iter().any(|span| names_a_card(&span.text));
    let join = |spans: &[usize], row_of: &[usize]| Joined {
        is_card_on_page,
        ..Joined::new(page, spans, row_of)
    };
    let rows = rows(page);
    let mut has_price = Vec::new();
    let mut row_of = vec![0; page.len()];
    let mut above: Option<&Vec<usize>> = None;
    for (at, row) in rows.iter().enumerate() {
        row.iter().for_each(|&span| row_of[span] = at);
        has_price.push(row.iter().any(|&span| holds_price(&page[span].text)));
        let joined = join(row, &row_of);
        let above = above
            .replace(row)
            .filter(|above| is_next_row(&page[above[0]], &page[row[0]]));
        let is_named =
            above.is_some_and(|above| above.iter().any(|&span| names_a_card(&page[span].text)));
        for number in find(&joined.text) {
            let parts = joined.parts_of(&number);
            if parts.len() == 1
                || joined.is_card_named_at(parts)
                || joined.is_card_on_a_row(&number, parts)
            {
                mark(&mut cards, parts, number.is_sure);
            }
        }
        let near_name = is_named.then(|| find_near(&joined.text, true));
        for number in near_name.into_iter().flatten() {
            let parts = joined.parts_of(&number);
            if parts.len() > 1 {
                mark(&mut cards, parts, number.is_sure);
            }
        }
    }
    let blocks = rows.chunk_by(|above, below| is_next_row(&page[above[0]], &page[below[0]]));
    let blocks = blocks.map(<[Vec<usize>]>::concat);
    for spans in blocks.chain(columns(page)) {
        let joined = join(&spans, &row_of);
        for number in find(&joined.text) {
            let parts = joined.parts_of(&number);
            if parts.iter().all(|part| part.row == parts[0].row) {
                continue;
            }
            let is_named = joined.is_card_named_at(parts);
            let has_prices = parts.iter().all(|part| has_price[part.row]);
            if is_named || !has_prices && joined.is_card_in_rows(&number, parts) {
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

fn count_digits(text: &str) -> usize {
    text.chars().filter(|c| is_digit(*c)).count()
}

impl<'a> Joined<'a> {
    fn new(page: &'a [SpatialSpan], spans: &[usize], row_of: &[usize]) -> Self {
        let mut joined = Self {
            page,
            text: String::new(),
            parts: Vec::new(),
            is_card_on_page: false,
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

    /// Without the name of a card, a number in the groups of a card has to pass the check of card numbers, or no other
    /// digits stand beside it. One digit in each span has to pass, and the gaps beside the number are wider than those
    /// within. Other groups fill two spans that are no columns of a table.
    fn is_card_on_a_row(&self, number: &Found, parts: &[Part]) -> bool {
        let digits = |part: &Part| count_digits(&self.span(part).text);
        if parts.iter().all(|part| digits(part) == 1) {
            number.passes && (number.is_whole || self.stands_apart(parts))
        } else if number.is_usual {
            number.passes || number.is_whole
        } else {
            parts.len() == 2 && number.is_whole && !self.is_in_table(parts)
        }
    }

    /// Without the name of a card, a number in several rows has to pass the check, no other digits stand directly before
    /// or behind it, and it is not made of the columns of a table.
    fn is_card_in_rows(&self, number: &Found, parts: &[Part]) -> bool {
        number.passes && number.is_whole && !self.is_in_table(parts)
    }

    fn span(&self, part: &Part) -> &SpatialSpan {
        &self.page[part.span]
    }

    /// The gap between two parts that follow each other on a row.
    fn gap(&self, pair: &[Part]) -> f32 {
        self.span(&pair[1]).bbox.top_left.x - self.span(&pair[0]).bbox.bottom_right.x
    }

    fn stands_apart(&self, parts: &[Part]) -> bool {
        let widest = parts
            .windows(2)
            .map(|pair| self.gap(pair))
            .fold(0.0, f32::max);
        let place = |part: &Part| self.parts.iter().position(|other| other.span == part.span);
        let (Some(first), Some(last)) = (place(&parts[0]), place(&parts[parts.len() - 1])) else {
            return false;
        };
        let is_wide =
            |pair: Option<&[Part]>| pair.is_none_or(|pair| self.gap(pair) > WIDER * widest);
        is_wide(
            first
                .checked_sub(1)
                .and_then(|before| self.parts.get(before..=first)),
        ) && is_wide(self.parts.get(last..last + 2))
    }

    /// Whether these parts are columns of a table: in another row, numbers with as many digits stand above or below each
    /// of them, and most of those are no card numbers together. Parts that nearly touch are one number that was cut. Where the page names a card, nothing is taken for a table.
    fn is_in_table(&self, parts: &[Part]) -> bool {
        let height = self.span(&parts[0]).bbox.height();
        let is_cut = parts
            .windows(2)
            .all(|pair| pair[0].row == pair[1].row && self.gap(pair) < MAX_CUT * height);
        let peers = |part: &Part| -> Vec<&SpatialSpan> {
            let span = self.span(part);
            let digits = count_digits(&span.text);
            let is_peer = |(at, other): &(usize, &SpatialSpan)| {
                other.page_index == span.page_index
                    && is_in_column(other, span)
                    && parts.iter().all(|part| part.span != *at)
                    && count_digits(&other.text) == digits
            };
            let spans = self.page.iter().enumerate().filter(is_peer);
            spans.map(|(_, other)| other).collect()
        };
        if is_cut || self.is_card_on_page {
            return false;
        }
        let columns: Vec<_> = parts.iter().map(peers).collect();
        let (first, others) = (&columns[0], &columns[1..]);
        if parts.iter().any(|part| part.row != parts[0].row) {
            return columns.iter().all(|column| !column.is_empty());
        }
        let numbers = first.iter().filter_map(|start| {
            let mut digits = start.text.clone();
            for column in others {
                digits += &column
                    .iter()
                    .find(|other| other.bbox.is_on_row_of(&start.bbox))?
                    .text;
            }
            Some(digits.chars().filter(|c| is_digit(*c)).collect::<String>())
        });
        let (cards, codes): (Vec<_>, Vec<_>) = numbers.partition(|digits| is_card_number(digits));
        codes.len() > cards.len()
    }
}

//! The rules that turn printed rows into items and totals.

use super::amount::{DecimalMark, Money};
use super::filing::{Draft, Place};
use super::harmless::may_be_number;
use super::labels::Label;
use super::read_row::{ReadRow, last_word};
use super::rows::{self, Row};
use super::{ParsedReceipt, UnparsedReason, UnparsedRow};
use docula_core::{Doubt, SpatialSpan, find_sideways, join_split_amounts};
use std::ops::Range;

/// Reads line items, taxes and totals from the spans of an OCR engine.
///
/// Spans are grouped into rows by height, so a page photographed at an angle has to be levelled first: give
/// this function `OcrPage::level_spans()` of the native engine. Line and word spans both work.
///
/// The parts of an amount printed in two sizes, such as "$1" with a small raised "99", are joined first, or their row
/// gets confidence 0 when it is not certain that they are one amount ([`join_split_amounts`]). Sideways text beside the
/// rows is a row of its own, in [`ParsedReceipt::unparsed`] if it holds a number and in [`ParsedReceipt::other`] if not.
///
/// # Wrong pairs that go unnoticed
///
/// On curled or tilted paper the price column can be off by a row, and a name is then paired with a neighbouring
/// price. The sums balance all the same, because every price is still there. The parser notices when a price is left
/// without a name or a name without a price; it notices nothing when the rows at both ends were lost too, or when two
/// prices changed places. Of the items returned then, only one whose quantity is not one, is printed with the name
/// and multiplies out ([`ParsedItem::quantity`], [`ParsedItem::unit_price`]) is backed by the numbers. Show the others
/// from such a page to a person, whatever [`ParsedReceipt::reconcile`] says.
///
/// # Several photos
///
/// Heights are only compared within one page, and the engine numbers every picture 0. For several photos of one receipt
/// set [`SpatialSpan::page_index`] of each photo's spans to its place in the order before joining them, or their rows
/// are mixed. Photos that overlap have to be stitched into one picture first: a row seen on two of them is counted
/// twice, because two equal rows can also be two purchases.
#[must_use]
pub fn parse_receipt(spans: &[SpatialSpan]) -> ParsedReceipt {
    let is_sideways = find_sideways(spans);
    let joined = join_split_amounts(spans.to_vec());
    let (spans, sources): (Vec<_>, Vec<_>) = joined
        .into_iter()
        .map(|part| (part.span, part.sources))
        .unzip();
    let (sideways, upright) = (0..spans.len()).partition(|i| is_sideways[sources[*i][0]]);
    let mut receipt = parse_rows(&spans, upright);
    for span in sideways {
        file_sideways(&mut receipt, Row(vec![span]), &spans);
    }
    for printed in receipt.printed_mut() {
        let parts = printed.spans.iter().flat_map(|i| &sources[*i]);
        printed.spans = parts.copied().collect();
    }
    receipt
}

/// Files a text that stands on its side. A number in it belongs to no row.
fn file_sideways(receipt: &mut ParsedReceipt, row: Row, spans: &[SpatialSpan]) {
    let mut printed = row.printed(spans);
    if row.words(spans).iter().any(|word| may_be_number(word.text)) {
        printed.doubt.get_or_insert(Doubt::Sideways);
        receipt.unparsed.push(UnparsedRow {
            reason: UnparsedReason::UnclearAmount,
            printed,
        });
    } else {
        receipt.other.push(printed);
    }
}

fn parse_rows(spans: &[SpatialSpan], upright: Vec<usize>) -> ParsedReceipt {
    let grouped = rows::group(spans, upright);
    let mark = DecimalMark::agreed(grouped.iter().filter_map(|row| last_word(row, spans)));
    let rows = grouped.iter().map(|row| ReadRow::new(row, spans, mark));
    let rows = join_price_lines(rows, spans, mark);
    let layout = Layout::of(&rows, mark);
    let mut draft = Draft::default();
    for (index, row) in rows.into_iter().enumerate() {
        draft.take(row, layout.place(index), mark);
    }
    draft.finish()
}

/// Makes one row of a name and the price line printed below it on the same page.
fn join_price_lines<'a>(
    rows: impl Iterator<Item = ReadRow<'a>>,
    spans: &[SpatialSpan],
    mark: Option<DecimalMark>,
) -> Vec<ReadRow<'a>> {
    let page = |row: &ReadRow| row.printed.spans.first().map(|&i| spans[i].page_index);
    let mut joined: Vec<ReadRow> = Vec::new();
    for row in rows {
        let above = joined.pop_if(|above| page(above) == page(&row));
        let quantity = above
            .as_ref()
            .and_then(|above| above.quantity_below(&row, mark));
        match (above, quantity) {
            (Some(above), Some(quantity)) => joined.push(above.join(row, quantity)),
            (above, _) => joined.extend(above.into_iter().chain([row])),
        }
    }
    joined
}

/// Where the items of a receipt stand among its rows.
struct Layout {
    /// The first row that looks like an item, and the first summary row after it.
    items: Range<usize>,
    /// The line above the items that may be the start of the first one.
    above: Option<usize>,
    /// Whether a price without a name stands among the items.
    slipped: bool,
    /// The number at the start of each row up to the end of the items.
    numbers: Vec<Option<Money>>,
}

impl Layout {
    fn of(rows: &[ReadRow], mark: Option<DecimalMark>) -> Self {
        let is_item = |row: &ReadRow| row.kind == Label::Other && !row.amounts.is_empty();
        let is_summary = |row: &ReadRow| {
            !row.amounts.is_empty()
                && matches!(row.kind, Label::Subtotal | Label::Tax | Label::Total)
        };
        let first = rows.iter().position(is_item).unwrap_or(rows.len());
        let summary = rows[first..].iter().position(is_summary);
        // Without a summary the footer starts after the last row that looks like an item.
        let length = summary
            .or_else(|| Some(rows[first..].iter().rposition(is_item)? + 1))
            .unwrap_or(0);
        let items = first..first + length;
        // Past a bar code or another bare number.
        let above = rows[..first]
            .iter()
            .rposition(|row| row.is_header() || !row.is_bare_number());
        let numbers = rows[..items.end].iter().map(|row| row.first_number(mark));
        Self {
            above: above.filter(|&i| !items.is_empty() && rows[i].may_name_item()),
            slipped: rows[items.clone()].iter().any(ReadRow::is_price_alone),
            numbers: numbers.collect(),
            items,
        }
    }

    fn place(&self, index: usize) -> Place {
        if index >= self.items.end {
            return Place::AfterItems;
        }
        if !self.items.contains(&index) {
            return if self.above == Some(index) {
                Place::AboveItems
            } else {
                Place::Elsewhere
            };
        }
        // A quantity printed twice fits the prices of either row.
        let number = &self.numbers[index];
        let is_unique = self.numbers.iter().filter(|other| *other == number).count() == 1;
        match (self.slipped, is_unique) {
            (false, _) => Place::Items,
            (true, true) => Place::SlippedUnlessConfirmed,
            (true, false) => Place::Slipped,
        }
    }
}

//! The rules that turn printed rows into items and totals.

use super::amount::DecimalMark;
use super::labels::Label;
use super::printed_ids::{find_date, find_folio};
use super::read_row::{ReadRow, last_word};
use super::rows;
use super::{ParsedItem, ParsedReceipt, StatedAmount, StatedText, UnparsedReason, UnparsedRow};
use docula_core::SpatialSpan;

/// Reads line items, taxes and totals from the spans of an OCR engine.
///
/// Spans are grouped into rows by height, so a page photographed at an angle has to be levelled first: give
/// this function `OcrPage::level_spans()` of the native engine. Line and word spans both work.
#[must_use]
pub fn parse_receipt(spans: &[SpatialSpan]) -> ParsedReceipt {
    let grouped = rows::group(spans);
    let mark = DecimalMark::agreed(grouped.iter().filter_map(|row| last_word(row, spans)));
    let rows = grouped.iter().map(|row| ReadRow::new(row, spans, mark));
    let rows = join_price_lines(rows, spans, mark);
    // Items stand between the first row that looks like one and the first summary row after it.
    let is_item = |row: &ReadRow| row.kind == Label::Other && !row.amounts.is_empty();
    let is_summary = |row: &ReadRow| {
        !row.amounts.is_empty() && matches!(row.kind, Label::Subtotal | Label::Tax | Label::Total)
    };
    let first = rows.iter().position(is_item).unwrap_or(rows.len());
    let summary = rows.iter().skip(first).position(is_summary);
    // Without a summary the footer starts after the last row that looks like an item.
    let end = summary.map_or_else(
        || {
            rows.iter()
                .rposition(is_item)
                .map_or(rows.len(), |last| last + 1)
        },
        |after| first + after,
    );
    // The nearest line above the items, past a bar code or another bare number, may be the start of the first one.
    let above = rows[..first]
        .iter()
        .rposition(|row| row.is_header() || !row.is_bare_number());
    let above = above.filter(|&i| first < rows.len() && rows[i].may_name_item());
    let slipped = rows[first..end].iter().any(ReadRow::is_price_alone);
    // A quantity printed twice fits the prices of either row.
    let numbers: Vec<_> = rows[..end]
        .iter()
        .map(|row| row.first_number(mark))
        .collect();
    let is_unique = |number| numbers.iter().filter(|other| **other == number).count() == 1;
    let mut receipt = ParsedReceipt::default();
    for (index, row) in rows.into_iter().enumerate() {
        let place = match index {
            i if i >= end => Place::AfterItems,
            i if i >= first && slipped && !is_unique(numbers[i]) => Place::Slipped,
            i if i >= first && slipped => Place::SlippedUnlessConfirmed,
            i if i >= first || Some(i) == above => Place::Items,
            _ => Place::Elsewhere,
        };
        receipt.take(row, place, mark);
    }
    receipt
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Items,
    /// Among items whose names and prices may be off by a row.
    SlippedUnlessConfirmed,
    Slipped,
    AfterItems,
    Elsewhere,
}

impl Place {
    /// Whether an item read here has the price of its own name.
    fn trusts(self, row: &ReadRow, item: &ParsedItem) -> bool {
        match self {
            Self::Slipped => false,
            Self::SlippedUnlessConfirmed => row.is_confirmed(item),
            _ => true,
        }
    }
}

impl ParsedReceipt {
    /// Files a row where it belongs.
    fn take(&mut self, row: ReadRow, place: Place, mark: Option<DecimalMark>) {
        if row.amounts.is_empty() {
            self.take_text(row, place);
            return;
        }
        let reason = match row.kind {
            _ if row.unclear_amount => UnparsedReason::UnclearAmount,
            Label::Subtotal | Label::Total | Label::Tax | Label::Payment => {
                match row.stated(mark) {
                    Ok(stated) => return self.take_stated(row.kind, stated),
                    Err(reason) => reason,
                }
            }
            Label::Unclear => UnparsedReason::UnclearLabel,
            Label::Other if place == Place::AfterItems => UnparsedReason::UnknownLabel,
            Label::Other if row.is_rated() => UnparsedReason::UnclearLabel,
            Label::Other => match row.item(mark) {
                Ok(item) if place.trusts(&row, &item) => return self.items.push(item),
                Ok(_) => UnparsedReason::RowsSlipped,
                Err(reason) => reason,
            },
        };
        self.unparsed.push(UnparsedRow {
            reason,
            printed: row.printed,
        });
    }

    /// Files the amount of a summary row.
    fn take_stated(&mut self, kind: Label, stated: StatedAmount) {
        let slot = match kind {
            Label::Tax => return self.taxes.push(stated),
            Label::Payment => return self.payments.push(stated),
            Label::Total => &mut self.total,
            _ => &mut self.subtotal,
        };
        match slot {
            None => *slot = Some(stated),
            Some(first) if first.amount == stated.amount => self.other.push(stated.printed),
            Some(_) => self.unparsed.push(UnparsedRow {
                reason: UnparsedReason::Contradiction,
                printed: stated.printed,
            }),
        }
    }

    /// Files a row without an amount.
    fn take_text(&mut self, row: ReadRow, place: Place) {
        // The label of a total or tax whose amount was not read is worth a look anywhere.
        let lost_summary = matches!(row.kind, Label::Subtotal | Label::Tax | Label::Total);
        let lost_item = !matches!(place, Place::AfterItems | Place::Elsewhere)
            && row.printed.text.contains(char::is_alphanumeric);
        if lost_item || lost_summary {
            self.unparsed.push(UnparsedRow {
                reason: UnparsedReason::NoAmount,
                printed: row.printed,
            });
            return;
        }
        let stated = |value: &str| StatedText {
            value: value.to_string(),
            printed: row.printed.clone(),
        };
        if self.date.is_none() {
            self.date = row
                .label
                .iter()
                .find_map(|word| find_date(word.text))
                .map(stated);
        }
        if self.folio.is_none() {
            self.folio = find_folio(&row.label).map(stated);
        }
        self.other.push(row.printed);
    }
}

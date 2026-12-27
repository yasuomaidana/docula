//! The rules that turn printed rows into items and totals.

use super::amount::DecimalMark;
use super::labels::Label;
use super::read_row::{ReadRow, last_word};
use super::rows::{self, Word};
use super::{ParsedItem, ParsedReceipt, StatedAmount, StatedText, UnparsedReason, UnparsedRow};
use docula_core::SpatialSpan;

/// Words that introduce the number of a receipt or invoice, compared in lower case.
const FOLIO_WORDS: [&str; 6] = [
    "folio", "folio:", "factura", "factura:", "ticket", "ticket:",
];

/// Reads line items, taxes and totals from the spans of an OCR engine.
///
/// Spans are grouped into rows by height, so a page photographed at an angle has to be levelled first: give
/// this function `OcrPage::level_spans()` of the native engine. Line and word spans both work.
#[must_use]
pub fn parse_receipt(spans: &[SpatialSpan]) -> ParsedReceipt {
    let grouped = rows::group(spans);
    let mark = DecimalMark::agreed(grouped.iter().filter_map(|row| last_word(row, spans)));
    let rows: Vec<ReadRow> = grouped
        .iter()
        .map(|row| ReadRow::new(row, spans, mark))
        .collect();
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
    let slipped = rows[first..end].iter().any(ReadRow::is_price_alone);
    let mut receipt = ParsedReceipt::default();
    for (index, row) in rows.into_iter().enumerate() {
        let place = match index {
            i if i >= end => Place::AfterItems,
            i if i >= first => Place::Items,
            _ => Place::Elsewhere,
        };
        receipt.take(row, place, mark);
    }
    if slipped {
        receipt.withdraw_unconfirmed_items();
    }
    receipt
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Items,
    AfterItems,
    Elsewhere,
}

impl ParsedReceipt {
    /// Keeps only the items whose quantity, printed with the name, multiplies out with the price column.
    fn withdraw_unconfirmed_items(&mut self) {
        let confirmed = |item: &ParsedItem| item.quantity.is_some() && item.unit_price.is_some();
        let items = std::mem::take(&mut self.items);
        let (kept, doubtful): (Vec<_>, Vec<_>) = items.into_iter().partition(confirmed);
        self.items = kept;
        self.unparsed
            .extend(doubtful.into_iter().map(|item| UnparsedRow {
                reason: UnparsedReason::RowsSlipped,
                printed: item.printed,
            }));
    }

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
                Ok(item) => return self.items.push(item),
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
        let lost_item = place == Place::Items && row.printed.text.contains(char::is_alphanumeric);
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

/// The date at the start of a word: three numbers separated by the same `/`, `-` or `.`.
fn find_date(word: &str) -> Option<&str> {
    let separator = word.chars().find(|c| !c.is_ascii_digit())?;
    if !matches!(separator, '/' | '-' | '.') {
        return None;
    }
    let is_part = |c: char| c.is_ascii_digit() || c == separator;
    let mut parts = 0;
    let mut end = 0;
    for part in word.split(separator).take(3) {
        let digits = part.chars().take_while(char::is_ascii_digit).count();
        if !matches!(digits, 1 | 2 | 4) {
            return None;
        }
        parts += 1;
        end += digits + usize::from(parts > 1);
    }
    let date = word.get(..end)?;
    let followed_by_more = word[end..].starts_with(separator);
    (parts == 3 && !followed_by_more && date.chars().all(is_part)).then_some(date)
}

fn find_folio<'a>(label: &[Word<'a>]) -> Option<&'a str> {
    let word = label
        .iter()
        .position(|word| FOLIO_WORDS.contains(&word.text.to_lowercase().as_str()))?;
    let value = label.get(word + 1)?.text;
    value
        .contains(|c: char| c.is_ascii_digit())
        .then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("14/03/2026", Some("14/03/2026"))]
    #[case("30.07.2007/13:29:17", Some("30.07.2007"))]
    #[case("2-8-2025", Some("2-8-2025"))]
    #[case("401-789-8383", None)]
    #[case("12.50", None)]
    #[case("1.2.3.4", None)]
    #[case("A-004512", None)]
    #[case("13:29", None)]
    fn finds_dates(#[case] word: &str, #[case] expected: Option<&str>) {
        assert_eq!(find_date(word), expected);
    }
}

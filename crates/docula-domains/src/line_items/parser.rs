//! The rules that turn printed rows into items and totals.

use super::amount::{DecimalMark, Money, is_currency, parse_amount, parse_quantity};
use super::labels::{Label, classify};
use super::rows::{self, Row, Word};
use super::{
    ParsedItem, ParsedReceipt, Printed, StatedAmount, StatedText, UnparsedReason, UnparsedRow,
};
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
    let words = spans.iter().flat_map(|span| span.text.split_whitespace());
    let mark = DecimalMark::agreed(words);
    let rows: Vec<ReadRow> = rows::group(spans)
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

/// A row split into the words of its label and the amounts at its right end.
struct ReadRow<'a> {
    label: Vec<Word<'a>>,
    amounts: Vec<(Money, Word<'a>)>,
    kind: Label,
    printed: Printed,
}

impl<'a> ReadRow<'a> {
    fn new(row: &Row, spans: &'a [SpatialSpan], mark: Option<DecimalMark>) -> Self {
        let words = row.words(spans);
        let mut label = words.clone();
        let mut amounts = Vec::new();
        while let Some(word) = label.last().copied() {
            if let Some(amount) = parse_amount(word.text, mark) {
                amounts.push((amount, word));
            } else if !stands_by_amount(word.text, amounts.is_empty()) {
                break;
            }
            label.pop();
        }
        if amounts.is_empty() {
            label = words;
        }
        amounts.reverse();
        Self {
            kind: classify(label.iter().map(|word| word.text)),
            label,
            amounts,
            printed: Printed {
                text: row.text(spans),
                confidence: row.confidence(spans),
                spans: row.0.clone(),
            },
        }
    }

    fn is_price_alone(&self) -> bool {
        let named = |word: &Word| word.text.contains(char::is_alphabetic);
        !self.amounts.is_empty() && !self.label.iter().any(named)
    }

    /// The item of the row, or why it is not one.
    fn item(&self, mark: Option<DecimalMark>) -> Result<ParsedItem, UnparsedReason> {
        let (quantity, mut words) = split_quantity(&self.label, mark);
        let mut amounts = self.amounts.as_slice();
        // A number in the same span as the description, with the price in another column, belongs to the
        // description ("Still 0,75") unless it multiplies out as a unit price.
        if let [(inner, word), (amount, column)] = amounts
            && word.span != column.span
            && words.last().is_some_and(|last| last.span == word.span)
            && !multiplies(quantity, *inner, *amount)
        {
            words.push(*word);
            amounts = &amounts[1..];
        }
        let description: Vec<&str> = words.iter().map(|word| word.text).collect();
        let description = description.join(" ");
        if !description.chars().any(char::is_alphabetic) {
            return Err(UnparsedReason::NoDescription);
        }
        let (unit_price, amount) = match *amounts {
            [(amount, _)] => (None, amount),
            [(unit, _), (amount, _)] if multiplies(quantity, unit, amount) => (Some(unit), amount),
            [_, _] => return Err(UnparsedReason::AmountsDisagree),
            _ => return Err(UnparsedReason::TooManyAmounts),
        };
        Ok(ParsedItem {
            description,
            quantity,
            unit_price,
            amount,
            printed: self.printed.clone(),
        })
    }
}

/// Words between or after the amounts that say nothing: a currency, "at", a tax class letter after the price.
fn stands_by_amount(word: &str, at_row_end: bool) -> bool {
    let class_letter = word.len() == 1 && word.bytes().all(|b| b.is_ascii_uppercase() || b == b'*');
    is_currency(word)
        || if at_row_end {
            class_letter
        } else {
            matches!(word, "à" | "á" | "@" | "x" | "X")
        }
}

/// Takes the quantity off the start of a label: `2 Leche`, `2 x Leche` or `2xLeche`.
fn split_quantity<'a>(
    label: &[Word<'a>],
    mark: Option<DecimalMark>,
) -> (Option<Money>, Vec<Word<'a>>) {
    let Some((first, rest)) = label.split_first() else {
        return (None, Vec::new());
    };
    if rest
        .iter()
        .any(|word| word.text.chars().any(char::is_alphabetic))
        && let Some(quantity) = parse_quantity(first.text, mark)
    {
        let times = |word: &Word| matches!(word.text, "x" | "X");
        let skip = usize::from(rest.first().is_some_and(times));
        return (Some(quantity), rest[skip..].to_vec());
    }
    if let Some((count, name)) = first.text.split_once(['x', 'X'])
        && let Some(quantity) = parse_quantity(count, mark)
    {
        let name = Word {
            text: name,
            ..*first
        };
        let name = (!name.text.is_empty()).then_some(name);
        return (
            Some(quantity),
            name.into_iter().chain(rest.iter().copied()).collect(),
        );
    }
    (None, label.to_vec())
}

/// Whether a unit price fits the amount to the cent. Without a quantity only a single piece can be checked.
fn multiplies(quantity: Option<Money>, unit: Money, amount: Money) -> bool {
    let Some(quantity) = quantity else {
        return unit == amount;
    };
    let cents = |value: Money| value.rescale::<100>().ok();
    let product = unit.checked_mul(quantity).ok().and_then(cents);
    product.is_some() && product == cents(amount)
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
        let Some((amount, _)) = row.amounts.last().copied() else {
            self.take_text(row, place);
            return;
        };
        let reason = match row.kind {
            Label::Subtotal | Label::Total => {
                let slot = if row.kind == Label::Total {
                    &mut self.total
                } else {
                    &mut self.subtotal
                };
                match slot {
                    Some(first) if first.amount != amount => UnparsedReason::Contradiction,
                    Some(_) => return self.other.push(row.printed),
                    None => {
                        *slot = Some(StatedAmount {
                            amount,
                            printed: row.printed,
                        });
                        return;
                    }
                }
            }
            Label::Tax | Label::Payment => {
                let list = if row.kind == Label::Tax {
                    &mut self.taxes
                } else {
                    &mut self.payments
                };
                return list.push(StatedAmount {
                    amount,
                    printed: row.printed,
                });
            }
            Label::Unclear => UnparsedReason::UnclearLabel,
            Label::Other if place == Place::AfterItems => UnparsedReason::UnknownLabel,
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

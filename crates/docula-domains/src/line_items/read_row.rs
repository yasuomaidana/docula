//! One printed row: its label, its amounts, and the item or summary value they make.

use super::amount::{
    DecimalMark, Money, has_thousandths, is_added_tax, is_currency, is_included_tax, may_belong_to,
    multiplies, parse_amount, parse_quantity,
};
use super::labels::{Label, classify};
use super::rows::{Row, Word};
use super::{ParsedItem, Printed, StatedAmount, UnparsedReason};
use docula_core::SpatialSpan;

/// A row split into the words of its label and the amounts at its right end.
pub(super) struct ReadRow<'a> {
    pub label: Vec<Word<'a>>,
    pub amounts: Vec<(Money, Word<'a>)>,
    pub kind: Label,
    /// What stands around the last amount may change its value.
    pub unclear_amount: bool,
    pub printed: Printed,
}

impl<'a> ReadRow<'a> {
    pub fn new(row: &Row, spans: &'a [SpatialSpan], mark: Option<DecimalMark>) -> Self {
        let words = row.words(spans);
        let mut label = words.clone();
        let mut amounts = Vec::new();
        let mut after_times = false;
        while let Some(word) = label.last().copied() {
            if let Some(amount) = parse_amount(word.text, mark) {
                amounts.push((amount, word));
                after_times = false;
            } else if !stands_by_amount(word.text, amounts.is_empty()) {
                break;
            } else {
                after_times = is_times(word.text);
            }
            label.pop();
        }
        if amounts.is_empty() {
            label = words;
        }
        amounts.reverse();
        let unclear_amount = is_unclear(&label, &amounts, after_times);
        Self {
            kind: classify(label.iter().map(|word| word.text)),
            label,
            amounts,
            unclear_amount,
            printed: Printed {
                text: row.text(spans),
                confidence: row.confidence(spans),
                spans: row.0.clone(),
            },
        }
    }

    pub fn is_price_alone(&self) -> bool {
        let named = |word: &Word| word.text.contains(char::is_alphabetic);
        !self.amounts.is_empty() && !self.label.iter().any(named)
    }

    /// The amount of a summary row, or why it is unknown.
    pub fn stated(&self, mark: Option<DecimalMark>) -> Result<StatedAmount, UnparsedReason> {
        let rate = find_rate(&self.label, mark);
        let is_percentage = |i: usize| {
            let next = self.label.get(i + 1);
            next.is_some_and(|word| word.text.starts_with('%'))
        };
        let mut label = self.label.iter().enumerate();
        if label.any(|(i, word)| parse_amount(word.text, mark).is_some() && !is_percentage(i)) {
            return Err(UnparsedReason::TooManyAmounts);
        }
        let states_base = |base, tax| {
            let fits = |rate| is_added_tax(base, rate, tax) || is_included_tax(base, rate, tax);
            self.kind == Label::Tax && rate.is_some_and(fits)
        };
        let amount = match *self.amounts {
            [(amount, _)] => amount,
            [(base, _), (tax, _)] if states_base(base, tax) => tax,
            _ => return Err(UnparsedReason::TooManyAmounts),
        };
        Ok(StatedAmount {
            amount,
            rate,
            printed: self.printed.clone(),
        })
    }

    /// Whether a percentage stands directly before the amount, as in a tax row with a damaged label.
    pub fn is_rated(&self) -> bool {
        let last = self.label.last();
        last.is_some_and(|word| word.text.contains('%'))
    }

    /// The item of the row, or why it is not one.
    pub fn item(&self, mark: Option<DecimalMark>) -> Result<ParsedItem, UnparsedReason> {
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

/// Words between a quantity and a unit price.
fn is_times(word: &str) -> bool {
    matches!(word, "à" | "á" | "@" | "x" | "X" | "×")
}

/// Whether a part of the amounts may have been left in the label, or the last amount is not one of the row:
/// a unit price alone, or a number with thousandths.
fn is_unclear(label: &[Word], amounts: &[(Money, Word)], after_times: bool) -> bool {
    let (Some((_, first)), Some((_, last))) = (amounts.first(), amounts.last()) else {
        return false;
    };
    let part_left = label
        .last()
        .is_some_and(|before| !after_times && may_belong_to(first.text, before.text));
    let sign_left = label.iter().any(|word| word.text.contains(['$', '€', '£']));
    let unit_price_alone = after_times && amounts.len() == 1;
    part_left || sign_left || unit_price_alone || has_thousandths(last.text)
}

/// The word of a row where its amount would stand.
pub(super) fn last_word<'a>(row: &Row, spans: &'a [SpatialSpan]) -> Option<&'a str> {
    let words = row.words(spans);
    let amount = words
        .iter()
        .rfind(|word| !stands_by_amount(word.text, true))?;
    Some(amount.text)
}

/// The only percentage of a label: `16%`, `(16%)` or `16 %`.
fn find_rate(label: &[Word], mark: Option<DecimalMark>) -> Option<Money> {
    let mut rates = label.iter().enumerate().filter_map(|(i, word)| {
        let (number, _) = word.text.split_once('%')?;
        let number = number.trim_start_matches('(');
        let number = if number.is_empty() {
            label.get(i.checked_sub(1)?)?.text
        } else {
            number
        };
        parse_quantity(number, mark)
    });
    let rate = rates.next()?;
    rates.next().is_none().then_some(rate)
}

/// Words between or after the amounts that say nothing: a currency, "at", a tax class letter after the price.
fn stands_by_amount(word: &str, at_row_end: bool) -> bool {
    let class_letter = word.len() == 1 && word.bytes().all(|b| b.is_ascii_uppercase() || b == b'*');
    is_currency(word)
        || if at_row_end {
            class_letter
        } else {
            is_times(word)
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

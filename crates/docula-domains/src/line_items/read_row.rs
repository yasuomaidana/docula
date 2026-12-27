//! One printed row: its label, its amounts, and the item or summary value they make.

use super::amount::{
    DecimalMark, Money, is_added_tax, is_currency, is_included_tax, multiplies, parse_amount,
    parse_number, parse_quantity,
};
use super::clarity::{Clarity, clarity, is_small_or_no_price};
use super::labels::{Label, classify, is_field, is_heading, is_measure, is_size, names_something};
use super::leftovers::{ends_in_whole_price, holds_amount, is_rate};
use super::printed_ids::{find_date, find_folio, is_time};
use super::quantity::{Leading, confirms, leading, of_price_line, trailing};
use super::rows::{Row, Word};
use super::{ParsedItem, Printed, StatedAmount, UnparsedReason};
use docula_core::SpatialSpan;

/// A row split into the words of its label and the amounts at its right end.
pub(super) struct ReadRow<'a> {
    pub label: Vec<Word<'a>>,
    pub amounts: Vec<(Money, Word<'a>)>,
    pub kind: Label,
    /// How far the amounts can be trusted.
    pub clarity: Clarity,
    pub printed: Printed,
    /// The quantity, when it and the amounts were printed on a line of their own below the name.
    price_line: Option<Money>,
    after_times: bool,
}

impl<'a> ReadRow<'a> {
    pub fn new(row: &Row, spans: &'a [SpatialSpan], mark: Option<DecimalMark>) -> Self {
        let words = row.words(spans);
        let mut label = words.clone();
        let mut amounts = Vec::new();
        let mut after_times = false;
        while let Some(word) = label.last().copied() {
            let amount = parse_amount(word.text, mark);
            if after_times && amount.is_some() {
                // A weight: "0.350 x 89.90".
                break;
            }
            if let Some(amount) = amount {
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
        let (kind, clarity) = if is_tax_table_row(&label, &amounts, mark) {
            (Label::Tax, Clarity::Clear)
        } else {
            let kind = classify(label.iter().map(|word| word.text));
            (kind, clarity(&label, &amounts, kind, after_times, mark))
        };
        Self {
            clarity,
            kind,
            label,
            amounts,
            printed: Printed {
                text: row.text(spans),
                confidence: row.confidence(spans),
                spans: row.0.clone(),
            },
            price_line: None,
            after_times,
        }
    }

    fn has_name(&self) -> bool {
        names_something(self.label.iter().map(|word| word.text))
    }

    pub fn is_price_alone(&self) -> bool {
        !self.amounts.is_empty() && (!self.has_name() || self.is_header())
    }

    /// A row that belongs above the items, so that a price beside it is that of another row: a table heading, or one with a date, a time or a receipt number.
    pub fn is_header(&self) -> bool {
        let is_dated = |word: &Word| find_date(word.text).is_some() || is_time(word.text);
        is_heading(self.label.iter().map(|word| word.text))
            || self.label.iter().any(is_dated)
            || find_folio(&self.label).is_some()
    }

    /// A row of digits without an amount or a word.
    pub fn is_bare_number(&self) -> bool {
        let text = &self.printed.text;
        self.amounts.is_empty()
            && text.contains(|c: char| c.is_ascii_digit())
            && !text.contains(char::is_alphabetic)
    }

    /// Whether an amount was printed on this row but not read. A number without decimals counts only when
    /// `whole` is set, because such numbers are common in headers.
    pub fn lost_amount(&self, whole: bool) -> bool {
        let is_field = || is_field(self.label.iter().map(|word| word.text));
        self.amounts.is_empty()
            && (holds_amount(&self.label)
                || whole && ends_in_whole_price(&self.label) && !is_field())
    }

    /// Whether this is a payment that shows neither its amount nor the number of a card, `****1234`.
    pub fn lost_payment(&self) -> bool {
        let is_card = |word: &Word| word.text.contains("**") || word.text.contains("XX");
        self.kind == Label::Payment && !self.label.iter().any(is_card)
    }

    /// Whether this row may be the name, or a part of it, of an item whose price stands on a later row.
    pub fn may_name_item(&self) -> bool {
        self.amounts.is_empty() && self.has_name() && !self.is_header()
    }

    /// The number the label starts with, whether or not it is a quantity.
    pub fn first_number(&self, mark: Option<DecimalMark>) -> Option<Money> {
        let first = self.label.first()?;
        let glued = first.text.split_once(['x', 'X', '×']);
        parse_quantity(glued.map_or(first.text, |(count, _)| count), mark)
    }

    /// The quantity on the price line `2 x 15.50  31.00` printed below this name, when the product proves that
    /// `below` is one.
    pub fn quantity_below(&self, below: &Self, mark: Option<DecimalMark>) -> Option<Money> {
        let is_name = self.kind == Label::Other
            && self.may_name_item()
            && !self.label.iter().any(|word| is_damaged_price(word.text))
            && !self.label.last().is_some_and(|word| is_number(word.text));
        if !is_name || below.clarity != Clarity::Clear {
            return None;
        }
        let [(unit, _), (amount, _)] = *below.amounts else {
            return None;
        };
        of_price_line(&below.label, below.after_times, mark)
            .filter(|quantity| confirms(*quantity, unit, amount))
    }

    /// Joins a name with the price line below it.
    pub fn join(self, below: Self, quantity: Money) -> Self {
        let (name, price) = (self.printed, below.printed);
        Self {
            amounts: below.amounts,
            printed: Printed {
                text: format!("{} {}", name.text, price.text),
                confidence: name.confidence.min(price.confidence),
                spans: name.spans.into_iter().chain(price.spans).collect(),
            },
            price_line: Some(quantity),
            clarity: Clarity::Clear,
            after_times: false,
            ..self
        }
    }

    /// Whether the numbers prove that the name of this row belongs to its price: a quantity other than one,
    /// printed with the name, multiplies out.
    pub fn is_confirmed(&self, item: &ParsedItem) -> bool {
        let together = matches!(*self.label, [number, name, ..] if number.span == name.span)
            || self
                .label
                .first()
                .is_some_and(|word| names_something([word.text].into_iter()));
        let product = item.quantity.zip(item.unit_price);
        // Behind the name, or on the line below it, the quantity may belong to the price only.
        self.price_line.is_none()
            && !self.after_times_number()
            && together
            && product.is_some_and(|(quantity, unit)| confirms(quantity, unit, item.amount))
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
        let (base, amount) = match *self.amounts {
            [(amount, _)] => (None, amount),
            [(base, _), (tax, _)] if states_base(base, tax) => (Some(base), tax),
            _ => return Err(UnparsedReason::TooManyAmounts),
        };
        Ok(StatedAmount {
            amount,
            rate,
            base,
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
        if self.holds_two_articles(mark) {
            return Err(UnparsedReason::TooManyAmounts);
        }
        if self.is_price_alone() {
            return Err(UnparsedReason::NoDescription);
        }
        // "Pan 3 x 5.00": the number next to the times sign counts, whatever the label starts with.
        let leading = if self.after_times_number() {
            trailing(&self.label, mark)
        } else {
            leading(&self.label, mark)
        };
        let counted = leading.as_ref().map(|leading| leading.value);
        let (quantity, words, unit_price, amount) = match *self.amounts {
            [(unit, _), (amount, _)] if self.price_line.is_some() => {
                (self.price_line, self.label.clone(), Some(unit), amount)
            }
            [(unit, _), (amount, _)] if multiplies(counted, unit, amount) => {
                let name = leading.map_or_else(|| self.label.clone(), |leading| leading.name);
                (counted, name, Some(unit), amount)
            }
            [(_, inner), (amount, column)] if self.belongs_to_name(inner, column) => {
                let (quantity, mut name) = self.name_alone(leading);
                name.push(inner);
                (quantity, name, None, amount)
            }
            [(amount, _)] => {
                let (quantity, name) = self.name_alone(leading);
                (quantity, name, None, amount)
            }
            [_, _] => return Err(UnparsedReason::AmountsDisagree),
            _ => return Err(UnparsedReason::TooManyAmounts),
        };
        if !names_something(words.iter().map(|word| word.text)) {
            return Err(UnparsedReason::NoDescription);
        }
        let description: Vec<&str> = words.iter().map(|word| word.text).collect();
        Ok(ParsedItem {
            description: description.join(" "),
            quantity,
            unit_price,
            amount,
            printed: self.printed.clone(),
        })
    }

    /// Whether another cell follows an amount inside the label, or a word follows a price: two articles side by side.
    fn holds_two_articles(&self, mark: Option<DecimalMark>) -> bool {
        let goes_on = |pair: &[Word]| {
            (pair[0].span != pair[1].span || !is_small_or_no_price(pair[0].text))
                && !is_measure(pair[1].text)
                && parse_amount(pair[0].text, mark).is_some()
        };
        self.price_line.is_none() && self.label.windows(2).any(goes_on)
    }

    /// A size in the same span as the name, with the price in another column, belongs to the name: "Still 0,75". From
    /// one upwards a number with two decimals may be a second price.
    fn belongs_to_name(&self, number: Word, price: Word) -> bool {
        let last = self.label.last();
        number.span != price.span
            && last.is_some_and(|last| last.span == number.span)
            && !self.after_times_number()
            && is_small_or_no_price(number.text)
    }

    /// Whether the label ends in the quantity of a unit price: `Pan 3 x 5.00`.
    fn after_times_number(&self) -> bool {
        let starts_with_digit = |word: &Word| word.text.starts_with(|c: char| c.is_ascii_digit());
        let is_plain = |word: &Word| !word.text.contains(char::is_alphabetic);
        let last = self.label.last();
        self.after_times && last.is_some_and(|word| starts_with_digit(word) && is_plain(word))
    }

    /// Quantity and name of a row without a unit price: only a times sign makes a number a quantity there.
    fn name_alone(&self, leading: Option<Leading<'a>>) -> (Option<Money>, Vec<Word<'a>>) {
        match leading {
            Some(leading) if leading.explicit => (Some(leading.value), leading.name),
            _ => (None, self.label.clone()),
        }
    }
}

/// A price that was not read, such as `6,0I` or `$l2`. A size such as `1.5` looks the same.
fn is_damaged_price(word: &str) -> bool {
    word.contains(['$', '€', '£'])
        || word.contains(|c: char| c.is_ascii_digit()) && word.contains(['.', ','])
}

/// A number, also one with letters read among its digits, but not a size such as `600ml`.
fn is_number(word: &str) -> bool {
    word.contains(|c: char| c.is_ascii_digit()) && !is_size(word)
}

/// Words between a quantity and a unit price.
fn is_times(word: &str) -> bool {
    matches!(word, "à" | "á" | "@" | "x" | "X" | "×")
}

/// A row of a tax table, which has a rate, perhaps after a class letter, instead of a label: `A 16% | 4.31 | 0.69`.
fn is_tax_table_row(label: &[Word], amounts: &[(Money, Word)], mark: Option<DecimalMark>) -> bool {
    let [(base, _), (tax, _)] = *amounts else {
        return false;
    };
    let is_class = |word: &Word| word.text.len() == 1 || is_rate(word.text);
    let rate = find_rate(label, mark).filter(|_| label.iter().all(is_class));
    rate.is_some_and(|rate| is_added_tax(base, rate, tax))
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
        parse_number(number, mark)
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

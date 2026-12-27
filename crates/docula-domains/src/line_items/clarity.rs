//! Whether the amounts of a row can be trusted, judged by everything printed around them.

use super::amount::{DecimalMark, Money, has_cents, parse_amount};
use super::labels::{Label, names_something};
use super::leftovers::{
    Neighbour, SIGNS, has_unknown, is_leader, is_misread_number, judge, sign_beside_cell,
};
use super::rows::Word;

/// How far the amounts of a row can be trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Clarity {
    /// Every character of the row is understood.
    Clear,
    /// The name ends in a number, `Refresco 600 | 18.00`, which only the sums show not to be a part of the price.
    IfSumsAgree,
    Unclear,
}

/// True for a size such as `0,75`, or a number that lacks the two decimals of a price.
pub(super) fn is_small_or_no_price(number: &str) -> bool {
    number.starts_with('0') || !has_cents(number)
}

/// Judges the amounts of a row by its label. A unit price alone is not the amount of its row, and an amount needs
/// exactly two decimals.
pub(super) fn clarity(
    label: &[Word],
    amounts: &[(Money, Word)],
    kind: Label,
    after_times: bool,
    mark: Option<DecimalMark>,
) -> Clarity {
    let Some((_, last)) = amounts.last() else {
        return Clarity::Clear;
    };
    let is_amount = |word: &str| parse_amount(word, mark).is_some();
    let unclear = match kind {
        _ if after_times && amounts.len() == 1 || !has_cents(last.text) => true,
        Label::Other => return clarity_of_item(label, amounts, after_times),
        // Nobody reads the amount of an unclear label.
        Label::Unclear => false,
        _ => has_unknown(label, is_amount),
    };
    if unclear {
        Clarity::Unclear
    } else {
        Clarity::Clear
    }
}

fn clarity_of_item(label: &[Word], amounts: &[(Money, Word)], after_times: bool) -> Clarity {
    if sign_beside_cell(label) || label.iter().any(|word| word.text.contains(SIGNS)) {
        return Clarity::Unclear;
    }
    let Some(closing) = label.iter().rfind(|word| !is_leader(word.text)) else {
        return Clarity::Clear;
    };
    match judge(closing.text) {
        Neighbour::Unknown => Clarity::Unclear,
        // The quantity before a times sign; the product has to prove it.
        Neighbour::MayBeDigits if after_times => Clarity::Clear,
        Neighbour::MayBeDigits if ends_name(label, *closing, amounts) => Clarity::IfSumsAgree,
        Neighbour::MayBeDigits => Clarity::Unclear,
        Neighbour::Harmless if is_doubtful_size(label, amounts) => Clarity::IfSumsAgree,
        Neighbour::Harmless => Clarity::Clear,
    }
}

/// Whether a number stands in the span of the name and the price in another, so that the sums can decide.
fn ends_name(label: &[Word], number: Word, amounts: &[(Money, Word)]) -> bool {
    let (Some((_, first)), Some((_, last))) = (amounts.first(), amounts.last()) else {
        return false;
    };
    let name = label.iter().filter(|word| word.span == number.span);
    // "Laptop I | 234.50": a letter is only read for a digit when it stands for a thousand.
    let head = first.text.bytes().take_while(u8::is_ascii_digit).count();
    let lost_thousand = is_misread_number(number.text) && head == 3;
    number.span != last.span
        && names_something(name.map(|word| word.text))
        && !lost_thousand
        && (number.span != first.span || is_small_or_no_price(first.text))
}

/// Whether a number from one upwards stands at the end of the name, in its span: "Agua 1.5 | 20.00".
fn is_doubtful_size(label: &[Word], amounts: &[(Money, Word)]) -> bool {
    let [(_, inner), (_, amount)] = amounts else {
        return false;
    };
    let in_name = label.last().is_some_and(|last| last.span == inner.span);
    in_name && inner.span != amount.span && !has_cents(inner.text)
}

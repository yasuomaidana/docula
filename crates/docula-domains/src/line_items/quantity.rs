//! The number of pieces, or the weight, in front of a description.

use super::amount::{DecimalMark, Money, multiplies, parse_quantity};
use super::labels::{is_measure, names_something};
use super::leftovers::{Neighbour, judge};
use super::rows::Word;

/// A number at the start or the end of a label that may be a quantity.
#[derive(Debug, PartialEq)]
pub(super) struct Leading<'a> {
    pub value: Money,
    /// The label without it.
    pub name: Vec<Word<'a>>,
    /// A times sign says that it is one. Without that the number may be a part of the name, as in "7 Up", and
    /// only the unit price can tell.
    pub explicit: bool,
}

pub(super) fn is_times(word: &str) -> bool {
    matches!(word, "x" | "X" | "×")
}

/// The number in front of a label: `2 Leche`, `2 x Leche`, `2x Leche` or `2xLeche`, but not that of a size such as
/// `2X4` or `2XL`.
pub(super) fn leading<'a>(label: &[Word<'a>], mark: Option<DecimalMark>) -> Option<Leading<'a>> {
    let (first, rest) = label.split_first()?;
    let leading = if let Some(value) = parse_quantity(first.text, mark) {
        let explicit = rest.first().is_some_and(|word| is_times(word.text));
        let name = rest[usize::from(explicit)..].to_vec();
        Leading {
            value,
            name,
            explicit,
        }
    } else {
        let (count, name) = first.text.split_once(['x', 'X', '×'])?;
        let letters = name.chars().filter(|c| c.is_alphabetic()).count();
        if !name.is_empty() && letters < 3 {
            return None;
        }
        let name = Word {
            text: name,
            ..*first
        };
        let name = (!name.text.is_empty()).then_some(name);
        Leading {
            value: parse_quantity(count, mark)?,
            name: name.into_iter().chain(rest.iter().copied()).collect(),
            // "3X Camiseta" is a size as well.
            explicit: !first.text.contains('X'),
        }
    };
    let bare = leading.explicit || first.text.contains('X');
    let starts_with_digit = |word: &Word| word.text.starts_with(|c: char| c.is_ascii_digit());
    let is_size = bare && leading.name.first().is_some_and(starts_with_digit);
    (!is_size && names_something(leading.name.iter().map(|word| word.text))).then_some(leading)
}

/// The name and the quantity of `Pan 3 x`, with the unit price taken off.
pub(super) fn trailing<'a>(label: &[Word<'a>], mark: Option<DecimalMark>) -> Option<Leading<'a>> {
    let (last, name) = label.split_last()?;
    let value = parse_quantity(last.text, mark)?;
    // "1 234 x" is not 234.
    if name
        .last()
        .is_some_and(|word| judge(word.text) != Neighbour::Harmless)
    {
        return None;
    }
    Some(Leading {
        value,
        name: name.to_vec(),
        explicit: true,
    })
}

/// The quantity of a row that says nothing but how a price comes about: `2 x`, `2x` or `0.350 kg x`, with the
/// amounts taken off.
pub(super) fn of_price_line(
    label: &[Word],
    after_times: bool,
    mark: Option<DecimalMark>,
) -> Option<Money> {
    let number = match label {
        [number] if after_times => number.text,
        [number] => number.text.strip_suffix(['x', 'X', '×'])?,
        [number, measure] if after_times && is_measure(measure.text) => number.text,
        _ => return None,
    };
    parse_quantity(number, mark)
}

/// Whether quantity x unit price = amount says that the three belong together. One piece says nothing, because
/// its amount only repeats the unit price, and neither does an amount of zero.
pub(super) fn confirms(quantity: Money, unit: Money, amount: Money) -> bool {
    Money::from_whole(1) != Ok(quantity)
        && amount.value() != 0
        && multiplies(Some(quantity), unit, amount)
}

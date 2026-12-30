//! Which of the numbers that look like a card number are censored for sure, in doubt, or not at all.
//!
//! A leaked card number is far worse than a censored article number. So only one kind of number is not censored: a
//! sure article number in front of its article, see [`is_article`].

use regex::Regex;
use std::ops::{Range, RangeInclusive};
use std::sync::LazyLock;

const CARD_LENGTHS: RangeInclusive<usize> = 13..=19;

/// The number and the word behind it, in a line that begins with thirteen digits.
static ARTICLE_LINE: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^\s*([0-9]{13})\s+\p{Alphabetic}{3}"));

/// Words and dates that stand beside the number of a card.
static BESIDE_CARDS: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?ix) card | kart | carte | tarjeta | cr[eé]dit | d[eé]bit | visa | master | maestro | amex | american
        | discover | diners | unionpay | \b(?:jcb|pan|cvv|cvc|exp|ec|vto|vence|valid|auth|aut)\b
        | \b[0-9]{2}\s?/\s?[0-9]{2}\b",
    )
});

/// The first digits of payment cards.
static CARD_PREFIX: LazyLock<Regex> = LazyLock::new(|| regex(r"^(?:[3-6]|2[2-7])"));

/// An amount with cents at the end of a line, perhaps with a tax letter or a currency behind it.
static PRICE_AT_END: LazyLock<Regex> =
    LazyLock::new(|| regex(r"[0-9][.,][0-9]{2}\s*(?:[A-Z]{1,3}|\p{Currency_Symbol})?\s*$"));

/// Three to six digits at the end of a text that are not the end of an amount, a date or a time.
static DIGITS_AT_END: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?:^|[^0-9.,/:])(?:[0-9][ -]*){3,6}$"));

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("static regex is valid")
}

/// Whether the number at `found` in `text` is surely an article number (EAN-13) and no card number. All of this must
/// hold:
/// - it is one group of 13 digits at the start of the text, and a word follows it directly;
/// - its check digit is that of an EAN-13, and it fails the check of card numbers;
/// - nothing beside it speaks of a card, such as `VISA` or `12/27`;
/// - when it begins like a card number (22 to 27, or 3 to 6), the line ends with a price.
pub(crate) fn is_article(text: &str, found: &Range<usize>) -> bool {
    let line = ARTICLE_LINE.captures(text);
    let Some(number) = line.and_then(|line| line.get(1)) else {
        return false;
    };
    let digits = number.as_str();
    number.range() == *found
        && is_ean(digits)
        && !passes_luhn(digits)
        && !BESIDE_CARDS.is_match(text)
        && (!CARD_PREFIX.is_match(digits) || PRICE_AT_END.is_match(text))
}

/// Whether the text that begins with a number holds a sure card number there: some of its first groups have together
/// the length of a card number and pass its check. A number that begins with an EAN-13 is never sure.
pub(crate) fn is_sure_card(text: &str) -> bool {
    let is_part = |c: &char| c.is_ascii_digit() || matches!(c, ' ' | '-');
    let run: String = text.chars().take_while(is_part).collect();
    let mut groups = run.split([' ', '-']);
    let mut digits = groups.next().unwrap_or_default().to_string();
    let begins_with_ean = is_ean(&digits);
    let is_card = |digits: &str| CARD_LENGTHS.contains(&digits.len()) && passes_luhn(digits);
    !begins_with_ean
        && (is_card(&digits)
            || groups.any(|group| {
                digits.push_str(group);
                is_card(&digits)
            }))
}

/// Whether the text ends with digits that could be the first part of a card number cut in two.
pub(crate) fn may_begin_a_card(text: &str) -> bool {
    DIGITS_AT_END.is_match(text.trim_end())
}

/// The check digit of card numbers: counted from the end, every second digit is doubled.
fn passes_luhn(digits: &str) -> bool {
    let doubled = |d: u32| if d > 4 { 2 * d - 9 } else { 2 * d };
    weighted_sum(digits, doubled).is_multiple_of(10)
}

/// The check digit of EAN-13: counted from the end, every second digit counts three times.
fn is_ean(digits: &str) -> bool {
    digits.len() == 13 && weighted_sum(digits, |d| 3 * d).is_multiple_of(10)
}

fn weighted_sum(digits: &str, weigh: impl Fn(u32) -> u32) -> u32 {
    let from_end = digits.chars().rev().filter_map(|c| c.to_digit(10));
    from_end
        .enumerate()
        .map(|(i, d)| if i % 2 == 1 { weigh(d) } else { d })
        .sum()
}

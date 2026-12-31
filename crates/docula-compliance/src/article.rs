//! Which lines begin with a sure article number (EAN-13) and hold no digit that could belong to a card.
//!
//! The default card pattern censors every line with 13 digits or more. [`is_article_line`] takes back a line only when
//! all its digits are explained: as the article number, quantities and sizes, and prices.

use crate::card::{CARD_PREFIX, is_ean, passes_luhn};
use regex::Regex;
use std::sync::LazyLock;

/// More digits than these are no quantities and sizes any more.
const MAX_LOOSE_DIGITS: usize = 8;
/// The price of one piece, a discount and the sum.
const MAX_PRICES: usize = 3;

/// The name of a kind of payment card, in any part of the line.
static CARD_NAME: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?ix)(?:\b|[0-9])(?: cards? | [a-z]*karten?(?:zahlung|nummer)? | girocard | carte | tarjetas? | (?:cr[eé]dit|d[eé]bit)\w*
        | visa(?:\s?electron)? | master | master\s?card | maestro | amex | american\s?express | discover | diners | unionpay | jcb
        | carnet | tdc | cvv | cvc | ec )(?:\b|[0-9])",
    )
});

/// What else stands in the line of a payment. These words are in the names of articles too, so they do not always count.
static PAYMENT: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?ix)\b(?: total | summe | betrag | gezahlt | efectivo | cargo | compra | venta | pago | importe | titular | aprobad\w* | autoriz\w* | auth | aut | exp
        | vto | vence | valid | [0-9]{1,2}\s?/\s?(?:20)?[0-9]{2} )\b",
    )
});

/// An amount with cents, perhaps with a sign, a currency or a tax letter directly at it.
static PRICE: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"^[-+(]?\p{Currency_Symbol}?(?:[0-9]{1,4}|[0-9]{1,2},[0-9]{3})[.,][0-9]{2}\p{Currency_Symbol}?[A-Z*)-]?$",
    )
});

/// An amount with thousands or a weight, such as `1.000`, `12,999.00` or `0.350`, or a number with one decimal.
static AMOUNT: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"^(?:[0-9]{1,2}(?:[.,][0-9]{3})+(?:[.,][0-9]{1,2})?|[0-9]{1,3}[.,][0-9])$")
});

/// A number of pieces, a size or a discount: `2`, `x2`, `12/24`, `0.350`, `50%`, `-10%`.
static QUANTITY: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^(?:[(x*#]?[0-9]{1,3}(?:[.,/x*][0-9]{1,3})?[)x*%.,]?|-[0-9]{1,2}%)$"));

/// A word with a few digits in it, such as `7UP` or `600ML`.
static WORD_WITH_DIGITS: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^[^0-9]*[0-9]{1,4}(?:[^0-9]+[0-9]{1,4})*[^0-9]*$"));

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("static regex is valid")
}

/// Whether the text speaks of a payment card.
pub(crate) fn names_a_card(text: &str) -> bool {
    CARD_NAME.is_match(text)
}

/// Whether the digits of this word are an amount with cents.
pub(crate) fn is_price(word: &str) -> bool {
    PRICE.is_match(word)
}

/// Whether this word is an amount with thousands or with one decimal.
pub(crate) fn is_amount(word: &str) -> bool {
    AMOUNT.is_match(word)
}

/// What the digits of a word behind the article number are.
enum Digits {
    None,
    /// How many digits a quantity or a size has, and whether letters belong to it.
    Few(usize, bool),
    Price,
}

/// `None` when nothing explains the digits.
fn explain(word: &str) -> Option<Digits> {
    let digits = word.chars().filter(|c| c.is_numeric()).count();
    let has_letters = word.contains(char::is_alphabetic);
    if digits == 0 {
        Some(Digits::None)
    } else if PRICE.is_match(word) {
        Some(Digits::Price)
    } else if QUANTITY.is_match(word)
        || has_letters && digits <= 4 && WORD_WITH_DIGITS.is_match(word)
    {
        Some(Digits::Few(digits, has_letters && !QUANTITY.is_match(word)))
    } else {
        None
    }
}

/// Whether the line begins with a sure article number, and all other digits in it are quantities, sizes and prices.
///
/// - The number is one group of 13 digits with the check digit of an EAN-13. The name of the article follows, perhaps
///   behind a quantity of one or two digits.
/// - The line does not name a kind of card.
/// - When the number begins like that of a payment card, it fails the check of card numbers, no quantity follows it, a
///   price ends the line, and no word or date of a payment is in it.
/// - For any other number a price at the end is enough: no payment card begins so, and the check would say nothing.
///   Without a price it fails the check, and no word or date of a payment is in the line.
pub(crate) fn is_article_line(text: &str) -> bool {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return false;
    }
    let number = words.remove(0);
    if !is_ean(number) || names_a_card(text) {
        return false;
    }
    let is_like_card = CARD_PREFIX.is_match(number);
    if !is_like_card && words.first().is_some_and(|word| is_short_quantity(word)) {
        words.remove(0);
    }
    let is_no_card = if is_like_card {
        !passes_luhn(number) && ends_with_price(&words) && !PAYMENT.is_match(text)
    } else {
        ends_with_price(&words) || !passes_luhn(number) && !PAYMENT.is_match(text)
    };
    is_no_card && begins_with_name(&words) && are_digits_explained(&words)
}

fn is_short_quantity(word: &str) -> bool {
    let number = word.trim_end_matches(['x', 'X', '*']);
    (1..=2).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit())
}

/// A word with a letter, and at least two letters before the first price.
fn begins_with_name(words: &[&str]) -> bool {
    let name = words.iter().take_while(|word| !is_price(word));
    let letters = |word: &&str| word.chars().filter(|c| c.is_alphabetic()).count();
    words.first().is_some_and(|first| letters(first) > 0) && name.map(letters).sum::<usize>() >= 2
}

/// Whether the last digits of the line are a price. A tax letter or a currency may stand behind it.
fn ends_with_price(words: &[&str]) -> bool {
    let is_mark = |word: &&&str| word.chars().count() <= 3 && !word.contains(char::is_numeric);
    let last = words.iter().rev().find(|word| !is_mark(word));
    last.is_some_and(|word| is_price(word))
}

/// Groups of digits with nothing but blanks or signs between them could be the parts of a card number, so two loose
/// ones do not stand side by side.
fn are_digits_explained(words: &[&str]) -> bool {
    let (mut loose, mut prices, mut is_behind_number) = (0, 0, false);
    for word in words {
        match explain(word) {
            None => return false,
            Some(Digits::None) if !word.contains(char::is_alphanumeric) => {}
            Some(Digits::None) => is_behind_number = false,
            Some(Digits::Price) => prices += 1,
            Some(Digits::Few(..)) if is_behind_number => return false,
            Some(Digits::Few(digits, has_letters)) => {
                loose += digits;
                is_behind_number = !has_letters && !word.ends_with('%');
            }
        }
    }
    loose <= MAX_LOOSE_DIGITS && prices <= MAX_PRICES
}

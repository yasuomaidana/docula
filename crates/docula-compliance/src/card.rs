//! Which of the numbers that look like a card number are in doubt, and which digits could be the first part of one.
//!
//! A leaked card number is far worse than a censored article number. What is not censored at all is in `article`.

use crate::article::{is_price, names_a_card};
use regex::Regex;
use std::ops::RangeInclusive;
use std::sync::LazyLock;

const CARD_LENGTHS: RangeInclusive<usize> = 13..=19;

/// The first part of a card number of up to 19 digits, when the last 13 stand somewhere else. One or two digits are a
/// quantity.
const FIRST_PART: RangeInclusive<usize> = 3..=6;

/// A date or a time. With four digits in front of only two others it must begin with a year.
static DATE: LazyLock<Regex> = LazyLock::new(|| {
    let date = r"^(?:(?:[0-9]{1,2}|(?:19|20)[0-9]{2})[./:-][0-9]{2}|[0-9]{1,4}[./:-][0-9]{2}[./:-][0-9]{2,4})$";
    Regex::new(date).expect("static regex is valid")
});

/// An amount with thousands or a weight, such as `1.000`, `12,999.00` or `0.350`, or a number with one decimal.
static AMOUNT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[0-9]{1,2}(?:[.,][0-9]{3})+(?:[.,][0-9]{1,2})?|[0-9]{1,3}[.,][0-9])$")
        .expect("static regex is valid")
});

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

/// Whether what follows this text can be the rest of a card number: the text names a kind of card, or ends with digits
/// that could be the first part. Signs and the name of a card may stand behind them.
pub(crate) fn may_begin_a_card(text: &str) -> bool {
    names_a_card(text) || ends_with_first_part(text)
}

fn ends_with_first_part(text: &str) -> bool {
    let mut digits = 0;
    for word in text.split_whitespace().rev() {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        if is_price(word) || DATE.is_match(word) || AMOUNT.is_match(word) {
            return false;
        }
        let groups = word.rsplit(|c: char| !c.is_alphanumeric());
        for group in groups.filter(|group| !group.is_empty()) {
            let at_end = group.chars().rev().take_while(char::is_ascii_digit).count();
            digits += at_end;
            if FIRST_PART.contains(&digits) {
                return true;
            }
            if at_end < group.len() {
                return false;
            }
        }
    }
    false
}

/// The check digit of card numbers: counted from the end, every second digit is doubled.
pub(crate) fn passes_luhn(digits: &str) -> bool {
    let doubled = |d: u32| if d > 4 { 2 * d - 9 } else { 2 * d };
    weighted_sum(digits, doubled).is_multiple_of(10)
}

/// 13 digits with the check digit of EAN-13: counted from the end, every second digit counts three times.
pub(crate) fn is_ean(text: &str) -> bool {
    text.len() == 13
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && weighted_sum(text, |d| 3 * d).is_multiple_of(10)
}

fn weighted_sum(digits: &str, weigh: impl Fn(u32) -> u32) -> u32 {
    let from_end = digits.chars().rev().filter_map(|c| c.to_digit(10));
    from_end
        .enumerate()
        .map(|(i, d)| if i % 2 == 1 { weigh(d) } else { d })
        .sum()
}

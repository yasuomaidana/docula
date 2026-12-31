//! Which of the numbers that look like a card number are in doubt, and which digits could be the first part of one.
//!
//! A leaked card number is far worse than a censored article number. What is not censored at all is in `article`.

use crate::article::{is_amount, is_article_line, is_price, names_a_card};
use crate::digits::{Edges, Group, Link, groups};
use crate::finder::is_card_number;
use regex::Regex;
use std::ops::{Range, RangeInclusive};
use std::sync::LazyLock;

pub(crate) const CARD_LENGTHS: RangeInclusive<usize> = 13..=19;

/// The first part of a card number of up to 19 digits, when the last 13 stand somewhere else. One or two digits are a
/// quantity.
const FIRST_PART: RangeInclusive<usize> = 3..=6;

/// The digits of a size, such as `600ML` or `1500ML`.
const MAX_SIZE: usize = 4;

/// The first digits of payment cards.
pub(crate) static CARD_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[3-6]|2[2-7])").expect("static regex is valid"));

/// A date or a time. With four digits in front of only two others it must begin with a year.
static DATE: LazyLock<Regex> = LazyLock::new(|| {
    let date = r"^(?:(?:[0-9]{1,2}|(?:19|20)[0-9]{2})[./:-][0-9]{2}|[0-9]{1,4}[./:-][0-9]{2}[./:-][0-9]{2,4})$";
    Regex::new(date).expect("static regex is valid")
});

pub(crate) fn is_date(word: &str) -> bool {
    DATE.is_match(word)
}

/// Where a sure card number stands in the text that begins with a number: some of its first groups have together the
/// length of a card number and pass its check. A number that begins with an EAN-13 is never sure.
pub(crate) fn sure_card(text: &str) -> Option<Range<usize>> {
    let groups = groups(text, Edges::Letters);
    let mut digits = String::new();
    for group in &groups {
        let is_linked = matches!(group.link, Some(Link::Blank | Link::Dash));
        if !digits.is_empty() && !is_linked || group.misread > 0 {
            return None;
        }
        digits += &group.digits;
        if is_ean(&digits) && group.link.is_none() {
            return None;
        }
        if CARD_LENGTHS.contains(&digits.len()) && passes_luhn(&digits) {
            return Some(groups[0].range.start..group.range.end);
        }
    }
    None
}

/// Whether the last digits of `before`, one to six of them, and this article number are a card number together. Words
/// may stand between them. Sizes such as `600ML` and all digits in the line of an article do not count.
fn completes_a_card(before: &str, number: &str) -> bool {
    let groups = groups(before, Edges::Letters);
    let is_size = |group: &Group| {
        let behind = before[group.range.end..].chars().next();
        group.digits.len() <= MAX_SIZE && behind.is_some_and(char::is_alphabetic)
    };
    let last = groups.last().filter(|group| !is_size(group));
    last.is_some_and(|group| {
        group.digits.len() <= *FIRST_PART.end()
            && is_card_number(&format!("{}{number}", group.digits))
            && !is_article_line(before)
    })
}

/// Whether what follows this text can be the rest of a card number: the text names a kind of card, or ends with digits
/// that could be the first part. Signs and the name of a card may stand behind them. `next` is the line of an article.
pub(crate) fn may_begin_a_card(text: &str, next: &str) -> bool {
    let number = next.split_whitespace().next().unwrap_or_default();
    names_a_card(text) || ends_with_first_part(text) || completes_a_card(text, number)
}

fn ends_with_first_part(text: &str) -> bool {
    let mut digits = 0;
    for word in text.split_whitespace().rev() {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        if is_price(word) || is_date(word) || is_amount(word) {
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

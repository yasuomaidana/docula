//! Numbers in the links of an optical code, which are times and ids more often than cards.

use crate::article::names_a_card;
use crate::card::{CARD_LENGTHS, CARD_PREFIX, passes_luhn};
use crate::finder::is_card_number;
use std::ops::Range;

/// The text with `x` for each digit of the numbers in links that are no card numbers. It is as long as before.
///
/// Only a number in one piece is left out, with no other number beside it and in a line without the name of a card.
pub(super) fn hide_numbers(text: &str) -> String {
    let mut seen = String::with_capacity(text.len());
    for line in text.split_inclusive(['\n', '\r']) {
        let is_named = names_a_card(line);
        let mut done = 0;
        let hidden = numbers(line)
            .filter(|number| !is_named && is_in_link(line, number) && is_no_card(line, number));
        for number in hidden {
            seen += &line[done..number.start];
            seen.extend(number.clone().map(|_| 'x'));
            done = number.end;
        }
        seen += &line[done..];
    }
    seen
}

/// Where digits stand without anything between them.
fn numbers(line: &str) -> impl Iterator<Item = Range<usize>> {
    let mut end = 0;
    std::iter::from_fn(move || {
        let start = end + line[end..].find(|c: char| c.is_ascii_digit())?;
        let length = line[start..].find(|c: char| !c.is_ascii_digit());
        end = length.map_or(line.len(), |length| start + length);
        Some(start..end)
    })
}

fn is_in_link(line: &str, number: &Range<usize>) -> bool {
    let word = line[..number.start].rsplit(char::is_whitespace).next();
    word.is_some_and(|word| word.contains("://"))
}

fn is_no_card(line: &str, number: &Range<usize>) -> bool {
    let (before, digits) = (&line[..number.start], &line[number.clone()]);
    let next_to = |c: Option<char>| c.is_some_and(char::is_numeric);
    let is_beside_digits = next_to(before.chars().rfind(|c| c.is_alphanumeric()))
        || next_to(line[number.end..].chars().find(|c| c.is_alphanumeric()));
    // Two digits behind a `%` are a character.
    let is_encoded = before.ends_with('%');
    CARD_LENGTHS.contains(&digits.len())
        && !is_beside_digits
        && !is_encoded
        && !(passes_luhn(digits) && begins_like_a_card(digits))
}

/// Also like the cards of rare issuers with 15 digits: UATP and old JCB.
fn begins_like_a_card(digits: &str) -> bool {
    is_card_number(digits)
        || CARD_PREFIX.is_match(digits)
        || digits.len() == 15 && (digits.starts_with('1') || digits.starts_with("2131"))
}

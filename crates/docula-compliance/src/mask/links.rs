//! Numbers in the links of an optical code, which are times and ids more often than cards.

use crate::article::names_a_card;
use crate::card::{CARD_LENGTHS, CARD_PREFIX, passes_luhn};
use std::ops::Range;

/// The text with `x` for each digit of the numbers in links that are no card numbers. It is as long as before.
///
/// Only a number in one piece is left out, with no other number beside it and in a line without the name of a card.
pub(super) fn hide_numbers(text: &str) -> String {
    let mut seen = String::with_capacity(text.len());
    for line in text.split_inclusive(['\n', '\r']) {
        let is_named = names_a_card(line);
        for word in line.split_inclusive(char::is_whitespace) {
            let mut done = 0;
            if word.contains("://") && !is_named {
                for number in numbers(word).filter(|number| is_no_card(word, number)) {
                    seen += &word[done..number.start];
                    seen.extend(number.clone().map(|_| 'x'));
                    done = number.end;
                }
            }
            seen += &word[done..];
        }
    }
    seen
}

/// Where digits stand without anything between them.
fn numbers(word: &str) -> impl Iterator<Item = Range<usize>> {
    let mut end = 0;
    std::iter::from_fn(move || {
        let start = end + word[end..].find(|c: char| c.is_ascii_digit())?;
        let length = word[start..].find(|c: char| !c.is_ascii_digit());
        end = length.map_or(word.len(), |length| start + length);
        Some(start..end)
    })
}

fn is_no_card(word: &str, number: &Range<usize>) -> bool {
    let (before, digits) = (&word[..number.start], &word[number.clone()]);
    let next_to = |c: Option<char>| c.is_some_and(char::is_numeric);
    let is_beside_digits = next_to(before.chars().rfind(|c| c.is_alphanumeric()))
        || next_to(word[number.end..].chars().find(|c| c.is_alphanumeric()));
    // Two digits behind a `%` are a character.
    let is_encoded = before.ends_with('%');
    CARD_LENGTHS.contains(&digits.len())
        && !is_beside_digits
        && !is_encoded
        && !(passes_luhn(digits) && begins_like_a_card(digits))
}

/// Also like the cards of rare issuers with 15 digits: UATP and old JCB.
fn begins_like_a_card(digits: &str) -> bool {
    CARD_PREFIX.is_match(digits)
        || digits.len() == 15 && (digits.starts_with('1') || digits.starts_with("2131"))
}

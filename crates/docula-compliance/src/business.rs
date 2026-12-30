//! Numbers that a business needs and that can look like a card number: the UUID of an invoice, the IBAN and the CLABE.

use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("static regex is valid")
}

static UUID: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b")
});

/// An IBAN in one piece or in groups of four.
pub(crate) static IBAN: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"\b[A-Z]{2}[0-9]{2}(?:[A-Z0-9]{11,30}|(?:\s[A-Z0-9]{4}){2,7}(?:\s[A-Z0-9]{1,3})?)\b")
});

static CLABE_NAME: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)\b(?:clabe|interbancaria)(?:\b|[0-9])"));

/// Where a UUID stands in the text. One without any letter is none.
pub(crate) fn uuids(text: &str) -> Vec<Range<usize>> {
    let found = UUID.find_iter(text);
    found
        .filter(|uuid| uuid.as_str().contains(char::is_alphabetic))
        .map(|uuid| uuid.range())
        .collect()
}

/// Where an IBAN with the right check digits stands in the text.
pub(crate) fn ibans(text: &str) -> Vec<Range<usize>> {
    let found = IBAN.find_iter(text);
    found
        .filter(|iban| passes_iban_check(iban.as_str()))
        .map(|iban| iban.range())
        .collect()
}

/// The first four characters go to the end, letters count from 10, and the rest of the division by 97 is 1.
pub(crate) fn passes_iban_check(iban: &str) -> bool {
    let values: Vec<u32> = iban.chars().filter_map(|c| c.to_digit(36)).collect();
    let (start, account) = values.split_at(4);
    let shift = |rest: u32, &value: &u32| (rest * if value > 9 { 100 } else { 10 } + value) % 97;
    account.iter().chain(start).fold(0, shift) == 1
}

/// Whether the text speaks of a CLABE.
pub(crate) fn names_a_clabe(text: &str) -> bool {
    CLABE_NAME.is_match(text)
}

/// Whether these digits can be a CLABE, the number of a Mexican bank account: 18 with the right check digit.
pub(crate) fn is_clabe(digits: &str) -> bool {
    let values = digits.chars().filter_map(|c| c.to_digit(10));
    let sum: u32 = values
        .take(17)
        .zip([3, 7, 1].iter().cycle())
        .map(|(digit, weight)| digit * weight % 10)
        .sum();
    let check = char::from_digit((10 - sum % 10) % 10, 10);
    digits.len() == 18 && digits.chars().last() == check
}

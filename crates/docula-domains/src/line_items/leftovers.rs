//! What stands around a readable amount. A row with an amount is only read when each word of its label is understood,
//! because a part of the amount may be among them. Rows without a readable amount are judged in `harmless`.

use super::amount::{CURRENCIES, is_currency};
use super::harmless::{is_masked_card, shows_card};
use super::labels::is_size;
use super::rows::Word;

/// What a word beside an amount can do to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Neighbour {
    /// Nothing: a word, a rate or a size.
    Harmless,
    /// It ends in digits, or in letters read for digits, that may be the start of the amount: `1 234.50`.
    MayBeDigits,
    /// It holds a sign, a bracket or something unknown.
    Unknown,
}

pub(super) const SIGNS: [char; 5] = ['$', '€', '£', '¥', '¢'];
const DASHES: [char; 4] = ['-', '–', '—', '−'];
/// Separators inside a number.
const SEPARATORS: [char; 4] = ['.', ',', '\'', '’'];

/// The digit that a character is or looks like.
pub(super) fn digit(c: char) -> Option<u8> {
    match c {
        '0'..='9' => u8::try_from(c).ok(),
        'o' | 'O' => Some(b'0'),
        'i' | 'I' | 'l' | '|' | '!' => Some(b'1'),
        'z' | 'Z' => Some(b'2'),
        's' | 'S' => Some(b'5'),
        'B' => Some(b'8'),
        _ => None,
    }
}

fn has_digit(word: &str) -> bool {
    word.contains(|c: char| c.is_ascii_digit())
}

/// `16%`, `(16%)` or `IVA16%`.
pub(super) fn is_rate(word: &str) -> bool {
    word.trim_end_matches([')', ':']).ends_with('%') && !word.contains(DASHES)
}

/// Marks that only fill the space between a label and its amount: `:` or `....`. Any other single mark may be a part
/// of the amount.
pub(super) fn is_leader(word: &str) -> bool {
    word == ":" || word.len() > 1 && word.chars().all(|c| ".:=_·…*".contains(c))
}

/// Judges a word of a label by its last characters, those next to the amount.
pub(super) fn judge(word: &str) -> Neighbour {
    let letters: String = word.chars().filter(|c| c.is_alphabetic()).collect();
    let is_code = CURRENCIES
        .iter()
        .any(|code| letters.eq_ignore_ascii_case(code));
    let ends_well = word.ends_with(|c: char| c.is_alphanumeric() || ".:)%*\"!?".contains(c));
    let number_after_colon = word.rsplit_once(':').is_some_and(|(_, end)| has_digit(end));
    let signed_number = letters.is_empty()
        && word.starts_with(|c| c == '(' || DASHES.contains(&c))
        && !is_rate(word);
    if word.contains(SIGNS) || is_code || !ends_well || number_after_colon || signed_number {
        return Neighbour::Unknown;
    }
    if is_rate(word) || is_size(word) {
        return Neighbour::Harmless;
    }
    let core = word.trim_end_matches(|c: char| !c.is_alphanumeric());
    let looks_like_digits = core
        .chars()
        .all(|c| digit(c).is_some() || SEPARATORS.contains(&c));
    let may_be_digits = looks_like_digits
        || core.ends_with(|c: char| c.is_ascii_digit())
        || letters.chars().count() == 1;
    match (may_be_digits, letters.is_empty() && !has_digit(word)) {
        (_, true) => Neighbour::Unknown,
        (true, _) => Neighbour::MayBeDigits,
        _ => Neighbour::Harmless,
    }
}

/// Whether a word is nothing but letters that look like digits: `l`, `ll` or `I`.
pub(super) fn is_misread_number(word: &str) -> bool {
    !has_digit(word) && word.chars().all(|c| digit(c).is_some())
}

/// Whether the label of a summary row holds something beside whole words, rates, leaders and the end of a card number.
/// Which words it may hold is decided by [`classify`](super::labels::classify). Amounts are judged elsewhere.
pub(super) fn has_unknown(label: &[Word], is_amount: impl Fn(&str) -> bool) -> bool {
    let shows_card = shows_card(label);
    label.iter().enumerate().any(|(i, word)| {
        let is_percentage = label
            .get(i + 1)
            .is_some_and(|next| next.text.starts_with('%'));
        let understood = is_leader(word.text)
            || is_currency(word.text)
            || is_percentage
            || is_amount(word.text)
            || is_whole_word(word.text)
            || shows_card && is_masked_card(word.text)
            || is_rate(word.text);
        !understood
    })
}

/// A word without digits and without a dash or a bracket at either end: `Total:` or `I.V.A.`
fn is_whole_word(word: &str) -> bool {
    let core = word.trim_end_matches(['.', ':', '*']);
    core.starts_with(char::is_alphabetic)
        && core.ends_with(char::is_alphabetic)
        && core.chars().all(|c| c.is_alphabetic() || ".-/".contains(c))
}

/// Whether a cell starts or ends with a single dash, also in brackets, which may be the minus of an amount. A run of
/// dashes is a rule.
pub(super) fn sign_beside_cell(words: &[Word]) -> bool {
    let core = |word: &Word<'_>| -> Vec<char> {
        let core = word.text.trim_matches(['(', ')', ':', '.', '*']);
        core.chars().collect()
    };
    let is_dash = |c: &char| DASHES.contains(c);
    let starts = |cell: &[Word]| match cell.first().map(core).as_deref() {
        Some([first, rest @ ..]) => is_dash(first) && !rest.first().is_some_and(is_dash),
        _ => false,
    };
    let ends = |cell: &[Word]| match cell.last().map(core).as_deref() {
        Some([rest @ .., last]) => is_dash(last) && !rest.last().is_some_and(is_dash),
        _ => false,
    };
    let has_text = |word: &Word| word.text.contains(char::is_alphanumeric);
    words.iter().any(has_text)
        && words
            .chunk_by(|a, b| a.span == b.span)
            .any(|cell| starts(cell) || ends(cell))
}

#[cfg(test)]
mod tests {
    use super::Neighbour::{Harmless, MayBeDigits, Unknown};
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case::word("Laptop", Harmless)]
    #[case::label("Total:", Harmless)]
    #[case::rate("(16%):", Harmless)]
    #[case::size("600ml", Harmless)]
    #[case::group("1", MayBeDigits)]
    #[case::name_with_a_number("nr.2", MayBeDigits)]
    #[case::letters("1l", MayBeDigits)]
    #[case::one_letter("C", MayBeDigits)]
    #[case::apostrophe("1'", Unknown)]
    #[case::group_joined_to_the_label("TOTAL:1", Unknown)]
    #[case::signed_group("$1", Unknown)]
    #[case::minus("-", Unknown)]
    #[case::minus_and_code("-EUR", Unknown)]
    #[case::code_in_brackets("(MXN)", Unknown)]
    #[case::lone_point(".", Unknown)]
    fn judges_the_word_before_an_amount(#[case] word: &str, #[case] expected: Neighbour) {
        assert_eq!(judge(word), expected);
    }
}

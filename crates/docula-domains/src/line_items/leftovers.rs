//! Characters around an amount that the other rules do not account for. A row with an amount is only read when
//! there are none, because a part of the amount may be among them.

use super::amount::{CURRENCIES, is_currency};
use super::labels::is_size;
use super::printed_ids::find_date;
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

const SIGNS: [char; 3] = ['$', '€', '£'];
/// Separators inside a number.
const SEPARATORS: [char; 4] = ['.', ',', '\'', '’'];

/// The digit that a character is or looks like.
fn digit(c: char) -> Option<u8> {
    match c {
        '0'..='9' => u8::try_from(c).ok(),
        'o' | 'O' => Some(b'0'),
        'i' | 'I' | 'l' | '|' | '!' => Some(b'1'),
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
    word.trim_end_matches([')', ':']).ends_with('%')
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
    let signed_number =
        letters.is_empty() && word.starts_with(['-', '–', '—', '−', '(']) && !is_rate(word);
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

/// Whether the label of a summary row holds something beside words, rates and leaders. Amounts are judged elsewhere.
pub(super) fn has_unknown(label: &[Word], is_amount: impl Fn(&str) -> bool) -> bool {
    label.iter().enumerate().any(|(i, word)| {
        let is_percentage = label
            .get(i + 1)
            .is_some_and(|next| next.text.starts_with('%'));
        let understood = is_leader(word.text)
            || is_currency(word.text)
            || is_percentage
            || is_amount(word.text)
            || word.text.contains(char::is_alphabetic) && judge(word.text) == Neighbour::Harmless
            || is_rate(word.text);
        !understood
    })
}

/// Whether a row without a readable amount shows one that was not read: `7.O0`, `(5.00)`, `7.00 IVA`, `$7`.
pub(super) fn holds_amount(words: &[Word]) -> bool {
    words.iter().enumerate().any(|(i, word)| {
        let beside = |i: Option<usize>| i.and_then(|i| words.get(i)).map_or("", |word| word.text);
        let next = beside(Some(i + 1));
        let has_currency =
            word.text.contains(SIGNS) || is_currency(next) || is_currency(beside(i.checked_sub(1)));
        // A rate, or the cents of an amount in words: "CINCO PESOS 00/100 M.N."
        let is_other =
            word.text.contains('%') || next.starts_with('%') || word.text.contains("/100");
        has_digit(word.text)
            && !is_other
            && find_date(word.text).is_none()
            && (has_currency || has_amount_shape(word.text))
    })
}

/// Whether the last cell of a row is a price without decimals beside a name: `Queso | 7`. The number of a phone or
/// a till has the same form, so the caller has to know the label.
pub(super) fn ends_in_whole_price(words: &[Word]) -> bool {
    let Some(last) = words.last() else {
        return false;
    };
    let start = words.partition_point(|word| word.span != last.span);
    let (name, cell) = words.split_at(start);
    let is_number = |word: &Word| {
        let digits = |c: char| digit(c).is_some() || SEPARATORS.contains(&c);
        has_digit(word.text) && word.text.chars().all(digits)
    };
    // `442 555 0100` is a phone, `1 234` may be a price.
    let groups = cell
        .iter()
        .skip(1)
        .all(|word| matches!(word.text.len(), 2 | 3));
    let length: usize = cell.iter().map(|word| word.text.len()).sum();
    let from_zero = last.text.starts_with('0') && !last.text.contains(SEPARATORS);
    name.iter()
        .any(|word| word.text.contains(char::is_alphabetic))
        && cell.iter().all(is_number)
        && groups
        && length <= if cell.len() == 1 { 4 } else { 6 }
        && !from_zero
}

/// Whether some part of a word is written like an amount: `1.234,50`, `7.O0` or the thousand `1,234`.
fn has_amount_shape(word: &str) -> bool {
    let runs = word.split(|c: char| digit(c).is_none() && !SEPARATORS.contains(&c));
    runs.filter(|run| has_digit(run)).any(|run| {
        let from_digit = run.trim_start_matches(|c: char| !c.is_ascii_digit());
        is_amount_shape(run) || is_amount_shape(from_digit)
    })
}

fn is_amount_shape(run: &str) -> bool {
    let run = run.trim_end_matches(SEPARATORS);
    let parts: Vec<usize> = run.split(SEPARATORS).map(str::len).collect();
    let [first, middle @ .., last] = parts.as_slice() else {
        return false;
    };
    let grouped = middle.iter().all(|group| *group == 3);
    let first_fits = *first > 0 && (middle.is_empty() || *first <= 3);
    grouped && first_fits && (*last == 2 || *last == 3 && *first <= 3)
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

    #[rstest]
    #[case("1.234,50", true)]
    #[case("(5.00)", true)]
    #[case("Queso7.00", true)]
    #[case("l,234", true)]
    #[case("No.12.50", true)]
    #[case("442.555.0100", false)]
    #[case("14.03.26", false)]
    #[case("25.14788", false)]
    #[case("76000", false)]
    #[case("www.tienda24.com", false)]
    fn knows_the_shape_of_an_amount(#[case] word: &str, #[case] expected: bool) {
        assert_eq!(has_amount_shape(word), expected);
    }
}

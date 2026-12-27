//! Dates, times and receipt numbers.

use super::rows::Word;

/// Words that introduce the number of a receipt or invoice, compared in lower case.
const FOLIO_WORDS: [&str; 6] = [
    "folio", "folio:", "factura", "factura:", "ticket", "ticket:",
];

/// The date at the start of a word: three numbers separated by the same `/`, `-` or `.`.
pub(super) fn find_date(word: &str) -> Option<&str> {
    let separator = word.chars().find(|c| !c.is_ascii_digit())?;
    if !matches!(separator, '/' | '-' | '.') {
        return None;
    }
    let is_part = |c: char| c.is_ascii_digit() || c == separator;
    let mut parts = 0;
    let mut end = 0;
    for part in word.split(separator).take(3) {
        let digits = part.chars().take_while(char::is_ascii_digit).count();
        if !matches!(digits, 1 | 2 | 4) {
            return None;
        }
        parts += 1;
        end += digits + usize::from(parts > 1);
    }
    let date = word.get(..end)?;
    let followed_by_more = word[end..].starts_with(separator);
    (parts == 3 && !followed_by_more && date.chars().all(is_part)).then_some(date)
}

pub(super) fn find_folio<'a>(label: &[Word<'a>]) -> Option<&'a str> {
    let word = label
        .iter()
        .position(|word| FOLIO_WORDS.contains(&word.text.to_lowercase().as_str()))?;
    let value = label.get(word + 1)?.text;
    value
        .contains(|c: char| c.is_ascii_digit())
        .then_some(value)
}

/// A time of day such as `18:42` or `13:29:17`.
pub(super) fn is_time(word: &str) -> bool {
    let two_digits = |part: &str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit());
    let mut parts = word.split(':');
    let hours = parts.next().is_some_and(|part| {
        matches!(part.len(), 1 | 2) && part.bytes().all(|b| b.is_ascii_digit())
    });
    let mut rest = parts.peekable();
    hours && rest.peek().is_some() && rest.all(two_digits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("14/03/2026", Some("14/03/2026"))]
    #[case("30.07.2007/13:29:17", Some("30.07.2007"))]
    #[case("2-8-2025", Some("2-8-2025"))]
    #[case("401-789-8383", None)]
    #[case("12.50", None)]
    #[case("1.2.3.4", None)]
    #[case("A-004512", None)]
    #[case("13:29", None)]
    fn finds_dates(#[case] word: &str, #[case] expected: Option<&str>) {
        assert_eq!(find_date(word), expected);
    }

    #[rstest]
    #[case("18:42", true)]
    #[case("13:29:17", true)]
    #[case("18", false)]
    #[case("nr:8", false)]
    #[case("Caja:", false)]
    fn finds_times(#[case] word: &str, #[case] expected: bool) {
        assert_eq!(is_time(word), expected);
    }
}

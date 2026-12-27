//! Dates, times and receipt numbers.

use crate::line_items::labels::{Words, plain};
use crate::line_items::rows::Word;

/// Words that introduce the number of a receipt or invoice, compared in lower case.
const FOLIO_WORDS: [&str; 6] = [
    "folio", "folio:", "factura", "factura:", "ticket", "ticket:",
];

/// The date at the start of a word: three numbers separated by the same `/`, `-` or `.`.
pub(in crate::line_items) fn find_date(word: &str) -> Option<&str> {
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

pub(in crate::line_items) fn find_folio<'a>(label: &[Word<'a>]) -> Option<&'a str> {
    let word = label
        .iter()
        .position(|word| FOLIO_WORDS.contains(&word.text.to_lowercase().as_str()))?;
    let value = label.get(word + 1)?.text;
    value
        .contains(|c: char| c.is_ascii_digit())
        .then_some(value)
}

/// A date whose numbers can be a day, a month and a year.
pub(in crate::line_items) fn find_valid_date(word: &str) -> Option<&str> {
    let date = find_date(word)?;
    let numbers: Vec<u16> = date
        .split(['/', '-', '.'])
        .filter_map(|part| part.parse().ok())
        .collect();
    let fits = |day: u16, month: u16| (1..=31).contains(&day) && (1..=12).contains(&month);
    let [first, second, third] = *numbers else {
        return None;
    };
    let year_first = first > 1900 && fits(third, second);
    (year_first || fits(first, second) || fits(second, first)).then_some(date)
}

/// The names of months, whole or shortened, in Spanish, English, German and Dutch.
const MONTHS: Words = Words(
    "ene enero feb febrero mar marzo abr abril may mayo jun junio jul julio ago agosto sep sept septiembre oct \
    octubre nov noviembre dic diciembre jan january januar januari february februar februari march marz maart apr \
    april mai mei june juni july juli aug august augustus september october oktober okt november december dezember \
    dez dec",
);

/// The number of words of a date such as `14 de marzo de 2026`, `Mar 14, 2026` or `14-Mar-26`.
pub(in crate::line_items) fn date_in_words<'a>(
    words: impl Iterator<Item = &'a str>,
) -> Option<usize> {
    let is_number = |word: &str, lengths: [usize; 2]| {
        lengths.contains(&word.len()) && word.bytes().all(|b| b.is_ascii_digit())
    };
    let is_day = |word: &str| is_number(word, [1, 2]);
    let is_month = |word: &str| MONTHS.contains(&plain(word));
    let mut words = words.enumerate().peekable();
    let joined: Vec<&str> = words.peek()?.1.split(['-', '/']).collect();
    if let [day, month, year] = *joined {
        return (is_day(day) && is_month(month) && is_number(year, [2, 4])).then_some(1);
    }
    let mut parts = words
        .filter(|(_, word)| !matches!(*word, "de" | "del" | "of"))
        .map(|(i, word)| (i, word.trim_end_matches([',', '.'])));
    let (_, first) = parts.next()?;
    let (_, second) = parts.next()?;
    let (end, year) = parts.next()?;
    let day_and_month = is_day(first) && is_month(second) || is_month(first) && is_day(second);
    (day_and_month && is_number(year, [4, 4])).then_some(end + 1)
}

/// A time of day such as `18:42` or `13:29:17`.
pub(in crate::line_items) fn is_time(word: &str) -> bool {
    let is_part = |part: &str, limit: u8| {
        part.bytes().all(|b| b.is_ascii_digit()) && part.parse::<u8>().is_ok_and(|n| n < limit)
    };
    let mut parts = word.split(':');
    let hours = parts.next().is_some_and(|part| is_part(part, 24));
    let rest: Vec<&str> = parts.collect();
    hours
        && matches!(rest.len(), 1 | 2)
        && rest.iter().all(|part| part.len() == 2 && is_part(part, 60))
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
    #[case("14/03/2026", true)]
    #[case("4/27/18", true)]
    #[case("2026-03-14", true)]
    #[case("45.67.89", false)]
    #[case("7.00.00", false)]
    fn knows_a_possible_date(#[case] word: &str, #[case] expected: bool) {
        assert_eq!(find_valid_date(word).is_some(), expected);
    }

    #[rstest]
    #[case("14 de marzo de 2026 18:42", Some(5))]
    #[case("Mar 14, 2026", Some(3))]
    #[case("14-Mar-26", Some(1))]
    #[case("Queso Mar 7", None)]
    #[case("Mar 7", None)]
    fn finds_dates_in_words(#[case] text: &str, #[case] expected: Option<usize>) {
        assert_eq!(date_in_words(text.split_whitespace()), expected);
    }

    #[rstest]
    #[case("18:42", true)]
    #[case("13:29:17", true)]
    #[case("18", false)]
    #[case("24:10", false)]
    #[case("12:60", false)]
    #[case("nr:8", false)]
    #[case("Caja:", false)]
    fn finds_times(#[case] word: &str, #[case] expected: bool) {
        assert_eq!(is_time(word), expected);
    }
}

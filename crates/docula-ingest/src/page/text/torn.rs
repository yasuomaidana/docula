//! Numbers whose parts stand so far apart that a blank is seen between them: "12." and "50", or "1" and "160.00".
//!
//! They stay two texts, because columns can look the same. But when they fit together as one number, a person has to say
//! which it is. Parts in two sizes or at two heights are not judged here.

use super::spacing::WORD_GAP;

/// Behind a decimal point or a comma the rest of the number is looked for up to here. All distances are in parts of the
/// font size.
const OPEN_GAP: f32 = 1.0;
/// Without a separator the blank can be the one between thousands. It is hardly wider than one between words, which has
/// 0.23 to 0.33; the numbers of two columns stand further apart.
const GROUP_GAP: f32 = 0.4;

/// Whether the number that `before` ends with may go on in `after`, `gap` further on.
pub(super) fn may_go_on(before: &str, after: &str, gap: f32) -> bool {
    if !(WORD_GAP..OPEN_GAP).contains(&gap) {
        return false;
    }
    let rest = before.trim_end_matches(is_of_number);
    let number = &before[rest.len()..];
    let is_code = rest.ends_with(|c: char| c.is_alphabetic() || matches!(c, '-' | '/' | ':' | '#'));
    let next = &after[..after.len() - after.trim_start_matches(is_of_number).len()];
    if is_day_and_month(number, next) && starts_with_year(&after[next.len()..]) {
        return false;
    }
    let next = next.trim_end_matches(is_separator); // The end of a sentence.
    if is_code || !next.starts_with(|c: char| c.is_ascii_digit()) {
        return false;
    }
    if number.ends_with(is_separator) {
        return is_number(&format!("{number}{next}"));
    }
    let with = |separator: char| is_number(&format!("{number}{separator}{next}"));
    let has_cents = cents(next).is_some();
    gap < GROUP_GAP && has_cents && (with(',') || with('.'))
}

/// "31." and "12." with a point behind each, as in "31. 12. 2026".
fn is_day_and_month(day: &str, month: &str) -> bool {
    let is_up_to = |text: &str, last: u32| {
        let digits = text.strip_suffix('.').filter(|digits| is_digits(digits));
        let number = digits.and_then(|digits| digits.parse().ok());
        number.is_some_and(|number| (1..=last).contains(&number))
    };
    is_up_to(day, 31) && is_up_to(month, 12)
}

fn starts_with_year(text: &str) -> bool {
    let text = text.trim_start();
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    digits == 4 && (text.starts_with("19") || text.starts_with("20"))
}

const fn is_separator(c: char) -> bool {
    matches!(c, '.' | ',')
}

const fn is_of_number(c: char) -> bool {
    c.is_ascii_digit() || is_separator(c)
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Splits off two decimals: "1,160.00" is "1,160" and '.'.
fn cents(number: &str) -> Option<(&str, char)> {
    let (whole, decimals) = number.rsplit_once(is_separator)?;
    let separator = number[whole.len()..].chars().next()?;
    (decimals.len() == 2 && is_digits(decimals)).then_some((whole, separator))
}

/// Whether a text with separators is one number: groups of three digits, two decimals, or both.
fn is_number(text: &str) -> bool {
    let (whole, point) = cents(text).map_or((text, None), |(whole, point)| (whole, Some(point)));
    let Some(separator) = whole.chars().find(|c| is_separator(*c)) else {
        return point.is_some() && is_digits(whole);
    };
    let mut groups = whole.split(separator);
    let head = groups.next().unwrap_or_default();
    point != Some(separator)
        && head.len() <= 3
        && is_digits(head)
        && groups.all(|group| group.len() == 3 && is_digits(group))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case::cents("Total 12.", "50", true)]
    #[case::cents_and_currency("$1,160.", "00 MXN", true)]
    #[case::group("$1,", "160.00", true)]
    #[case::group_behind_a_blank("$1", "160,00 €", true)]
    #[case::third_group("1,250", "160.00", true)]
    #[case::third_group_with_points("1.250", "160,00", true)]
    #[case::code("A4", "160.00", false)]
    #[case::date("2026-12", "160.00", false)]
    #[case::time("14:35", "160.00", false)]
    #[case::two_whole_numbers("55", "160", false)]
    #[case::year("May 5,", "2026", false)]
    #[case::date_with_points("Datum 31.", "12. 2026", false)]
    #[case::date_with_points_in_a_sentence("31.", "12.  2026, Praha", false)]
    #[case::day_and_month_without_a_year("31.", "12.", true)]
    #[case::no_such_month("31.", "50. 2026", true)]
    #[case::no_such_day("32.", "12. 2026", true)]
    #[case::no_year_behind("31.", "12. 2126", true)]
    #[case::longer_number_behind("31.", "12. 20261", true)]
    #[case::list("1.", "12.50", false)]
    #[case::one_decimal("12.", "5", false)]
    #[case::price_before("12.50", "160.00", false)]
    #[case::separator_twice("12..", "50", false)]
    #[case::no_number("Total.", "50", false)]
    #[case::separator_in_front("12.", ".50", false)]
    #[case::nothing("", "", false)]
    fn a_number_goes_on(#[case] before: &str, #[case] after: &str, #[case] expected: bool) {
        assert_eq!(may_go_on(before, after, 0.3), expected);
    }

    #[rstest]
    #[case("12.", "50", 0.95, true)]
    #[case("12.", "50", 1.0, false)]
    #[case("1", "160.00", 0.39, true)]
    #[case("1", "160.00", 0.4, false)]
    #[case("12.", "50", 0.1, false)]
    fn the_gap_decides(
        #[case] before: &str,
        #[case] after: &str,
        #[case] gap: f32,
        #[case] expected: bool,
    ) {
        assert_eq!(may_go_on(before, after, gap), expected);
    }
}

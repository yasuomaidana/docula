//! Numbers and currencies at the edge of a span.

/// Currency signs and codes that may stand next to an amount.
pub const CURRENCIES: [&str; 13] = [
    "$", "€", "£", "¥", "MXN", "USD", "EUR", "CHF", "GBP", "M.N.", "MN", "US$", "MX$",
];

/// Units that stand behind a price without a "/".
const UNITS: [&str; 4] = ["ea", "each", "kg", "lb"];

pub(super) const fn is_separator(c: char) -> bool {
    matches!(c, '.' | ',' | '\'' | '’')
}

const fn is_of_number(c: char) -> bool {
    c.is_ascii_digit() || is_separator(c)
}

/// The text without a currency at its end, if it has one there.
pub(super) fn without_currency_behind(text: &str) -> Option<&str> {
    let is_word = |rest: &str, sign: &str| {
        !sign.starts_with(char::is_alphabetic) || !rest.ends_with(char::is_alphabetic)
    };
    CURRENCIES.iter().find_map(|sign| {
        let rest = text.strip_suffix(sign)?;
        is_word(rest, sign).then_some(rest.trim_end())
    })
}

/// Whether the text ends with a number that has a currency directly behind it, such as "1€".
pub(super) fn ends_in_price(text: &str) -> bool {
    let is_price = |sign: &&str| {
        let number = text.trim_end().strip_suffix(*sign);
        number.is_some_and(|number| number.ends_with(|c: char| c.is_ascii_digit()))
    };
    CURRENCIES.iter().any(is_price)
}

/// The currency at the start of a text, if there is one, and the rest.
pub(super) fn split_currency(text: &str) -> Option<(&'static str, &str)> {
    let text = text.trim_start();
    CURRENCIES.into_iter().find_map(|sign| {
        let rest = text.strip_prefix(sign)?;
        let is_word =
            !sign.ends_with(char::is_alphabetic) || !rest.starts_with(char::is_alphabetic);
        is_word.then_some((sign, rest.trim_start()))
    })
}

/// Splits a text before the number it ends with: "Total $1,234" is "Total $" and "1,234".
pub(super) fn split_last_number(text: &str) -> (&str, &str) {
    let text = text.trim_end();
    let before = text.trim_end_matches(is_of_number);
    (before, &text[before.len()..])
}

/// Splits a text behind the number it starts with: "50 €" is "50" and " €".
pub(super) fn split_first_number(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    let behind = text.trim_start_matches(is_of_number);
    text.split_at(text.len() - behind.len())
}

/// A number without decimals, and the character between its groups of three digits, if there is one.
pub(super) fn whole_number(text: &str) -> Option<Option<char>> {
    let Some(separator) = text.chars().find(|c| is_separator(*c)) else {
        return is_digits(text).then_some(None);
    };
    let mut groups = text.split(separator);
    let head = groups.next()?;
    let is_grouped = is_digits(head)
        && head.len() <= 3
        && groups.all(|group| group.len() == 3 && is_digits(group));
    is_grouped.then_some(Some(separator))
}

pub(super) fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The decimal separator of a number with exactly two decimals.
pub(super) fn printed_cents(number: &str) -> Option<char> {
    let (whole, cents) = number.rsplit_once(['.', ','])?;
    let separator = number[whole.len()..].chars().next()?;
    let is_amount = whole_number(whole)? != Some(separator);
    (is_amount && cents.len() == 2 && is_digits(cents)).then_some(separator)
}

/// Whether a text starts as a number does and has a separator in it: "12.50" or "1,250", but not ".50".
pub(super) fn is_whole_amount(number: &str) -> bool {
    number.starts_with(|c: char| c.is_ascii_digit()) && number.contains(is_separator)
}

/// Whether what stands behind an amount can stand there: nothing, a currency, a unit such as "/kg" or "each", a tax
/// class.
pub(super) fn may_follow_amount(text: &str) -> bool {
    let text = text.trim();
    let text = split_currency(text).map_or(text, |(_, rest)| rest);
    let mut characters = text.chars();
    match (characters.next(), characters.next()) {
        _ if UNITS.contains(&text) => true,
        (None, _) => true,
        (Some('/'), Some(unit)) => unit.is_alphabetic(),
        (Some(class), None) => class.is_ascii_uppercase() || class == '*',
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("12", Some(None))]
    #[case("1,234", Some(Some(',')))]
    #[case("1'234'567", Some(Some('\'')))]
    #[case("1,23", None)]
    #[case("1234,567", None)]
    #[case("1.234,567", None)]
    #[case("", None)]
    fn whole_numbers(#[case] text: &str, #[case] expected: Option<Option<char>>) {
        assert_eq!(whole_number(text), expected);
    }

    #[rstest]
    #[case("12.50", Some('.'))]
    #[case("1.234,50", Some(','))]
    #[case("1.234.50", None)]
    #[case("1.234", None)]
    #[case(".50", None)]
    #[case("12", None)]
    fn cents(#[case] number: &str, #[case] expected: Option<char>) {
        assert_eq!(printed_cents(number), expected);
    }

    #[rstest]
    #[case("", true)]
    #[case(" €", true)]
    #[case("EUR/kg", true)]
    #[case("/lb", true)]
    #[case(" A", true)]
    #[case("*", true)]
    #[case("/16", false)]
    #[case("/", false)]
    #[case(" each", true)]
    #[case(" million", false)]
    #[case("EURO", false)]
    #[case("5", false)]
    fn text_behind_an_amount(#[case] text: &str, #[case] expected: bool) {
        assert_eq!(may_follow_amount(text), expected);
    }

    #[rstest]
    #[case("Total $1,234", ("Total $", "1,234"))]
    #[case("Total", ("Total", ""))]
    #[case("12.", ("", "12."))]
    fn last_numbers(#[case] text: &str, #[case] expected: (&str, &str)) {
        assert_eq!(split_last_number(text), expected);
    }

    #[rstest]
    #[case("Total $", Some("Total"))]
    #[case("MXN", Some(""))]
    #[case("Column", None)]
    #[case("KAMN", None)]
    fn currencies_behind(#[case] text: &str, #[case] expected: Option<&str>) {
        assert_eq!(without_currency_behind(text), expected);
    }
}

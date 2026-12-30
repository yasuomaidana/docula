//! Numbers that a form keeps in one format and shows in another: "1234.5" and "1,234.50".

/// Currency signs and codes that may stand beside an amount.
const CURRENCIES: [&str; 13] = [
    "US$", "MX$", "$", "€", "£", "¥", "MXN", "USD", "EUR", "CHF", "GBP", "M.N.", "MN",
];

/// Whether `shown` is the number `value` in another format. Digits are compared as text, so nothing is rounded.
///
/// `value` has to be digits with at most one point. `shown` may have a minus, a currency, groups of three digits, a
/// decimal mark, and zeros behind it. One separator with three digits behind it, as in "1,234", counts as thousands only: a
/// reader may take it for that, and the value 1.234 is a thousandth of it.
/// Everything else, such as a percentage, a date or an amount in brackets, is not the same number.
pub(super) fn is_same_number(value: &str, shown: &str) -> bool {
    let Some(number) = plain_number(value.trim()) else {
        return false;
    };
    let (is_negative, shown) = without_currency(shown.trim());
    let last = shown.rfind(['.', ',']);
    let as_decimal = last.and_then(|at| {
        let separator = shown[at..].chars().next()?;
        let whole = ungrouped(&shown[..at]).filter(|_| !shown[..at].contains(separator))?;
        let fraction = &shown[at + 1..];
        let can_be_thousands = fraction.len() == 3 && whole.len() <= 3 && whole != "0";
        (is_digits(fraction) && !can_be_thousands)
            .then(|| (whole, fraction.trim_end_matches('0').to_string()))
    });
    let as_whole = ungrouped(shown).map(|whole| (whole, String::new()));
    let fits = |reading: Option<(String, String)>| {
        reading.is_some_and(|(whole, fraction)| {
            (is_negative, whole.as_str(), fraction.as_str()) == number
        })
    };
    fits(as_decimal) || fits(as_whole)
}

/// Whether it is negative, the digits, and those behind the point without the zeros at the end.
fn plain_number(value: &str) -> Option<(bool, &str, &str)> {
    let digits = value.strip_prefix('-');
    let (whole, fraction) = digits
        .unwrap_or(value)
        .split_once('.')
        .unwrap_or((digits.unwrap_or(value), "0"));
    let is_number = is_digits(whole) && is_digits(fraction);
    is_number.then(|| (digits.is_some(), whole, fraction.trim_end_matches('0')))
}

/// Takes off one minus and one currency: "-$5.00", "$-5.00" and "-5.00 USD" are all "5.00" and negative.
fn without_currency(shown: &str) -> (bool, &str) {
    let minus = shown.strip_prefix('-');
    let text = minus.unwrap_or(shown);
    let in_front = CURRENCIES.iter().find_map(|sign| text.strip_prefix(sign));
    let bare = in_front.or_else(|| CURRENCIES.iter().find_map(|sign| text.strip_suffix(sign)));
    let bare = bare.unwrap_or(text).trim();
    match bare.strip_prefix('-').filter(|_| minus.is_none()) {
        Some(bare) => (true, bare),
        None => (minus.is_some(), bare),
    }
}

/// The digits of a whole number without the separators between its groups of three.
fn ungrouped(number: &str) -> Option<String> {
    let is_separator = |c: char| matches!(c, '.' | ',' | '\'' | '’') || c.is_whitespace();
    let Some(separator) = number.chars().find(|c| is_separator(*c)) else {
        return is_digits(number).then(|| number.to_string());
    };
    let (head, rest) = number.split_once(separator)?;
    let is_grouped = is_digits(head)
        && head.len() <= 3
        && rest
            .split(separator)
            .all(|group| group.len() == 3 && is_digits(group));
    is_grouped.then(|| number.replace(separator, ""))
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

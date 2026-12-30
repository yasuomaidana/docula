//! When two ways of writing a value mean the same, and how much of a value a message may show.

/// A smaller difference comes from rounding: a code may hold more decimals than the document prints.
pub(crate) const CENT: f64 = 0.009;

/// Words that are printed in front of an identifier.
const LABELS: &[&str] = &["IBAN", "RFC", "BIC", "SWIFT", "FOLIOFISCAL", "UUID"];

/// The RFCs for a customer without one: a sale to the public, and a customer abroad.
const GENERAL_RFCS: &[&str] = &["XAXX010101000", "XEXX010101000"];

/// Spaces and upper or lower case make no difference in names and references.
pub(crate) fn is_same(a: &str, b: &str) -> bool {
    let plain = |text: &str| text.split_whitespace().collect::<String>().to_lowercase();
    plain(a) == plain(b)
}

/// Only letters and digits count in an IBAN, BIC, RFC or UUID.
fn plain_id(text: &str) -> String {
    let characters = text.chars().filter(|c| c.is_alphanumeric());
    characters.flat_map(char::to_uppercase).collect()
}

fn without_labels(mut id: &str) -> &str {
    while let Some(rest) = LABELS.iter().find_map(|label| id.strip_prefix(label)) {
        id = rest;
    }
    id
}

/// Whether an identifier of the document is that of the code. It may have a label in front, such as `IBAN`.
pub(crate) fn is_same_id(read: &str, code: &str) -> bool {
    let (read, code) = (plain_id(read), plain_id(code));
    // An RFC may begin with the letters of a label.
    read == code || without_labels(&read) == code
}

pub(crate) fn is_same_bic(read: &str, code: &str) -> bool {
    // `XXX` stands for the main office of a bank, the same as no branch.
    let main = |bic: &str| {
        let bic = plain_id(bic);
        bic.strip_suffix("XXX").map(str::to_string).unwrap_or(bic)
    };
    is_same_id(&main(read), &main(code))
}

/// Whether two RFCs are the same, or one of them is a general one, which names nobody.
pub(crate) fn is_same_rfc(read: &str, code: &str) -> bool {
    let is_general = |rfc: &str| GENERAL_RFCS.iter().any(|general| is_same_id(rfc, general));
    is_same_id(read, code) || is_general(read) || is_general(code)
}

pub(crate) fn has_form_of_uuid(text: &str) -> bool {
    let id = plain_id(text);
    let id = without_labels(&id);
    id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Whether the text has the length of an IBAN.
pub(super) fn may_be_iban(text: &str) -> bool {
    (15..=34).contains(&without_labels(&plain_id(text)).len())
}

/// An IBAN or RFC as a message may show it: `CH64…1557`. Messages are stored in places that hold no such value
/// otherwise. A short text shows nothing.
fn masked(id: &str) -> String {
    const SHOWN: usize = 4;
    let id = plain_id(id);
    let characters: Vec<char> = without_labels(&id).chars().collect();
    if characters.len() < 3 * SHOWN {
        return format!("… ({} characters)", characters.len());
    }
    let (start, end) = (
        &characters[..SHOWN],
        &characters[characters.len() - SHOWN..],
    );
    start.iter().chain(&['…']).chain(end).collect()
}

/// A personal identifier of the document and that of the code, for a message. The second one says so when the parts
/// that are shown do not tell them apart.
pub(crate) fn masked_pair(read: &str, code: &str) -> (String, String) {
    let (read, code) = (masked(read), masked(code));
    let note = if read == code {
        " (they differ in the part that is not shown)"
    } else {
        ""
    };
    (read, format!("{code}{note}"))
}

/// Whether a currency is known to be another one than that of the code. That needs a code of three letters or a known
/// sign; any other text, such as `n/a`, says nothing.
pub(crate) fn is_other_currency(read: &str, code: &str) -> bool {
    let words: Vec<&str> = words(read).collect();
    let is_only_word = words.len() == 1;
    let letters = words
        .iter()
        .filter(|word| is_only_word || is_upper_case(word))
        .filter_map(|word| currency_of_word(word));
    let known: Vec<String> = letters
        .chain(read.chars().filter_map(currency_of_sign))
        .collect();
    let code = code.trim().to_uppercase();
    !known.is_empty() && !known.contains(&code)
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    let words = text.split(|c: char| !c.is_alphabetic());
    words.filter(|word| !word.is_empty())
}

fn is_upper_case(word: &str) -> bool {
    !word.contains(char::is_lowercase)
}

/// Euro and franc are the currencies of the codes; for others only the code of three letters is known.
fn currency_of_word(word: &str) -> Option<String> {
    let word = word.to_uppercase();
    match word.as_str() {
        "EURO" | "EUROS" => Some("EUR".to_string()),
        "FR" | "SFR" => Some("CHF".to_string()),
        _ => (word.len() == 3 && word.is_ascii()).then_some(word),
    }
}

/// `$` stands for many currencies, none of which a payment code can hold.
pub(super) fn currency_of_sign(sign: char) -> Option<String> {
    let code = match sign {
        '€' => "EUR",
        '£' => "GBP",
        '¥' => "JPY",
        '$' => "$",
        _ => return None,
    };
    Some(code.to_string())
}

/// The numbers that an amount written as text can mean: one for `1,160.00`, two for `1.160`, none for text that is no
/// amount. Currency signs and codes around the number, spaces and apostrophes between thousands, and a Swiss `.-` at
/// the end are allowed.
pub(crate) fn amounts(text: &str) -> Vec<f64> {
    let is_number = |c: char| c.is_ascii_digit();
    let text = text.trim();
    let (Some(start), Some(end)) = (text.find(is_number), text.rfind(is_number)) else {
        return Vec::new();
    };
    let (before, after) = (&text[..start], &text[end + 1..]);
    if !is_beside_amount(before) || !is_beside_amount(after) {
        return Vec::new();
    }
    let sign = if before.contains(['-', '−']) {
        -1.0
    } else {
        1.0
    };
    let number = text[start..=end].replace(char::is_whitespace, "'");
    let number = number.replace('’', "'");
    let readings = [whole(&number), decimal(&number, '.'), decimal(&number, ',')];
    let readings = readings.into_iter().flatten();
    readings
        .filter_map(|digits| Some(sign * digits.parse::<f64>().ok()?))
        .collect()
}

fn is_beside_amount(text: &str) -> bool {
    let is_mark = |c: char| {
        c.is_alphabetic()
            || c.is_whitespace()
            || currency_of_sign(c).is_some()
            || matches!(c, '.' | ',' | '-' | '−' | '–' | '—' | '(' | ')')
    };
    // `M.N.` is moneda nacional, the peso.
    let is_known = |word| currency_of_word(word).is_some() || matches!(word, "M" | "N" | "MN");
    text.chars().all(is_mark) && words(text).all(is_known)
}

/// The digits of a number without decimals. Its thousands may be separated, always by the same sign.
fn whole(number: &str) -> Option<String> {
    let separator = number.chars().find(|c| !c.is_ascii_digit());
    let mut groups = number.split(|c| Some(c) == separator);
    let first = groups.next()?;
    let is_valid = match separator {
        Some('.' | ',' | '\'') => {
            (1..=3).contains(&first.len())
                && groups.all(|group| group.len() == 3 && is_digits(group))
        }
        Some(_) => false,
        None => is_digits(first),
    };
    is_valid.then(|| number.chars().filter(char::is_ascii_digit).collect())
}

/// The same for a number with decimals behind `point`.
fn decimal(number: &str, point: char) -> Option<String> {
    let (integer, decimals) = number.split_once(point)?;
    is_digits(decimals).then(|| Some(format!("{}.{decimals}", whole(integer)?)))?
}

fn is_digits(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_digit())
}

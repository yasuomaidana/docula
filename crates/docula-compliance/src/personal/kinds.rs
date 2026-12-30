//! What a tax number, an account number, a phone number and an e-mail address look like.

use crate::business::{IBAN, is_clabe, passes_iban_check};
use regex::{Captures, Regex};
use std::ops::Range;
use std::sync::LazyLock;

/// The digits of a phone number with the signs between them.
const PHONE: &str = r"\+?\(?\d(?:[ \x{A0}().\-]{0,2}\d){6,14}";
/// What may stand between a name and its value: `Tel. No. 55…`, `account_number=…`, also the blanks between two columns.
const GAP: &str =
    r"[\W_]{0,8}(?:(?:no|nr|num|number|nummer|id|n[uú]mero|de|bancaria|cheques)[\W_]{1,3}){0,3}";

/// Each expression has a group `value` when a name stands in front of the value.
static KINDS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let phone_names = r"tel|telf|tel[eé]f(?:ono)?s?|telefon|telephone|phone|fon|fax|cel|cell|celular|m[oó]vil|mobil|mobile|handy|whats\s?app|wa\.me|sms|smsto";
    let account_names =
        r"account|acct|a/c|cuenta|cta|konto|kontonummer|kto|compte|conto|clabe|iban|cbu|cvu";
    let tax_names = r"rfc|curp|nif|cif|nit|ruc|rut|cnpj|cpf|ein|itin|tin|ssn|uid|p(?:artita)?[\W_]{0,2}iva|ust[\W_]?id(?:nr)?|steuer(?:nummer|nr)|(?:vat|tva|iva|mwst|tax|fiscal)[\W_]{0,3}(?:id|no|nr|num|number|nummer|reg|registration|code)";
    let kinds = [
        // E-mail address
        r"[\p{L}\d._+'\-]+\s?@\s?(?:[\p{L}\d\-]+\.)+\p{L}{2,}".to_string(),
        // Phone number: with the code of a country, with the usual signs, alone in its line, or behind a name
        r"\+\(?\d(?:[ \x{A0}()/\-]{0,2}\d){7,14}".to_string(),
        r"\(\d{2,4}\)\s?\d{3,4}[ \-]?\d{4}\b|\b\d{3}-\d{3}-\d{4}\b|\b\d{2}-\d{4}-\d{4}\b".to_string(),
        r"^\s*(?:\d{2} \d{4} \d{4}|\d{3} \d{3} \d{4})\s*$".to_string(),
        format!(
            r"(?:\b|_)(?:{phone_names})(?:;[^:]*:|{GAP})(?P<value>{PHONE}(?:\s*[/,]\s*{PHONE})*)"
        ),
        // Account number behind a name
        format!(
            r"(?:\b|_)(?:{account_names})(?:\b|_){GAP}(?P<value>(?:[a-z]{{2}}\d{{2}}(?: ?[a-z]{{4}})?(?: ?\d[a-z\d]*)+|\d(?:[ \-]?\d){{5,29}}))"
        ),
        // Tax number: RFC and CURP of Mexico
        r"(?:^|[^A-ZÑ\d])(?P<value>[A-ZÑ&]{3,4}\d{2}(?:0[1-9]|1[0-2])(?:0[1-9]|[12]\d|3[01])(?:[A-Z\d]{3}|[HMX][A-Z]{5}[A-Z\d]\d))\b".to_string(),
        // Tax numbers of Brazil and Switzerland, and those in the codes of Portugal and of Swiss bills
        r"\b\d{2}\.\d{3}\.\d{3}/\d{4}-\d{2}\b|\b\d{3}\.\d{3}\.\d{3}-\d{2}\b|\bCHE-?\d{3}\.?\d{3}\.?\d{3}\b".to_string(),
        r"(?:^|\*)[AB]:(?P<value>\d{9})\b".to_string(),
        r"//S1/.*?/30/(?P<value>\d{9})".to_string(),
        // Tax number behind a name
        format!(
            r"(?:\b|_)(?:{tax_names})(?:\b|_){GAP}(?P<value>(?:[a-z]{{1,3}}[ \-]?)?(?:\d{{2,3}}(?: \d{{3}}){{2,3}}|\d(?:[./\-]?\d){{6,14}})(?:-?[a-z\d]{{1,3}}\b)?)"
        ),
    ];
    let kinds = kinds.iter().map(|kind| format!("(?i){kind}"));
    let vat = [EU_VAT.to_string()].into_iter();
    kinds
        .chain(vat)
        .map(|kind| Regex::new(&kind).expect("static regex is valid"))
        .collect()
});

/// The VAT numbers of the European Union, in the form of each country. Large letters only.
const EU_VAT: &str = r"\b(?:ATU\d{8}|BE[01]\d{9}|BG\d{9,10}|CY\d{8}[A-Z]|CZ\d{8,10}|DE\d{9}|DK\d{8}|EE\d{9}|EL\d{9}|ES[A-Z\d]\d{7}[A-Z\d]|FI\d{8}|FR[A-Z\d]{2}\d{9}|HR\d{11}|HU\d{8}|IE\d{7}[A-Z]{1,2}|IT\d{11}|LT(?:\d{9}|\d{12})|LU\d{8}|LV\d{11}|MT\d{8}|NL\d{9}B\d{2}|PL\d{10}|PT\d{9}|RO\d{6,10}|SE\d{12}|SI\d{8}|SK\d{10}|XI\d{9}|GB\d{9})\b";

static CLABE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b\d{3}[ \-]?\d{3}[ \-]?\d{11}[ \-]?\d\b").expect("static regex is valid")
});

/// Where tax numbers, account numbers, phone numbers and e-mail addresses stand in the text.
pub(super) fn personal_data(text: &str) -> Vec<Range<usize>> {
    let value = |found: Captures| match found.name("value") {
        Some(value) => Some(value.range()).filter(|value| !is_amount(text, value)),
        None => found.get(0).map(|whole| whole.range()),
    };
    let kinds = KINDS.iter();
    let mut values: Vec<_> = kinds
        .flat_map(|kind| kind.captures_iter(text).filter_map(value))
        .collect();
    let digits = |text: &str| -> String { text.chars().filter(char::is_ascii_digit).collect() };
    let clabes = CLABE.find_iter(text);
    let clabes = clabes.filter(|number| is_clabe(&digits(number.as_str())));
    values.extend(clabes.map(|number| number.range()));
    values.extend(accounts(text));
    values
}

/// Whether the number is an amount, such as the `1234567.00` of `Cuenta 1234567.00`.
fn is_amount(text: &str, number: &Range<usize>) -> bool {
    static AMOUNT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\d+[.,]\d{1,2}\b").expect("static regex is valid"));
    AMOUNT.is_match(&text[number.start..])
}

/// Where an IBAN with the right check digits stands, in large or small letters. What follows it in groups of four, such
/// as another word, is left out.
fn accounts(text: &str) -> Vec<Range<usize>> {
    let upper = text.to_ascii_uppercase();
    let found = IBAN.find_iter(&upper).filter_map(|found| {
        let iban = found.as_str();
        let blanks = iban.char_indices().filter(|(_, c)| c.is_whitespace());
        let ends: Vec<_> = blanks.map(|(at, _)| at).chain([iban.len()]).collect();
        let is_iban = |end: &&usize| passes_iban_check(&iban[..**end]) && **end >= 15;
        let end = ends.iter().rev().find(is_iban)?;
        let is_account = !is_creditor_reference(&iban[..*end]);
        is_account.then(|| found.start()..found.start() + end)
    });
    found.collect()
}

/// Whether the text is a creditor reference (ISO 11649). It has the form and the check digits of an IBAN, but `RF`
/// stands in the place of the country.
pub(super) fn is_creditor_reference(text: &str) -> bool {
    let is_reference = text
        .get(..2)
        .is_some_and(|start| start.eq_ignore_ascii_case("RF"));
    is_reference && text.len() > 4 && passes_iban_check(text)
}

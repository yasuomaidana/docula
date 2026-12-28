//! Reads the fields of payment codes. A field that the code does not hold, or that cannot be read, is `None`; a
//! code without a field that its standard requires is refused as a whole. Nothing is filled in.

mod cfdi;
mod epc;
mod swiss;

use crate::types::FinancialQrPayload;

/// Reads the payment fields of a decoded code. `None` when it is none of the known payment codes, or when a field
/// that the standard requires is missing or cannot be read; the raw text of the code still holds what there is.
///
/// The standards, and which fields they require, are listed in `docs/17_OPTICAL_CODE_EXTRACTION.md`, section 5.
pub fn parse_financial_payload(raw: &str) -> Option<FinancialQrPayload> {
    let trimmed = raw.trim();
    if trimmed.starts_with("BCD") {
        return epc::parse(trimmed).map(FinancialQrPayload::SepaEpc);
    }
    if trimmed.starts_with("SPC") {
        return swiss::parse(trimmed).map(FinancialQrPayload::SwissQr);
    }
    if cfdi::is_candidate(trimmed) {
        return cfdi::parse(trimmed).map(FinancialQrPayload::MexicanSatCfdi);
    }
    None
}

/// The lines of a code; one that is empty or lost is `None`.
struct Lines<'a>(Vec<&'a str>);

impl<'a> Lines<'a> {
    fn of(content: &'a str) -> Self {
        Self(content.lines().map(str::trim).collect())
    }

    fn get(&self, index: usize) -> Option<&'a str> {
        self.0.get(index).copied().filter(|line| !line.is_empty())
    }

    /// The line when it is one of the values that the standard allows.
    fn one_of(&self, index: usize, allowed: &[&str]) -> Option<&'a str> {
        self.get(index).filter(|line| allowed.contains(line))
    }

    /// A line of at most `max` characters.
    fn text(&self, index: usize, max: usize) -> Option<String> {
        let line = self.get(index)?;
        (line.chars().count() <= max).then(|| line.to_string())
    }

    /// A line that may be empty: `Some(None)`. `None` when it has a form that the standard does not allow.
    fn optional(&self, index: usize, is_valid: impl Fn(&str) -> bool) -> Option<Option<String>> {
        match self.get(index) {
            Some(line) if !is_valid(line) => None,
            line => Some(line.map(str::to_string)),
        }
    }
}

/// Two letters, two digits and the account number. The check digits are not verified here.
fn is_iban(text: &str) -> bool {
    let bytes = text.as_bytes();
    (15..=34).contains(&bytes.len())
        && bytes[..2].iter().all(u8::is_ascii_uppercase)
        && bytes[2..4].iter().all(u8::is_ascii_digit)
        && bytes[4..].iter().all(u8::is_ascii_alphanumeric)
}

fn is_alphanumeric(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// The largest amount of an EPC and of a Swiss code.
const MAX_PAYMENT: f64 = 999_999_999.99;

/// Decimal digits that `f64` holds without changing the number.
const EXACT_DIGITS: usize = 15;

/// An amount of digits with an optional decimal point. `None` for anything else, such as signs, exponents, `NaN`
/// and decimal commas, and for a number that `f64` would round.
fn parse_amount(text: &str, max_decimals: usize) -> Option<f64> {
    let (whole, decimals) = text.split_once('.').unwrap_or((text, ""));
    let only_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if whole.is_empty() || decimals.len() > max_decimals {
        return None;
    }
    if !only_digits(whole) || !only_digits(decimals) {
        return None;
    }
    let significant = whole.trim_start_matches('0').len() + decimals.trim_end_matches('0').len();
    (significant <= EXACT_DIGITS).then(|| text.parse().ok())?
}

//! Reads the fields of payment codes. A field that the code does not hold, or that cannot be read, is `None`; a
//! code without a field that its standard requires is refused as a whole. Nothing is filled in.

mod cfdi;
mod epc;
mod swiss;

use crate::types::{FieldProblem, FinancialQrPayload, PaymentStandard, RefusedPaymentCode};

/// Reads the payment fields of a decoded code. `None` when the text shows no clear sign of a payment code; such a code
/// is a link, a number, or a code of a standard that is not known here. An error when it does, and a field that the
/// standard requires is missing or cannot be read.
///
/// The standards, what counts as a clear sign, and which fields they require are listed in
/// `docs/17_OPTICAL_CODE_EXTRACTION.md`, section 5.
pub fn parse_financial_payload(
    raw: &str,
) -> Option<Result<FinancialQrPayload, RefusedPaymentCode>> {
    let raw = raw.trim();
    let lines = Lines::of(raw);
    let (standard, result) = if epc::is_claim(&lines) {
        let result = epc::parse(&lines).map(FinancialQrPayload::SepaEpc);
        (PaymentStandard::SepaEpc, result)
    } else if swiss::is_claim(&lines) {
        let result = swiss::parse(&lines).map(FinancialQrPayload::SwissQr);
        (PaymentStandard::SwissQr, result)
    } else {
        let result = cfdi::parse(raw)?.map(FinancialQrPayload::MexicanSatCfdi);
        (PaymentStandard::MexicanSatCfdi, result)
    };
    Some(result.map_err(|(field, problem)| RefusedPaymentCode {
        standard,
        field: field.to_string(),
        problem,
    }))
}

/// The first field that is wrong, and what is wrong with it.
type Defect = (&'static str, FieldProblem);

/// The lines of a code; one that is empty or lost is `None`.
struct Lines<'a>(Vec<&'a str>);

impl<'a> Lines<'a> {
    fn of(content: &'a str) -> Self {
        Self(content.lines().map(str::trim).collect())
    }

    /// Whether the first line is this tag, and a later one is what only a payment code holds.
    fn begin_with(&self, tag: &str, is_evidence: impl Fn(&str) -> bool) -> bool {
        let (first, others) = self.0.split_first().unwrap_or((&"", &[]));
        *first == tag && others.iter().any(|line| is_evidence(line))
    }

    fn get(&self, index: usize) -> Option<&'a str> {
        self.0.get(index).copied().filter(|line| !line.is_empty())
    }

    /// A line that the standard requires, in the form that it asks for.
    fn required(
        &self,
        index: usize,
        field: &'static str,
        is_valid: impl Fn(&str) -> bool,
    ) -> Result<String, Defect> {
        self.optional(index, field, is_valid)?
            .ok_or((field, FieldProblem::Missing))
    }

    /// A line that may be empty, but not have another form.
    fn optional(
        &self,
        index: usize,
        field: &'static str,
        is_valid: impl Fn(&str) -> bool,
    ) -> Result<Option<String>, Defect> {
        match self.get(index) {
            Some(line) if !is_valid(line) => Err((field, FieldProblem::Unreadable)),
            line => Ok(line.map(str::to_string)),
        }
    }
}

fn among(allowed: &[&str]) -> impl Fn(&str) -> bool {
    move |line| allowed.contains(&line)
}

fn up_to(characters: usize) -> impl Fn(&str) -> bool {
    move |line| line.chars().count() <= characters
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

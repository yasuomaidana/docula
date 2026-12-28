//! SEPA credit transfer codes: EPC069-12 version 3.1, section 2.2.

use super::{Lines, MAX_PAYMENT, is_iban, parse_amount};
use crate::types::SepaEpcPayload;

pub(super) fn parse(content: &str) -> Option<SepaEpcPayload> {
    let lines = Lines::of(content);
    let version = lines.one_of(1, &["001", "002"])?;
    let bic = lines.text(4);
    // Version 001 requires the BIC.
    if bic.as_deref().map_or(version == "001", |bic| !is_bic(bic)) {
        return None;
    }
    let (currency, amount) = parse_euros(lines.get(7)).unzip();
    Some(SepaEpcPayload {
        service_tag: lines.one_of(0, &["BCD"])?.to_string(),
        version: version.to_string(),
        character_set: lines
            .one_of(2, &["1", "2", "3", "4", "5", "6", "7", "8"])?
            .to_string(),
        identification: lines.one_of(3, &["SCT"])?.to_string(),
        bic,
        beneficiary_name: lines.text(5)?,
        // Some codes hold the IBAN in groups of four, as it is printed.
        iban: lines
            .text(6)
            .filter(|iban| is_iban(&iban.replace(' ', "")))?,
        amount,
        currency,
        purpose: lines.text(8),
        remittance_reference: lines.text(9),
        remittance_text: lines.text(10),
    })
}

/// The standard says 8 or 11 characters. A shorter one is passed on as it is, like an IBAN with wrong check digits.
fn is_bic(text: &str) -> bool {
    text.len() <= 11 && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// The amount line is `EUR` and a number from 0.01. Without the currency it is not known what the number means.
fn parse_euros(line: Option<&str>) -> Option<(String, f64)> {
    let number = line?.strip_prefix("EUR")?.trim();
    let amount = parse_amount(number, 2).filter(|amount| (0.01..=MAX_PAYMENT).contains(amount))?;
    Some(("EUR".to_string(), amount))
}

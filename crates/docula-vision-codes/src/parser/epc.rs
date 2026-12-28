//! SEPA credit transfer codes: EPC069-12 version 3.1, section 2.2.
//!
//! These codes have no mark at the end, so a program that leaves out an empty line moves all later fields. The
//! form of the lines shows most of these cases, and such a code is refused.

use super::{Lines, MAX_PAYMENT, is_alphanumeric, is_iban, parse_amount};
use crate::types::SepaEpcPayload;

/// Lines of a complete code, up to the note of the beneficiary to the payer.
const LINES: usize = 12;

pub(super) fn parse(content: &str) -> Option<SepaEpcPayload> {
    let lines = Lines::of(content);
    if lines.0.len() > LINES {
        return None;
    }
    let version = lines.one_of(1, &["001", "002"])?;
    let bic = lines.optional(4, |bic| matches!(bic.len(), 8 | 11) && is_alphanumeric(bic))?;
    // Only version 002 allows a code without a BIC.
    if version == "001" && bic.is_none() {
        return None;
    }
    let amount_line = lines.optional(7, |amount| amount.starts_with("EUR"))?;
    let (currency, amount) = parse_euros(amount_line.as_deref()).unzip();
    let purpose = lines.optional(8, |code| code.len() <= 4 && is_alphanumeric(code))?;
    let remittance_reference = lines.optional(9, |text| text.chars().count() <= 35)?;
    let remittance_text = lines.optional(10, |text| text.chars().count() <= 140)?;
    lines.optional(11, |note| note.chars().count() <= 70)?;
    Some(SepaEpcPayload {
        service_tag: lines.one_of(0, &["BCD"])?.to_string(),
        version: version.to_string(),
        character_set: lines
            .one_of(2, &["1", "2", "3", "4", "5", "6", "7", "8"])?
            .to_string(),
        identification: lines.one_of(3, &["SCT"])?.to_string(),
        bic,
        beneficiary_name: lines.text(5, 70)?,
        // Some codes hold the IBAN in groups of four, as it is printed.
        iban: lines
            .get(6)
            .filter(|iban| is_iban(&iban.replace(' ', "")))?
            .to_string(),
        amount,
        currency,
        purpose,
        remittance_reference,
        remittance_text,
    })
}

/// The amount is `EUR` and a number from 0.01.
fn parse_euros(line: Option<&str>) -> Option<(String, f64)> {
    let number = line?.strip_prefix("EUR")?.trim();
    let amount = parse_amount(number, 2).filter(|amount| (0.01..=MAX_PAYMENT).contains(amount))?;
    Some(("EUR".to_string(), amount))
}

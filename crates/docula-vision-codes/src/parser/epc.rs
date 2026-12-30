//! SEPA credit transfer codes: EPC069-12 version 3.1, section 2.2.
//!
//! These codes have no mark at the end, so a program that leaves out an empty line moves all later fields. The
//! form of the lines shows most of these cases, and such a code is refused.

use super::{Defect, Lines, MAX_PAYMENT, among, is_alphanumeric, is_iban, parse_amount, up_to};
use crate::types::{FieldProblem, SepaEpcPayload};

/// Lines of a complete code, up to the note of the beneficiary to the payer.
const LINES: usize = 12;

/// `BCD`, and the mark of a credit transfer or an IBAN.
pub(super) fn is_claim(lines: &Lines) -> bool {
    lines.begin_with("BCD", |line| line == "SCT" || is_printed_iban(line))
}

pub(super) fn parse(lines: &Lines) -> Result<SepaEpcPayload, Defect> {
    if lines.0.len() > LINES {
        return Err(("lines", FieldProblem::Unreadable));
    }
    let version = lines.required(1, "version", among(&["001", "002"]))?;
    let character_sets = among(&["1", "2", "3", "4", "5", "6", "7", "8"]);
    let character_set = lines.required(2, "character_set", character_sets)?;
    let identification = lines.required(3, "identification", among(&["SCT"]))?;
    let bic = lines.optional(4, "bic", is_bic)?;
    // Only version 002 allows a code without a BIC.
    if version == "001" && bic.is_none() {
        return Err(("bic", FieldProblem::Missing));
    }
    let beneficiary_name = lines.required(5, "beneficiary_name", up_to(70))?;
    let iban = lines.required(6, "iban", is_printed_iban)?;
    let amount_line = lines.optional(7, "amount", |amount| amount.starts_with("EUR"))?;
    let (currency, amount) = parse_euros(amount_line.as_deref()).unzip();
    let purpose = lines.optional(8, "purpose", |code| {
        code.len() <= 4 && is_alphanumeric(code)
    })?;
    let remittance_reference = lines.optional(9, "remittance_reference", up_to(35))?;
    let remittance_text = lines.optional(10, "remittance_text", up_to(140))?;
    lines.optional(11, "lines", up_to(70))?;
    Ok(SepaEpcPayload {
        service_tag: "BCD".to_string(),
        version,
        character_set,
        identification,
        bic,
        beneficiary_name,
        iban,
        amount,
        currency,
        purpose,
        remittance_reference,
        remittance_text,
    })
}

/// Some codes hold the IBAN in groups of four, as it is printed.
fn is_printed_iban(text: &str) -> bool {
    is_iban(&text.replace(' ', ""))
}

fn is_bic(text: &str) -> bool {
    matches!(text.len(), 8 | 11) && is_alphanumeric(text)
}

/// The amount is `EUR` and a number from 0.01.
fn parse_euros(line: Option<&str>) -> Option<(String, f64)> {
    let number = line?.strip_prefix("EUR")?.trim();
    let amount = parse_amount(number, 2).filter(|amount| (0.01..=MAX_PAYMENT).contains(amount))?;
    Some(("EUR".to_string(), amount))
}

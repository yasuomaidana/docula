//! Swiss QR-bills: SIX Implementation Guidelines QR-bill, version 2.4, chapter 4.2.2, table 8. A position here is
//! the line of that table minus one.

use super::{Defect, Lines, MAX_PAYMENT, among, is_alphanumeric, is_iban, parse_amount, up_to};
use crate::types::SwissQrPayload;

/// `SPC`, and the end of the payment data or an IBAN.
pub(super) fn is_claim(lines: &Lines) -> bool {
    lines.begin_with("SPC", |line| line == "EPD" || is_iban(line))
}

pub(super) fn parse(lines: &Lines) -> Result<SwissQrPayload, Defect> {
    let version = lines.required(1, "version", among(&["0200"]))?;
    // The end of the payment data stands where it belongs, so no line before it is lost.
    lines.required(30, "trailer", among(&["EPD"]))?;
    lines.required(2, "coding", among(&["1"]))?;
    Ok(SwissQrPayload {
        version,
        iban: lines.required(3, "iban", is_swiss_iban)?,
        creditor_name: lines.required(5, "creditor_name", up_to(70))?,
        creditor_address: creditor_address(lines)?,
        // 0.00 is allowed: it marks a bill that is not to be paid (chapter 4.4).
        amount: lines
            .get(18)
            .and_then(|amount| parse_amount(amount, 2))
            .filter(|amount| *amount <= MAX_PAYMENT),
        currency: lines.required(19, "currency", among(&["CHF", "EUR"]))?,
        reference: reference(lines)?,
        message: lines
            .get(29)
            .filter(|message| up_to(140)(message))
            .map(str::to_string),
    })
}

fn is_swiss_iban(text: &str) -> bool {
    text.len() == 21 && is_iban(text) && (text.starts_with("CH") || text.starts_with("LI"))
}

/// The reference that the type asks for. `NON` stands for no reference.
fn reference(lines: &Lines) -> Result<Option<String>, Defect> {
    let types = among(&["QRR", "SCOR", "NON"]);
    let is_valid = match lines.required(27, "reference_type", types)?.as_str() {
        "QRR" => |text: &str| text.len() == 27 && text.bytes().all(|byte| byte.is_ascii_digit()),
        "SCOR" => |text: &str| (5..=25).contains(&text.len()) && is_alphanumeric(text),
        _ => return Ok(None),
    };
    lines.required(28, "reference", is_valid).map(Some)
}

/// Street, town and country in one line. Version 2.4 allows only the structured address (`S`); `K`, two free lines,
/// is on older bills (version 2.2, chapter 4.2.2).
fn creditor_address(lines: &Lines) -> Result<String, Defect> {
    const FIELD: &str = "creditor_address";
    let is_country = |text: &str| text.len() == 2 && text.bytes().all(|b| b.is_ascii_uppercase());
    let address_type = lines.required(4, "address_type", among(&["S", "K"]))?;
    let street = lines.optional(6, FIELD, up_to(70))?;
    let (street, town) = if address_type == "S" {
        (
            [street, lines.optional(7, FIELD, up_to(16))?],
            [
                Some(lines.required(8, FIELD, up_to(16))?),
                Some(lines.required(9, FIELD, up_to(35))?),
            ],
        )
    } else {
        (
            [street, None],
            [Some(lines.required(7, FIELD, up_to(70))?), None],
        )
    };
    let country = lines.required(10, FIELD, is_country)?;
    let parts = [street, town].map(|part| part.into_iter().flatten().collect::<Vec<_>>().join(" "));
    let parts = parts.iter().map(String::as_str).chain([&*country]);
    let filled: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    Ok(filled.join(", "))
}

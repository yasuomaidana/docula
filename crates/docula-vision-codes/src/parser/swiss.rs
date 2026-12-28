//! Swiss QR-bills: SIX Implementation Guidelines QR-bill, version 2.4, chapter 4.2.2, table 8. A position here is
//! the line of that table minus one.

use super::{Lines, MAX_PAYMENT, is_iban, parse_amount};
use crate::types::SwissQrPayload;

pub(super) fn parse(content: &str) -> Option<SwissQrPayload> {
    let lines = Lines::of(content);
    lines.one_of(0, &["SPC"])?;
    let version = lines.one_of(1, &["0200"])?;
    lines.one_of(2, &["1"])?;
    // The end of the payment data stands where it belongs, so no line before it is lost.
    lines.one_of(30, &["EPD"])?;
    let reference_type = lines.one_of(27, &["QRR", "SCOR", "NON"])?;
    let reference = lines.text(28);
    if reference_type != "NON" && reference.is_none() {
        return None;
    }
    Some(SwissQrPayload {
        version: version.to_string(),
        currency: lines.one_of(19, &["CHF", "EUR"])?.to_string(),
        // 0.00 is allowed: it marks a bill that is not to be paid (chapter 4.4).
        amount: lines
            .get(18)
            .and_then(|amount| parse_amount(amount, 2))
            .filter(|amount| *amount <= MAX_PAYMENT),
        iban: lines.text(3).filter(|iban| is_swiss_iban(iban))?,
        creditor_name: lines.text(5)?,
        creditor_address: creditor_address(&lines)?,
        reference,
        message: lines.text(29),
    })
}

fn is_swiss_iban(text: &str) -> bool {
    text.len() == 21 && is_iban(text) && (text.starts_with("CH") || text.starts_with("LI"))
}

/// Street, town and country in one line. Version 2.4 allows only the structured address (`S`); `K`, two free lines,
/// is on older bills (version 2.2, chapter 4.2.2).
fn creditor_address(lines: &Lines) -> Option<String> {
    let country = lines.get(10)?;
    let (street, town) = match lines.one_of(4, &["S", "K"])? {
        "S" => (
            [lines.get(6), lines.get(7)],
            [Some(lines.get(8)?), Some(lines.get(9)?)],
        ),
        _ => ([lines.get(6), None], [Some(lines.get(7)?), None]),
    };
    let parts = [street, town].map(|part| part.into_iter().flatten().collect::<Vec<_>>().join(" "));
    let parts = parts.iter().map(String::as_str).chain([country]);
    let filled: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    Some(filled.join(", "))
}

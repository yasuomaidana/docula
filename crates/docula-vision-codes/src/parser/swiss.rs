//! Swiss QR-bills: SIX Implementation Guidelines QR-bill, version 2.4, chapter 4.2.2, table 8. A position here is
//! the line of that table minus one.

use super::{Lines, MAX_PAYMENT, is_alphanumeric, is_iban, parse_amount};
use crate::types::SwissQrPayload;

pub(super) fn parse(content: &str) -> Option<SwissQrPayload> {
    let lines = Lines::of(content);
    lines.one_of(0, &["SPC"])?;
    let version = lines.one_of(1, &["0200"])?;
    lines.one_of(2, &["1"])?;
    // The end of the payment data stands where it belongs, so no line before it is lost.
    lines.one_of(30, &["EPD"])?;
    Some(SwissQrPayload {
        version: version.to_string(),
        currency: lines.one_of(19, &["CHF", "EUR"])?.to_string(),
        // 0.00 is allowed: it marks a bill that is not to be paid (chapter 4.4).
        amount: lines
            .get(18)
            .and_then(|amount| parse_amount(amount, 2))
            .filter(|amount| *amount <= MAX_PAYMENT),
        iban: lines.text(3, 21).filter(|iban| is_swiss_iban(iban))?,
        creditor_name: lines.text(5, 70)?,
        creditor_address: creditor_address(&lines)?,
        reference: reference(&lines)?,
        message: lines.text(29, 140),
    })
}

fn is_swiss_iban(text: &str) -> bool {
    text.len() == 21 && is_iban(text) && (text.starts_with("CH") || text.starts_with("LI"))
}

/// `None` when a reference that the type asks for is missing or has another form. `NON` stands for no reference.
fn reference(lines: &Lines) -> Option<Option<String>> {
    let is_valid = match lines.one_of(27, &["QRR", "SCOR", "NON"])? {
        "QRR" => |text: &str| text.len() == 27 && text.bytes().all(|byte| byte.is_ascii_digit()),
        "SCOR" => |text: &str| (5..=25).contains(&text.len()) && is_alphanumeric(text),
        _ => return Some(None),
    };
    lines.optional(28, is_valid)?.map(Some)
}

/// Street, town and country in one line. Version 2.4 allows only the structured address (`S`); `K`, two free lines,
/// is on older bills (version 2.2, chapter 4.2.2).
fn creditor_address(lines: &Lines) -> Option<String> {
    let is_country = |text: &str| text.len() == 2 && text.bytes().all(|b| b.is_ascii_uppercase());
    let country = lines.get(10).filter(|text| is_country(text))?;
    let up_to = |max: usize| move |text: &str| text.chars().count() <= max;
    let street = lines.optional(6, up_to(70))?;
    let (street, town) = match lines.one_of(4, &["S", "K"])? {
        "S" => (
            [street, lines.optional(7, up_to(16))?],
            [Some(lines.text(8, 16)?), Some(lines.text(9, 35)?)],
        ),
        _ => ([street, None], [Some(lines.text(7, 70)?), None]),
    };
    let parts = [street, town].map(|part| part.into_iter().flatten().collect::<Vec<_>>().join(" "));
    let parts = parts.iter().map(String::as_str).chain([country]);
    let filled: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    Some(filled.join(", "))
}

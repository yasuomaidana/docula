//! Extracted values are compared with a payment code by the names of the fields, in any schema.
#![cfg(feature = "vision-codes")]

use docula_domains::comparison::contradictions;
use docula_vision_codes::{FinancialQrPayload, parse_financial_payload};
use rstest::rstest;
use serde_json::{Value, json};

const UUID: &str = "5803EB8D-81CD-4557-8719-26632D2FA434";

fn payload(raw: &str) -> FinancialQrPayload {
    parse_financial_payload(raw).expect("payment code")
}

/// 400 euros to CH64 3196 1000 0044 2155 7.
fn sepa() -> FinancialQrPayload {
    payload("BCD\n002\n1\nSCT\nBHBLDEHH\nAcme\nCH6431961000004421557\nEUR400.00")
}

fn swiss(amount: &str) -> FinancialQrPayload {
    let lines = [
        "SPC\n0200\n1\nCH6431961000004421557\nS\nAcme\n\n\n8000\nSeldwyla\nCH\n\n\n\n\n\n\n",
        amount,
        "CHF\n\n\n\n\n\n\n\nNON\n\n\nEPD",
    ];
    payload(&lines.join("\n"))
}

/// A CFDI over 1160.00 from VISM990101474 to XAXX010101000.
fn cfdi() -> FinancialQrPayload {
    payload(&format!(
        "https://sat.gob.mx/?id={UUID}&re=VISM990101474&rr=XAXX010101000&tt=1160.00&fe=rH8/bw=="
    ))
}

/// The fields that contradict the code, separated by spaces.
fn contradicting(extracted: &Value, code: &FinancialQrPayload) -> String {
    let contradictions = contradictions(extracted, code);
    let paths = contradictions.iter().map(|c| c.field_path.as_str());
    paths.collect::<Vec<_>>().join(" ")
}

#[rstest]
#[case::snake(json!({"total_amount": 1.0}), "total_amount")]
#[case::camel(json!({"totalAmount": 1.0}), "totalAmount")]
#[case::spanish(json!({"importe_total": 1.0}), "importe_total")]
#[case::decimal_as_text(json!({"total": "1.00"}), "total")]
#[case::zero(json!({"total": 0.0}), "total")]
#[case::in_a_part_of_the_document(json!({"invoice": {"totals": {"total": 1.0}}}), "invoice.totals.total")]
#[case::issuer(json!({"vendor_tax_id": "AAA010101AAA"}), "vendor_tax_id")]
#[case::receiver(json!({"rfc_receptor": "AAA010101AAA"}), "rfc_receptor")]
#[case::folio(json!({"folio_fiscal": "11111111-81CD-4557-8719-26632D2FA434"}), "folio_fiscal")]
#[case::folio_as_number(json!({"invoice_number": "11111111-81CD-4557-8719-26632D2FA434"}), "invoice_number")]
#[case::several(json!({"total": 1.0, "rfc_emisor": "AAA010101AAA"}), "total rfc_emisor")]
fn a_field_with_a_known_name_is_compared_with_a_cfdi(
    #[case] extracted: Value,
    #[case] expected: &str,
) {
    assert_eq!(contradicting(&extracted, &cfdi()), expected);
}

#[rstest]
#[case::same(json!({
    "total": 1160.0, "vendor_tax_id": "vism990101474", "customer_tax_id": "XAXX 010101 000", "uuid": UUID.to_lowercase()
}))]
#[case::text(json!({"total": "1160.00"}))]
#[case::rounded_to_cents(json!({"total": 1160.004}))]
#[case::not_extracted(json!({"total": null, "vendor_tax_id": "", "uuid": " "}))]
#[case::no_such_field(json!({"vendor": "Acme", "subtotal": 1000.0, "tax_total": 160.0}))]
#[case::currency_is_not_in_the_code(json!({"total": 1160.0, "currency": "USD"}))]
#[case::rows_have_totals_of_their_own(json!({"items": [{"total": 1000.0}, {"total": 160.0}]}))]
#[case::a_part_with_another_total(json!({"tax": {"total": 160.0}}))]
#[case::not_a_plain_number(json!({"total": "about 1,000"}))]
#[case::number_of_the_vendor(json!({"invoice_number": "A-7"}))]
#[case::no_object(json!("text"))]
fn nothing_is_reported_when_nothing_contradicts_a_cfdi(#[case] extracted: Value) {
    assert_eq!(contradicting(&extracted, &cfdi()), "");
}

#[rstest]
#[case::same(json!({"total": 400.0, "currency": "eur", "iban": "CH64 3196 1000 0044 2155 7", "bic": "BHBLDEHHXXX"}), "")]
#[case::symbol(json!({"total": 400.0, "currency": "€"}), "")]
#[case::total(json!({"total": 1000.0}), "total")]
#[case::part_is_due(json!({"total": 1000.0, "amount_due": 400.0}), "")]
#[case::neither(json!({"total": 1000.0, "amount_due": 500.0}), "amount_due")]
#[case::account(json!({"payment_info": {"iban": "DE71110220330123456789", "bic": "TESTDEFF"}}), "payment_info.iban payment_info.bic")]
#[case::other_currency(json!({"total": 1.0, "currency": "USD"}), "currency")]
#[case::other_symbol(json!({"total": 400.0, "currency": "$"}), "currency")]
fn extracted_values_are_compared_with_a_sepa_code(
    #[case] extracted: Value,
    #[case] expected: &str,
) {
    assert_eq!(contradicting(&extracted, &sepa()), expected);
}

#[rstest]
#[case::same("400.00", 400.0, "")]
#[case::other("400.00", 1.0, "total")]
#[case::no_amount("", 1.0, "")]
#[case::not_for_payment("0.00", 1.0, "")]
fn a_total_is_compared_with_a_swiss_code(
    #[case] amount: &str,
    #[case] total: f64,
    #[case] expected: &str,
) {
    let extracted = json!({"total": total, "currency": "Fr."});
    assert_eq!(contradicting(&extracted, &swiss(amount)), expected);
}

#[test]
fn the_message_names_both_values_and_the_code() {
    let extracted = json!({"total": 1160.0, "currency": "U\nSD"});
    let found = contradictions(&extracted, &sepa());
    assert_eq!(
        found[0].error_message,
        "The extracted `currency` is U\\nSD, but a SEPA payment code says EUR"
    );
}

#[test]
fn a_refused_code_has_nothing_to_compare() {
    let refused = payload("BCD\n002\n1\nSCT\n\nAcme");
    assert_eq!(contradicting(&json!({"total": 1.0}), &refused), "");
}

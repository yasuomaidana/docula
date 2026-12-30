//! Extracted values are compared with a payment code by the names of the fields, in any schema.
#![cfg(feature = "vision-codes")]

use docula_domains::comparison::contradictions;
use docula_vision_codes::{FinancialQrPayload, MexicanSatCfdiPayload, parse_financial_payload};
use rstest::rstest;
use serde_json::{Value, json};

const UUID: &str = "5803EB8D-81CD-4557-8719-26632D2FA434";

fn payload(raw: &str) -> FinancialQrPayload {
    let payload = parse_financial_payload(raw).expect("payment code");
    payload.expect("a code that can be read")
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

fn cfdi_with(total: &str, receiver: &str) -> FinancialQrPayload {
    payload(&format!(
        "https://sat.gob.mx/?id={UUID}&re=VISM990101474&rr={receiver}&tt={total}&fe=rH8/bw=="
    ))
}

/// A CFDI over 1160.00 from VISM990101474 to BBB020202BBB.
fn cfdi() -> FinancialQrPayload {
    cfdi_with("1160.00", "BBB020202BBB")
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
#[case::name_with_spaces(json!({"fields": {"Total Amount": "1.00"}}), "fields.Total Amount")]
#[case::in_data(json!({"data": {"total": 1.0}}), "data.total")]
#[case::uuid_of_a_factura(json!({"factura": {"uuid": "11111111-81CD-4557-8719-26632D2FA434"}}), "factura.uuid")]
#[case::uuid_of_a_comprobante(json!({"comprobante": {"uuid": "11111111-81CD-4557-8719-26632D2FA434"}}), "comprobante.uuid")]
#[case::issuer_in_its_part(json!({"emisor": {"rfc": "AAA010101AAA"}}), "emisor.rfc")]
#[case::total_with_its_currency(json!({"total": {"amount": 1.0, "currency": "MXN"}}), "total.amount")]
#[case::general_rfc_on_paper(json!({"customer_tax_id": "XAXX010101000"}), "customer_tax_id")]
#[case::the_top_decides(json!({"total": 999.0, "summary": {"total": 1160.0}}), "total")]
#[case::nothing_readable_at_the_top(json!({"total": "see below", "summary": {"total": 999.0}}), "summary.total")]
#[case::several(json!({"total": 1.0, "rfc_emisor": "AAA010101AAA"}), "total rfc_emisor")]
fn a_field_with_a_known_name_is_compared_with_a_cfdi(
    #[case] extracted: Value,
    #[case] expected: &str,
) {
    assert_eq!(contradicting(&extracted, &cfdi()), expected);
}

#[rstest]
#[case::same(json!({
    "total": 1160.0, "vendor_tax_id": "vism990101474", "customer_tax_id": "BBB 020202 BBB", "folio_fiscal": UUID.to_lowercase()
}))]
#[case::text(json!({"total": "1160.00"}))]
#[case::rounded_to_cents(json!({"total": 1160.004}))]
#[case::not_extracted(json!({"total": null, "vendor_tax_id": "", "folio_fiscal": " - "}))]
#[case::no_such_field(json!({"vendor": "Acme", "subtotal": 1000.0, "tax_total": 160.0}))]
#[case::currency_is_not_in_the_code(json!({"total": 1160.0, "currency": "USD"}))]
#[case::rows_have_totals_of_their_own(json!({"items": [{"total": 1000.0}, {"total": 160.0}]}))]
#[case::a_part_with_another_total(json!({"tax": {"total": 160.0}}))]
#[case::not_a_plain_number(json!({"total": "about 1,000"}))]
#[case::number_of_the_vendor(json!({"invoice_number": "A-7"}))]
#[case::internal_id(json!({"uuid": "11111111-81CD-4557-8719-26632D2FA434"}))]
#[case::uuid_without_hyphens(json!({"folio_fiscal": UUID.replace('-', ""), "invoice_number": UUID.replace('-', "")}))]
#[case::uuid_in_braces(json!({"folio_fiscal": format!("{{{UUID}}}")}))]
#[case::uuid_with_a_label(json!({"invoice_number": format!("Folio fiscal: {UUID}")}))]
#[case::rfc_with_hyphens(json!({"vendor_tax_id": "VISM-990101-474"}))]
#[case::rfc_with_a_label(json!({"vendor_tax_id": "RFC: VISM990101474"}))]
#[case::the_lower_total_differs(json!({"total": 1160.0, "summary": {"total": 999.0}}))]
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
#[case::other_word(json!({"total": 400.0, "currency": "francs"}), "currency")]
#[case::other_words(json!({"total": 400.0, "currency": "Schweizer Franken"}), "currency")]
#[case::dollars(json!({"total": 400.0, "currency": "US Dollar"}), "currency")]
#[case::pounds(json!({"total": 400.0, "currency": "pounds"}), "currency")]
#[case::pesos(json!({"total": 400.0, "currency": "Pesos mexicanos"}), "currency")]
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

/// An IBAN, a BIC and a currency can be written in many ways.
#[rstest]
#[case::iban_with_hard_spaces("iban", "CH64\u{a0}3196\u{a0}1000\u{a0}0044\u{a0}2155\u{a0}7")]
#[case::iban_with_a_label("iban", "IBAN: ch64 3196 1000 0044 2155 7")]
#[case::iban_with_hyphens("iban", "CH64-3196-1000-0044-2155-7")]
#[case::bic("bic", "bhbldehhxxx")]
#[case::bic_with_a_label("bic", "BIC/SWIFT: BHBL DE HH")]
#[case::code_and_sign("currency", "EUR €")]
#[case::sign_and_code("currency", "€ (EUR)")]
#[case::full_stop("currency", "EUR.")]
#[case::word("currency", "Euro")]
#[case::not_available("currency", "n/a")]
#[case::to_be_done("currency", "TBD")]
#[case::other_words("currency", "local currency")]
#[case::code_among_words("currency", "all prices in EUR")]
fn another_way_of_writing_is_no_contradiction(#[case] name: &str, #[case] read: &str) {
    assert_eq!(contradicting(&json!({ name: read }), &sepa()), "");
}

/// A currency that nobody knows says nothing, so the totals are still compared.
#[test]
fn an_unknown_currency_does_not_hide_the_total() {
    let extracted = json!({"currency": "n/a", "total": 1.0});
    assert_eq!(contradicting(&extracted, &sepa()), "total");
}

#[rstest]
#[case::plain("1160.00", &[1160.0])]
#[case::no_decimals("1160", &[1160.0])]
#[case::english("1,160.00", &[1160.0])]
#[case::german("1.160,00", &[1160.0])]
#[case::swiss("CHF 1'160.00", &[1160.0])]
#[case::swiss_typographic("1’160.00 Fr.", &[1160.0])]
#[case::swiss_whole("1160.-", &[1160.0])]
#[case::spaces("1 160,00 €", &[1160.0])]
#[case::hard_spaces("1\u{202f}160,00\u{a0}EUR", &[1160.0])]
#[case::mexican("$1,160.00 M.N.", &[1160.0])]
#[case::large("1,234,567.89", &[1_234_567.89])]
#[case::two_readings("1.160", &[1160.0, 1.16])]
#[case::two_readings_with_a_comma("1,160", &[1160.0, 1.16])]
#[case::pesos("1,160.00 pesos", &[1160.0])]
#[case::negative("-1160.00", &[-1160.0])]
#[case::minus_behind("1160.00-", &[-1160.0])]
#[case::minus_behind_and_currency("1.160,00- EUR", &[-1160.0])]
#[case::in_brackets("(1160.00)", &[-1160.0])]
#[case::currency_in_brackets("1160.00 (MXN)", &[1160.0])]
fn an_amount_written_as_text_is_compared(#[case] read: &str, #[case] amounts: &[f64]) {
    let extracted = json!({"fields": {"total": read}});
    let code = |total: f64| match cfdi() {
        FinancialQrPayload::MexicanSatCfdi(cfdi) => {
            FinancialQrPayload::MexicanSatCfdi(MexicanSatCfdiPayload { total, ..cfdi })
        }
        other => other,
    };
    for amount in amounts {
        assert_eq!(contradicting(&extracted, &code(*amount)), "", "{amount}");
    }
    for other in [11600.0, -amounts[0]] {
        assert_eq!(contradicting(&extracted, &code(other)), "fields.total");
    }
}

#[rstest]
#[case::words("about 1,000")]
#[case::percent("16 %")]
#[case::pieces("3 pcs")]
#[case::two_numbers("1000.00 / 1160.00")]
#[case::mixed_up("1.160.00")]
#[case::wrong_groups("11,60,0")]
#[case::date("2026-10-12")]
#[case::fraction("100/200")]
#[case::range("100-200")]
#[case::no_number("n/a")]
fn a_text_that_is_no_amount_is_not_compared(#[case] read: &str) {
    assert_eq!(contradicting(&json!({ "total": read }), &cfdi()), "");
}

/// The code of a payment receipt always says 0.
#[test]
fn a_cfdi_over_0_says_nothing_about_the_total() {
    let extracted = json!({"total": 1160.0});
    assert_eq!(
        contradicting(&extracted, &cfdi_with("0", "BBB020202BBB")),
        ""
    );
}

#[rstest]
#[case::public("XAXX010101000")]
#[case::abroad("XEXX010101000")]
fn a_general_rfc_contradicts_nothing(#[case] receiver: &str) {
    let extracted = json!({"customer_tax_id": "US-12-3456789"});
    assert_eq!(
        contradicting(&extracted, &cfdi_with("1160.00", receiver)),
        ""
    );
}

const OTHER_IBAN: &str = "DE71110220330123456789";

/// A code asks to pay to the creditor, and a bare `iban` can be that of the payer.
#[rstest]
#[case::the_only_one(json!({"iban": OTHER_IBAN, "bic": "TESTDEFF"}), "iban bic")]
#[case::beside_that_of_the_payer(
    json!({"iban": OTHER_IBAN, "bic": "TESTDEFF", "customer_iban": "ES9121000418450200051332"}), "iban bic"
)]
#[case::beside_the_part_of_the_payer(
    json!({"iban": OTHER_IBAN, "customer": {"iban": "ES9121000418450200051332"}}), "iban"
)]
#[case::beside_one_in_a_list(
    json!({"iban": OTHER_IBAN, "bank_accounts": [{"iban": "ES9121000418450200051332"}]}), "iban"
)]
#[case::beside_the_name_of_a_bank(json!({"iban": OTHER_IBAN, "iban_bank_name": "Deutsche Bank Frankfurt"}), "iban")]
#[case::twice_with_a_label(
    json!({"iban": format!("IBAN {OTHER_IBAN}"), "payment": {"iban": OTHER_IBAN}}), "iban"
)]
#[case::the_code_names_another_one_of_the_document(
    json!({"iban": OTHER_IBAN, "bic": "TESTDEFF", "bank_accounts": [{"iban": "IBAN CH64 3196 1000 0044 2155 7"}]}), ""
)]
#[case::beside_the_field_for_the_code(json!({"iban": OTHER_IBAN, "qr_iban": "CH6431961000004421557"}), "iban")]
#[case::beside_the_part_for_the_code(
    json!({"iban": OTHER_IBAN, "qr_code": {"iban": "CH6431961000004421557"}}), "iban"
)]
#[case::the_customer_has_the_account_of_the_code(
    json!({"iban": OTHER_IBAN, "customer_iban": "CH6431961000004421557"}), ""
)]
#[case::right_beside_another(
    json!({"iban": "CH6431961000004421557", "bic": "TESTDEFF", "customer_iban": OTHER_IBAN}), "bic"
)]
#[case::of_the_supplier(json!({"supplier_iban": OTHER_IBAN}), "supplier_iban")]
#[case::in_the_part_of_the_supplier(json!({"supplier": {"iban": OTHER_IBAN}}), "supplier.iban")]
#[case::the_same_twice(json!({"iban": OTHER_IBAN, "account": {"iban": "DE71 1102 2033 0123 4567 89"}}), "iban")]
#[case::beside_a_mark(json!({"iban": OTHER_IBAN, "iban_checked": "yes"}), "iban")]
#[case::named(json!({"vendor_iban": OTHER_IBAN, "iban": "ES9121000418450200051332"}), "vendor_iban")]
#[case::in_the_part_of_the_vendor(json!({"vendor": {"iban": OTHER_IBAN}, "iban": "ES9121000418450200051332"}), "vendor.iban")]
#[case::named_and_right(json!({"creditor_iban": "CH6431961000004421557", "iban": OTHER_IBAN}), "")]
#[case::of_the_customer(json!({"customer_iban": OTHER_IBAN}), "")]
fn only_the_account_of_the_creditor_is_compared(#[case] extracted: Value, #[case] expected: &str) {
    assert_eq!(contradicting(&extracted, &sepa()), expected);
}

fn message(extracted: &Value, code: &FinancialQrPayload) -> String {
    contradictions(extracted, code)[0].error_message.clone()
}

#[rstest]
#[case::currency(
    json!({"total": 1160.0, "currency": "U\nSD USD"}), "The extracted `currency` is U\\nSD USD, but a SEPA payment code says EUR"
)]
#[case::amount_as_it_was_read(
    json!({"total": "1,160.00"}), "The extracted `total` is 1,160.00, but a SEPA payment code says 400"
)]
#[case::apostrophe(
    json!({"total": "1'160.00"}), "The extracted `total` is 1'160.00, but a SEPA payment code says 400"
)]
#[case::name_with_control_characters(
    json!({"fields": {"\u{1b}total\n": 1160.0}}),
    "The extracted `fields.\\u{1b}total\\n` is 1160, but a SEPA payment code says 400"
)]
#[case::iban_in_part(
    json!({"iban": "IBAN DE71 1102 2033 0123 4567 89"}),
    "The extracted `iban` is DE71…6789, but a SEPA payment code says CH64…1557"
)]
#[case::iban_that_looks_the_same(
    json!({"iban": "CH6431961000004491557"}),
    "The extracted `iban` is CH64…1557, but a SEPA payment code says CH64…1557 (they differ in the part that is not shown)"
)]
#[case::short(
    json!({"iban": "CH64319"}), "The extracted `iban` is … (7 characters), but a SEPA payment code says CH64…1557"
)]
fn the_message_names_both_values_and_the_code(#[case] extracted: Value, #[case] expected: &str) {
    assert_eq!(message(&extracted, &sepa()), expected);
}

#[test]
fn an_rfc_is_shown_in_part() {
    let extracted = json!({"vendor_tax_id": "AAA010101AAA"});
    assert_eq!(
        message(&extracted, &cfdi()),
        "The extracted `vendor_tax_id` is AAA0…1AAA, but a CFDI code of the SAT says VISM…1474"
    );
}

//! A field that the code does not hold is never filled in: it is `None`, or the code is refused when its
//! standard requires the field.

use docula_vision_codes::{FinancialQrPayload, parse_financial_payload};
use rstest::rstest;
use serde_json::{Value, json};

/// The fields of the payload, or `Null` when the code is refused.
fn read(raw: &str) -> Value {
    match parse_financial_payload(raw) {
        Some(FinancialQrPayload::SepaEpc(epc)) => json!(epc),
        Some(FinancialQrPayload::SwissQr(swiss)) => json!(swiss),
        Some(FinancialQrPayload::MexicanSatCfdi(cfdi)) => json!(cfdi),
        Some(FinancialQrPayload::Raw(raw)) => json!(raw),
        None => Value::Null,
    }
}

/// `lines` as a code, with some of them replaced.
fn code(lines: &[&str], changes: &[(usize, &str)]) -> String {
    let mut lines = lines.to_vec();
    for (index, value) in changes {
        lines[*index] = value;
    }
    lines.join("\n")
}

/// Longer than any field may be.
const TOO_LONG: &str = match str::from_utf8(&[b'x'; 150]) {
    Ok(text) => text,
    Err(_) => "",
};

/// EPC069-12 v3.1, section 2.3, example V1, with a remittance text added.
const EPC: [&str; 11] = [
    "BCD",
    "001",
    "1",
    "SCT",
    "BHBLDEHHXXX",
    "Franz Mustermänn",
    "DE71110220330123456789",
    "EUR12.3",
    "GDDS",
    "RF18539007547034",
    "Invoice 7",
];

#[test]
fn a_complete_epc_code_is_read() {
    let expected = json!({
        "service_tag": "BCD",
        "version": "001",
        "character_set": "1",
        "identification": "SCT",
        "bic": "BHBLDEHHXXX",
        "beneficiary_name": "Franz Mustermänn",
        "iban": "DE71110220330123456789",
        "amount": 12.3,
        "currency": "EUR",
        "purpose": "GDDS",
        "remittance_reference": "RF18539007547034",
        "remittance_text": "Invoice 7",
    });
    assert_eq!(read(&EPC.join("\n")), expected);
    assert_eq!(read(&EPC.join("\r\n")), expected);
}

#[rstest]
#[case::service_tag(0, "BCDX")]
#[case::no_version(1, "")]
#[case::unknown_version(1, "003")]
#[case::no_character_set(2, "")]
#[case::unknown_character_set(2, "9")]
#[case::no_identification(3, "")]
#[case::other_identification(3, "INST")]
#[case::no_bic_in_version_1(4, "")]
#[case::damaged_bic(4, "BHBL?EHH")]
#[case::bic_of_another_length(4, "BHBLDEH")]
#[case::no_name(5, "")]
#[case::no_iban(6, "")]
#[case::damaged_iban(6, "D?71110220330123456789")]
#[case::iban_too_short(6, "DE71")]
#[case::iban_too_long(6, "DE711102203301234567891102203301234")]
fn an_epc_code_without_a_required_field_is_refused(#[case] line: usize, #[case] value: &str) {
    assert_eq!(read(&code(&EPC, &[(line, value)])), Value::Null);
}

/// The fields after a lost line stand in the wrong place, and the form of a line shows it.
#[rstest]
#[case::empty_purpose_left_out(&["EUR12.3", "RF18539007547034"])]
#[case::amount_left_out(&["GDDS", "RF18539007547034", "Invoice 7"])]
#[case::empty_amount_and_purpose_left_out(&["RF18539007547034"])]
#[case::empty_amount_left_out(&["", "RF18539007547034", "Invoice 7"])]
#[case::amount_without_currency(&["12.3"])]
#[case::amount_in_another_currency(&["USD12.3"])]
#[case::purpose_with_other_characters(&["EUR12.3", "G-S"])]
#[case::text_in_the_place_of_the_reference(&["EUR12.3", "", "Invoice 7 of the customer Marie Louise"])]
#[case::text_longer_than_140(&["EUR12.3", "", "", &TOO_LONG[..141]])]
#[case::note_longer_than_70(&["EUR12.3", "", "", "", &TOO_LONG[..71]])]
#[case::a_line_too_many(&["EUR12.3", "", "", "", "", "more"])]
fn an_epc_code_with_a_line_out_of_place_is_refused(#[case] after_the_iban: &[&str]) {
    let lines = [&EPC[..7], after_the_iban].concat();
    assert_eq!(read(&lines.join("\n")), Value::Null);
}

#[test]
fn a_name_longer_than_70_characters_is_refused() {
    assert_eq!(read(&code(&EPC, &[(5, &TOO_LONG[..71])])), Value::Null);
    assert_eq!(read(&code(&SWISS, &[(5, &TOO_LONG[..71])])), Value::Null);
    let longest = "ä".repeat(70);
    assert_eq!(
        read(&code(&EPC, &[(5, &longest)]))["beneficiary_name"],
        longest
    );
    assert_eq!(
        read(&code(&SWISS, &[(5, &longest)]))["creditor_name"],
        longest
    );
}

#[test]
fn an_epc_code_that_ends_before_the_iban_is_refused() {
    assert_eq!(read(&EPC[..6].join("\n")), Value::Null);
}

#[rstest]
#[case::missing("")]
#[case::currency_alone("EUR")]
#[case::damaged("EUR12.x")]
#[case::decimal_comma("EUR12,30")]
#[case::not_a_number("EURNaN")]
#[case::infinite("EURinf")]
#[case::exponent("EUR1e3")]
#[case::negative("EUR-5.00")]
#[case::zero("EUR0.00")]
#[case::above_the_maximum("EUR1000000000.00")]
#[case::fractions_of_a_cent("EUR12.345")]
fn an_epc_amount_that_cannot_be_read_is_missing_with_its_currency(#[case] amount: &str) {
    let payload = read(&code(&EPC, &[(7, amount)]));
    assert_eq!(payload["iban"], "DE71110220330123456789");
    assert_eq!(payload["amount"], Value::Null);
    assert_eq!(payload["currency"], Value::Null);
}

/// The last filled line of an EPC code is the last line, and version 002 needs no BIC.
#[test]
fn an_epc_code_may_end_after_the_iban() {
    let payload = read(&code(&EPC[..7], &[(1, "002"), (4, "")]));
    assert_eq!(payload["beneficiary_name"], "Franz Mustermänn");
    for field in [
        "bic",
        "amount",
        "currency",
        "purpose",
        "remittance_reference",
        "remittance_text",
    ] {
        assert_eq!(payload[field], Value::Null, "{field}");
    }
}

/// IG QR-bill v2.4, table 8: the positions in the comments are the lines of the table minus one.
const SWISS: [&str; 31] = [
    "SPC",                         // 0 QR type
    "0200",                        // 1 version
    "1",                           // 2 coding
    "CH6431961000004421557",       // 3 IBAN
    "S",                           // 4 address type of the creditor
    "Muster Krankenkasse",         // 5 name
    "Musterstrasse",               // 6 street
    "12",                          // 7 building number
    "8000",                        // 8 postal code
    "Seldwyla",                    // 9 town
    "CH",                          // 10 country
    "",                            // 11 ultimate creditor, must stay empty
    "",                            //
    "",                            //
    "",                            //
    "",                            //
    "",                            //
    "",                            // 17
    "50.00",                       // 18 amount
    "CHF",                         // 19 currency
    "S",                           // 20 ultimate debtor
    "Sarah Beispiel",              //
    "Mustergasse",                 //
    "1",                           //
    "8000",                        //
    "Seldwyla",                    //
    "CH",                          // 26
    "QRR",                         // 27 reference type
    "000000000000000000000000000", // 28 reference
    "Rechnung 7",                  // 29 message
    "EPD",                         // 30 trailer
];

#[test]
fn a_complete_swiss_code_is_read() {
    let expected = json!({
        "version": "0200",
        "currency": "CHF",
        "amount": 50.0,
        "iban": "CH6431961000004421557",
        "creditor_name": "Muster Krankenkasse",
        "creditor_address": "Musterstrasse 12, 8000 Seldwyla, CH",
        "reference": "000000000000000000000000000",
        "message": "Rechnung 7",
    });
    assert_eq!(read(&SWISS.join("\n")), expected);
    let with_billing_information = [&SWISS[..], &["//S1/10/7"]].concat().join("\r\n");
    assert_eq!(read(&with_billing_information), expected);
}

#[rstest]
#[case::structured_without_a_street(&[(6, ""), (7, "")], "8000 Seldwyla, CH")]
#[case::combined(
    &[(4, "K"), (6, "Musterstrasse 12"), (7, "8000 Seldwyla"), (8, ""), (9, "")],
    "Musterstrasse 12, 8000 Seldwyla, CH"
)]
fn the_address_of_a_swiss_creditor_holds_what_the_code_holds(
    #[case] changes: &[(usize, &str)],
    #[case] address: &str,
) {
    let payload = read(&code(&SWISS, changes));
    assert_eq!(payload["creditor_name"], "Muster Krankenkasse");
    assert_eq!(payload["creditor_address"], address);
}

#[rstest]
#[case::qr_type(&[(0, "SPCX")])]
#[case::no_version(&[(1, "")])]
#[case::unknown_version(&[(1, "0300")])]
#[case::no_coding(&[(2, "")])]
#[case::no_iban(&[(3, "")])]
#[case::damaged_iban(&[(3, "CH64319610000044215?7")])]
#[case::iban_too_short(&[(3, "CH643196100000442155")])]
#[case::iban_of_another_country(&[(3, "DE7111022033012345678")])]
#[case::no_address_type(&[(4, "")])]
#[case::no_creditor(&[(5, "")])]
#[case::no_postal_code(&[(8, "")])]
#[case::no_town(&[(9, "")])]
#[case::combined_without_the_second_line(&[(4, "K"), (7, ""), (8, ""), (9, "")])]
#[case::no_country(&[(10, "")])]
#[case::damaged_country(&[(10, "C?")])]
#[case::street_too_long(&[(6, &TOO_LONG[..71])])]
#[case::postal_code_too_long(&[(8, &TOO_LONG[..17])])]
#[case::town_too_long(&[(9, &TOO_LONG[..36])])]
#[case::qr_reference_too_short(&[(28, "00000820779122585742128669")])]
#[case::qr_reference_with_letters(&[(28, "00000820779122585742128669X")])]
#[case::creditor_reference_too_long(&[(27, "SCOR"), (28, "RF185390075470345390075470")])]
#[case::creditor_reference_damaged(&[(27, "SCOR"), (28, "RF18?539007547034")])]
#[case::no_currency(&[(19, "")])]
#[case::other_currency(&[(19, "USD")])]
#[case::no_reference_type(&[(27, "")])]
#[case::reference_type_without_a_reference(&[(28, "")])]
#[case::no_trailer(&[(30, "")])]
fn a_swiss_code_without_a_required_field_is_refused(#[case] changes: &[(usize, &str)]) {
    assert_eq!(read(&code(&SWISS, changes)), Value::Null);
}

/// All lines after the lost one have moved up, so none of them can be trusted.
#[rstest]
#[case::a_line_is_lost(&[&SWISS[..11], &SWISS[12..]].concat())]
#[case::the_end_is_lost(&SWISS[..19])]
fn a_swiss_code_with_lost_lines_is_refused(#[case] lines: &[&str]) {
    assert_eq!(read(&lines.join("\n")), Value::Null);
}

#[rstest]
#[case::missing("", Value::Null)]
#[case::damaged("5O.00", Value::Null)]
#[case::not_a_number("NaN", Value::Null)]
#[case::above_the_maximum("1000000000.00", Value::Null)]
#[case::fractions_of_a_cent("50.005", Value::Null)]
#[case::not_for_payment("0.00", json!(0.0))]
#[case::the_maximum("999999999.99", json!(999_999_999.99))]
fn a_swiss_amount_is_what_the_code_holds(#[case] amount: &str, #[case] expected: Value) {
    let payload = read(&code(&SWISS, &[(18, amount)]));
    assert_eq!(payload["currency"], "CHF");
    assert_eq!(payload["amount"], expected);
}

#[test]
fn a_swiss_code_without_reference_and_message_is_read() {
    let payload = read(&code(&SWISS, &[(27, "NON"), (28, ""), (29, "")]));
    assert_eq!(payload["iban"], "CH6431961000004421557");
    assert_eq!(payload["reference"], Value::Null);
    assert_eq!(payload["message"], Value::Null);
}

/// `NON` says that there is no reference, and a message has at most 140 characters.
#[test]
fn a_swiss_field_that_must_be_empty_or_is_too_long_is_missing() {
    let payload = read(&code(&SWISS, &[(27, "NON"), (29, &TOO_LONG[..141])]));
    assert_eq!(payload["iban"], "CH6431961000004421557");
    assert_eq!(payload["reference"], Value::Null);
    assert_eq!(payload["message"], Value::Null);
}

#[test]
fn a_swiss_creditor_reference_is_read() {
    let payload = read(&code(&SWISS, &[(27, "SCOR"), (28, "RF18539007547034")]));
    assert_eq!(payload["reference"], "RF18539007547034");
}

const UUID: &str = "5803EB8D-81CD-4557-8719-26632D2FA434";

/// The example of Anexo 20 (2022), section I.D, with some parameters replaced; `None` leaves one out.
fn cfdi(changes: &[(&str, Option<&str>)]) -> String {
    let parameters = [
        ("id", UUID),
        ("re", "VISM990101474"),
        ("rr", "XAXX010101000"),
        ("tt", "0000014300.000000"),
        ("fe", "rH8/bw=="),
    ];
    let query: Vec<String> = parameters
        .into_iter()
        .filter_map(|(key, value)| {
            let change = changes.iter().find(|(changed, _)| *changed == key);
            let value = change.map_or(Some(value), |(_, value)| *value)?;
            Some(format!("{key}={value}"))
        })
        .collect();
    format!(
        "https://verificacfdi.facturaelectronica.sat.gob.mx/default.aspx?{}",
        query.join("&")
    )
}

#[test]
fn a_complete_cfdi_code_is_read() {
    let expected = json!({
        "uuid": UUID,
        "rfc_issuer": "VISM990101474",
        "rfc_receiver": "XAXX010101000",
        "total": 14300.0,
        "fe": "rH8/bw==",
    });
    assert_eq!(read(&cfdi(&[])), expected);
}

#[rstest]
#[case::uuid("id", "5803EB8D-81CD-4557-8719")]
#[case::uuid_with_a_wrong_digit("id", "5803EB8D-81CD-4557-8719-26632D2FA43X")]
#[case::issuer("re", "VISM9901")]
#[case::receiver("rr", "XAXX01010100")]
#[case::total("tt", "14300.0O")]
#[case::total_not_a_number("tt", "NaN")]
#[case::total_infinite("tt", "inf")]
#[case::total_with_exponent("tt", "1e3")]
#[case::total_with_a_comma("tt", "14,300.00")]
#[case::total_negative("tt", "-14300.00")]
#[case::total_with_too_many_decimals("tt", "1.0000001")]
#[case::total_that_would_be_rounded("tt", "12345678901234.567")]
fn a_cfdi_code_without_a_readable_required_field_is_refused(
    #[case] key: &str,
    #[case] damaged: &str,
    #[values("missing", "empty", "damaged")] state: &str,
) {
    let value = match state {
        "missing" => None,
        "empty" => Some(""),
        _ => Some(damaged),
    };
    assert_eq!(read(&cfdi(&[(key, value)])), Value::Null);
}

#[rstest]
#[case::missing(None)]
#[case::empty(Some(""))]
#[case::cut_off(Some("rH8/"))]
fn a_cfdi_code_without_the_end_of_the_seal_says_so(#[case] fe: Option<&str>) {
    let payload = read(&cfdi(&[("fe", fe)]));
    assert_eq!(payload["uuid"], UUID);
    assert_eq!(payload["fe"], Value::Null);
}

/// A payment receipt (type P) has a total of zero, which is not the same as no total.
#[rstest]
#[case::zero("0", 0.0)]
#[case::six_decimals("1234.560001", 1234.560_001)]
#[case::large("999999999.999999", 999_999_999.999_999)]
#[case::larger_without_cents("12345678901234.000000", 12_345_678_901_234.0)]
fn a_cfdi_total_is_what_the_code_holds(#[case] total: &str, #[case] expected: f64) {
    assert_eq!(read(&cfdi(&[("tt", Some(total))]))["total"], expected);
}

/// Nobody knows which of two values is right.
#[rstest]
#[case::uuid("id=11111111-81CD-4557-8719-26632D2FA434")]
#[case::issuer("re=AAA010101AAA")]
#[case::receiver("rr=AAA010101AAA")]
#[case::total("tt=999.0")]
#[case::damaged_total("tt=14300.O")]
fn a_cfdi_code_with_two_values_for_a_field_is_refused(#[case] second: &str) {
    assert_eq!(read(&format!("{}&{second}", cfdi(&[]))), Value::Null);
}

#[test]
fn a_cfdi_code_with_the_same_value_twice_is_read() {
    let payload = read(&format!("{}&tt=14300.00&re=VISM990101474", cfdi(&[])));
    assert_eq!(payload["total"], 14300.0);
    assert_eq!(payload["rfc_issuer"], "VISM990101474");
}

/// An RFC may hold `&` and `Ñ`; a wrong or cut RFC must not be the result.
#[rstest]
#[case::written_as_it_is("A&Ñ010101AAA")]
#[case::percent_encoded("A%26%C3%91010101AAA")]
#[case::as_in_xml("A&amp;Ñ010101AAA")]
fn an_rfc_with_special_letters_is_read(#[case] rfc: &str) {
    let payload = read(&cfdi(&[("re", Some(rfc))]));
    assert_eq!(payload["rfc_issuer"], "A&Ñ010101AAA");
}

/// Numbers of 1D barcodes and other texts are not payments, even when they begin like one.
#[rstest]
#[case::ean13("7501031311309")]
#[case::code128("DOCULA99")]
#[case::begins_like_epc("BCD0012345")]
#[case::begins_like_swiss("SPC-0200-1")]
#[case::link("https://www.sat.gob.mx/home")]
fn other_codes_have_no_payment_fields(#[case] raw: &str) {
    assert_eq!(read(raw), Value::Null);
}

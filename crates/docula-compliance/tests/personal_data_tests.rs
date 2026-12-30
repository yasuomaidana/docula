//! Values that are replaced inside a longer text, such as the content of an optical code, and those that stay.

mod common;

use common::{Numbers, REDACTOR, card, grouped};
use docula_compliance::mask_personal_data;
use rstest::rstest;

fn masked(text: &str) -> String {
    REDACTOR.mask("", text, "#").text
}

#[rstest]
#[case::card("4111111111111111", "#")]
#[case::card_in_a_link(
    "https://pay.example/?pan=4111111111111111&exp=12",
    "https://pay.example/?pan=#&exp=12"
)]
#[case::long_card_in_groups("Pago 6222 0202 0011 2345 679 OK", "Pago # OK")]
#[case::card_with_points("a|4111.1111.1111.1111|b", "a|#|b")]
#[case::encoded_card(
    "https://x.example/?a=1&c=4111%201111%201111%201111&d=2",
    "https://x.example/?a=1&#&d=2"
)]
#[case::hidden_signs("tel:+52\u{200B}55\u{200B}1234\u{200B}5678", "#")]
#[case::iban("DE89370400440532013000", "#")]
#[case::iban_in_groups("IBAN AT61 1904 3002 3457 3201 BIC TESTATWW", "IBAN # BIC TESTATWW")]
#[case::small_iban("iban=de89370400440532013000&x=1", "iban=#&x=1")]
#[case::iban_that_fails_the_check("BCD\nES1234567890123456789012\nEUR450.75", "BCD\n#\nEUR450.75")]
#[case::clabe("Pago a 646180111800000017 hoy", "Pago a # hoy")]
#[case::named_account(
    "bank://pay?name=X&account=1234567&BLZ=1",
    "bank://pay?name=X&account=#&BLZ=1"
)]
#[case::konto("Konto-Nr. 532013000 bei der Bank", "Konto-Nr. # bei der Bank")]
#[case::cfdi(
    "https://v.example/default.aspx?id=5F0C1A2B-4111-4111-8111-111111111111&re=AAA010101AAA&rr=CACX7605101P8&tt=0000001234.560000&fe=a1B2c3==",
    "https://v.example/default.aspx?id=5F0C1A2B-4111-4111-8111-111111111111&re=#&rr=#&tt=0000001234.560000&fe=a1B2c3=="
)]
#[case::rfc_with_ampersand("&re=A&B010101AAA&rr=XAXX010101000", "&re=#&rr=#")]
#[case::rfcs_side_by_side("RFC: AAA010101AAA CACX7605101P8", "RFC: # #")]
#[case::curp("CURP GOMC800101HDFRRL09", "CURP #")]
#[case::vat("USt-IdNr. DE123456789", "USt-IdNr. #")]
#[case::spanish_nif(
    "https://v.example/qr?nif=B12345678&numserie=A-1&importe=121.00",
    "https://v.example/qr?nif=#&numserie=A-1&importe=121.00"
)]
#[case::portugal("A:500000000*B:999999990*C:PT*D:FS", "A:#*B:#*C:PT*D:FS")]
#[case::swiss_bill(
    "//S1/10/10201409/11/190512/30/106017086/31/180508",
    "//S1/10/10201409/11/190512/30/#/31/180508"
)]
#[case::brazil("CNPJ 45.997.418/0001-53", "CNPJ #")]
#[case::ssn("SSN 123-45-6789", "SSN #")]
#[case::phone("tel:5512345678", "tel:#")]
#[case::phone_of_a_contact(
    "BEGIN:VCARD\r\nTEL;TYPE=CELL:55 1234 5678\r\nEND:VCARD",
    "BEGIN:VCARD\r\nTEL;TYPE=CELL:#\r\nEND:VCARD"
)]
#[case::phone_in_the_next_column("Tel.    5512345678", "Tel.    #")]
#[case::phones("Tel. 55 1234 5678 / 55 8765 4321", "Tel. #")]
#[case::phone_with_country("Llame al +52 (55) 1234-5678.", "Llame al #.")]
#[case::phone_with_brackets("(55) 1234-5678", "#")]
#[case::phone_alone("55 1234 5678", "#")]
#[case::messenger("https://wa.me/5215512345678", "https://wa.me/#")]
#[case::email("mailto:jane.doe+x@mail.example.com?subject=Hi", "mailto:#?subject=Hi")]
#[case::encoded_email(
    "https://x.example/?m=jane%40example.com&n=1",
    "https://x.example/?#&n=1"
)]
fn personal_data_is_replaced(#[case] text: &str, #[case] expected: &str) {
    assert_eq!(masked(text), expected);
}

/// What a document needs and what is none of these values.
#[rstest]
#[case::link("https://example.com/t/abc?id=4521&lang=es")]
#[case::creditor_reference("RF18539007547034")]
#[case::swiss_reference("210000000003139471430009017")]
#[case::uuid("5f0c1a2b-4111-4111-8111-be0123456789")]
#[case::amounts("SUBTOTAL 1,034.48 IVA 165.52 TOTAL 1,200.00")]
#[case::tax_as_an_amount("IVA 160.00 1160.00")]
#[case::large_tax("IVA 1234567.89")]
#[case::bill_of_a_table("Total de la cuenta 450.00 522.00")]
#[case::large_amount("Cuenta 1234567.00")]
#[case::article("7501055300075 COCA COLA 37.00")]
#[case::date("2026-12-30T12:05:50")]
#[case::price_at("2 @ 3.50")]
#[case::wifi("WIFI:T:WPA;S:Cafe;P:secret;;")]
#[case::hundred_percent("100% Baumwolle & 5%")]
#[case::folio("Folio A-4500123456")]
#[case::certificate("No. certificado 00001000000504465028")]
#[case::lines("SPC\r\n0200\r\n1\r\n\r\nCH\r\nEPD\r\n")]
#[case::empty("")]
fn everything_else_stays(#[case] text: &str) {
    let masked = REDACTOR.mask("", text, "#");
    assert_eq!(masked.text, text);
    assert!(!masked.is_doubtful);
}

#[rstest]
#[case::phone("customerPhone", "5512345678", "#")]
#[case::account("account_number", "12345678", "#")]
#[case::tax("vat_id", "123456789", "#")]
#[case::label("Teléfono:", "5512345678", "#")]
#[case::folio("folio", "5512345678", "5512345678")]
#[case::tax_amount("tax", "1234567", "1234567")]
fn the_name_of_a_text_tells_what_it_is(
    #[case] name: &str,
    #[case] text: &str,
    #[case] expected: &str,
) {
    assert_eq!(REDACTOR.mask(name, text, "#").text, expected);
    assert_eq!(mask_personal_data(name, text, "#"), expected);
}

/// The line of a page has its cards judged span by span, so the columns of a table are not judged again.
#[test]
fn the_line_of_a_page_keeps_its_columns() {
    let line = "4500 1200 3400 2100 Tel. 5512345678";
    let expected = "4500 1200 3400 2100 Tel. #";
    assert_eq!(mask_personal_data("", line, "#"), expected);
}

#[rstest]
fn a_card_number_is_replaced_in_every_code(
    #[values("4-4-4-4", "8-8", "16")] sizes: &str,
    #[values("", " ", "-", ".")] separator: &str,
    #[values(
        "{}",
        "https://x.example/p?c={}&d=2",
        "MECARD:N:Doe;NOTE:{};;",
        "a\n{}\n37.00"
    )]
    text: &str,
) {
    let mut numbers = Numbers(5);
    for _ in 0..100 {
        let number = card(&numbers.digits("5", 15));
        let text_of = |value: &str| text.replace("{}", value);
        let masked = REDACTOR.mask("", &text_of(&grouped(&number, sizes, separator)), "#");
        assert_eq!(masked.text, text_of("#"), "{number}");
    }
}

#[rstest]
#[case::sure("4111111111111111", false)]
#[case::fails_the_check("4111111111111112", true)]
#[case::iban("DE89370400440532013000", false)]
fn a_number_that_may_be_no_card_is_reported(#[case] text: &str, #[case] is_doubtful: bool) {
    assert_eq!(REDACTOR.mask("", text, "#").is_doubtful, is_doubtful);
}

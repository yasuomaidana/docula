//! Values that are replaced inside a longer text, such as the content of an optical code, and those that stay.

mod common;

use common::{Numbers, REDACTOR, card, grouped};
use docula_compliance::{ActionDirective, CensorPattern, ComplianceRedactor};
use rstest::rstest;

const CFDI: &str = "https://v.example/default.aspx?id=5F0C1A2B-4111-4111-8111-111111111111&re=AAA010101AAA&rr=XAXX010101000&tt=0000001234.560000&fe=a1B2c3==";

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
#[case::iban("DE89370400440532013000", "#")]
#[case::iban_in_a_link(
    "https://x.example/?iban=DE89370400440532013000&x=1",
    "https://x.example/?iban=#&x=1"
)]
#[case::iban_in_a_payment_code(
    "BCD\r\n  ES1234567890123456789012 \r\nEUR450.75",
    "BCD\r\n  # \r\nEUR450.75"
)]
#[case::clabe_that_may_be_a_card("Pago a 646180111800000017 hoy", "Pago a # hoy")]
#[case::ssn("SSN 123-45-6789 ok", "SSN # ok")]
#[case::iban_in_a_payto_link(
    "payto://iban/DE75512108001245126199?amount=EUR:200",
    "payto://iban/#?amount=EUR:200"
)]
#[case::iban_with_a_bic(
    "SPD*1.0*ACC:CZ5855000000001265098001+RZBCCZPP*AM:480.50*CC:CZK",
    "SPD*1.0*ACC:#+RZBCCZPP*AM:480.50*CC:CZK"
)]
#[case::iban_in_json(r#"{"iban":"DE89370400440532013000"}"#, r##"{"iban":"#"}"##)]
#[case::iban_in_xml("<iban>DE89370400440532013000</iban>", "<iban>#</iban>")]
#[case::iban_in_brackets("[DE89370400440532013000] (DE89370400440532013000)", "[#] (#)")]
#[case::iban_before_a_point("IBAN:DE89370400440532013000.", "IBAN:#.")]
#[case::card_in_two_rows("4111 1111\n1111 1111", "#\n#")]
#[case::card_in_two_rows_of_a_text(
    "Tarjeta VISA\r\n4111 1111\r\n1111 1111\r\nTotal 37.00",
    "Tarjeta VISA\r\n#\r\n#\r\nTotal 37.00"
)]
#[case::card_in_four_rows("4111\n1111\n1111\n1111", "#\n#\n#\n#")]
#[case::card_in_billing_information(
    "//S1/10/10201409/20/4111111111111111/31/180508",
    "//S1/10/10201409/20/#/31/180508"
)]
fn what_a_page_hides_is_replaced(#[case] text: &str, #[case] expected: &str) {
    assert_eq!(REDACTOR.mask("", text, "#").text, expected);
}

/// The page shows these to the model, so a code does too.
#[rstest]
#[case::cfdi(CFDI)]
#[case::rfc("RFC: AAA010101AAA")]
#[case::phone("BEGIN:VCARD\r\nTEL:5512345678\r\nEND:VCARD")]
#[case::email("mailto:jane@example.com?subject=Hi")]
#[case::encoded_email("https://x.example/?m=jane%40example.com&n=1")]
#[case::named_clabe("CLABE 646180111800000017")]
#[case::link("https://example.com/t/abc?id=4521&lang=es")]
#[case::swiss_reference("210000000003139471430009017")]
#[case::uuid("5f0c1a2b-4111-4111-8111-be0123456789")]
#[case::amounts("SUBTOTAL 1,034.48 IVA 165.52 TOTAL 1,200.00")]
#[case::article("7501055300075 COCA COLA 37.00")]
#[case::certificate("No. certificado 00001000000504465028")]
#[case::hundred_percent("100% Baumwolle & 5%")]
#[case::lines("SPC\r\n0200\r\n1\r\n\r\nCH\r\nEPD\r\n")]
#[case::creditor_reference("RF18539007547034")]
#[case::creditor_reference_in_a_code("SCOR\nRF18539007547034\nEPD")]
#[case::billing_information(
    "//S1/10/10201409/11/190512/20/1400.000-53/30/106017086/31/180508/32/7.7/40/2:10;0:30"
)]
#[case::billing_information_like_a_card("//S1/10/4111/11/111111/30/111111")]
#[case::rows_of_numbers("4500\n1200\n3400\n12.00")]
#[case::empty("")]
fn everything_else_stays(#[case] text: &str) {
    let masked = REDACTOR.mask("", text, "#");
    assert_eq!(masked.text, text);
    assert!(!masked.is_doubtful);
}

/// The key of a value in JSON is like the label in front of it.
#[rstest]
#[case::account("clabe", "646180111800000017", "646180111800000017")]
#[case::account_without_a_name("number", "646180111800000017", "#")]
#[case::card("visaCard", "6304123456789012341", "#")]
#[case::number_without_a_name("number", "6304123456789012341", "6304123456789012341")]
#[case::article(
    "sku",
    "7501055300075 COCA COLA 37.00",
    "7501055300075 COCA COLA 37.00"
)]
fn the_name_of_a_text_counts_like_a_label(
    #[case] name: &str,
    #[case] text: &str,
    #[case] expected: &str,
) {
    assert_eq!(REDACTOR.mask(name, text, "#").text, expected);
}

/// A pattern of the user is tried on the whole text and, when it is made for a whole text, on each value in it.
#[rstest]
#[case::anywhere(r"[A-ZÑ&]{3,4}\d{6}[A-Z0-9]{3}")]
#[case::whole_text(r"^[A-ZÑ&]{3,4}\d{6}[A-Z0-9]{3}$")]
fn a_pattern_of_the_user_is_replaced_too(#[case] rfc: &str) {
    let rfc = CensorPattern::new("rfc", rfc, ActionDirective::Censor).expect("pattern");
    let mut redactor = ComplianceRedactor::default();
    redactor.add_pattern(rfc);
    let expected = CFDI
        .replace("AAA010101AAA", "#")
        .replace("XAXX010101000", "#");
    assert_eq!(redactor.mask("", CFDI, "#").text, expected);
}

/// A text that is known to be the number of an article.
#[test]
fn without_the_card_pattern_the_others_still_hold() {
    let redactor = REDACTOR.without_cards();
    let masked = redactor.mask("", "4111111111111111 123-45-6789", "#");
    assert_eq!(masked.text, "4111111111111111 #");
    assert!(!masked.is_doubtful);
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

/// A code is read without a mistake, so a number in a link that fails the check is no card.
#[rstest]
#[case::time("https://x.example/r?t=1735550000000&id=5", None)]
#[case::other_number("https://x.example/r?n=4111111111111112", None)]
#[case::in_a_path("https://x.example/r/4111111111111112/view", None)]
#[case::card(
    "https://x.example/r?n=4111111111111111&t=1",
    Some("https://x.example/r?n=#&t=1")
)]
#[case::card_with_a_rare_beginning(
    "https://x.example/r?n=135410014004955",
    Some("https://x.example/r?n=#")
)]
#[case::card_of_unionpay(
    "https://x.example/r?n=8171999927660000",
    Some("https://x.example/r?n=#")
)]
#[case::card_of_troy("https://x.example/r/9792030394440796", Some("https://x.example/r/#"))]
#[case::cut_by_a_blank(
    "https://x.example/r?c=4111111111111 111",
    Some("https://x.example/r?c=#")
)]
#[case::beside_other_digits("https://x.example/r/411/1111111111111", Some("https://x.example/r/#"))]
#[case::beside_the_name_of_a_card(
    "https://x.example/visa/4111111111111112",
    Some("https://x.example/visa/#")
)]
#[case::no_link("Folio 4111111111111112", Some("Folio #"))]
fn a_link_in_a_code_keeps_its_numbers(#[case] code: &str, #[case] masked: Option<&str>) {
    let result = REDACTOR.mask_code(code, "#");
    assert_eq!(result.text, masked.unwrap_or(code));
    if masked.is_none() {
        assert!(!result.is_doubtful);
    }
    assert_ne!(REDACTOR.mask("", code, "#").text, code, "read by OCR");
}

/// The billing information of a Swiss QR-bill is a list of numbers with `/` between them, as in a card.
#[test]
fn billing_information_is_no_card() {
    let mut numbers = Numbers(11);
    for _ in 0..500 {
        let (invoice, vat) = (numbers.digits("", 8), numbers.digits("1", 9));
        let (month, day) = (10 + numbers.below(3), 10 + numbers.below(18));
        let text =
            format!("//S1/10/{invoice}/11/19{month}{day}/30/{vat}/31/19{month}{day}/40/0:30");
        let masked = REDACTOR.mask("", &text, "#");
        assert_eq!(masked.text, text);
        assert!(!masked.is_doubtful, "{text}");
    }
}

/// Only the pattern for cards may leave out a number in a link.
#[rstest]
fn an_iban_in_a_link_of_a_code_is_replaced(
    #[values(
        "AT611904300234573201",
        "CH9300762011623852957",
        "GB29NWBK60161331926819",
        "DE89370400440532013000"
    )]
    iban: &str,
    #[values(
        "payto://iban/{}?amount=EUR:200",
        "https://x.example/?iban={}&x=1",
        "bank://singlepaymentsepa?name=Acme&iban={}"
    )]
    link: &str,
) {
    let code = link.replace("{}", iban);
    assert_eq!(REDACTOR.mask_code(&code, "#").text, link.replace("{}", "#"));
}

#[rstest]
#[case::anywhere(r"\b756\d{10}\b")]
#[case::whole_text(r"^\d{13}$")]
fn a_pattern_of_the_user_holds_in_a_link_of_a_code(#[case] number: &str) {
    let pattern = CensorPattern::new("ahv", number, ActionDirective::Censor).expect("pattern");
    let mut redactor = ComplianceRedactor::default();
    redactor.add_pattern(pattern);
    let masked = redactor.mask_code("https://x.example/?ahv=7569217076985&x=1", "#");
    assert_eq!(masked.text, "https://x.example/?ahv=#&x=1");
}

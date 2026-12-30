//! Payment codes complete an invoice. They never replace a value that was read from the document.
#![cfg(feature = "vision-codes")]

use docula_domains::invoice::{
    InvoiceData, MexicanSatCfdiPayload, PaymentInfo, SepaEpcPayload, SwissQrPayload,
};
use docula_schema::ValidationError;
use rstest::{fixture, rstest};

const IBAN: &str = "CH6431961000004421557";
const UUID: &str = "5803EB8D-81CD-4557-8719-26632D2FA434";

fn some(text: &str) -> Option<String> {
    Some(text.to_string())
}

fn invoice(currency: &str, total_amount: f64, payment_info: Option<PaymentInfo>) -> InvoiceData {
    InvoiceData {
        vendor_name: "Acme".to_string(),
        vendor_tax_id: None,
        invoice_number: None,
        issue_date: "2026-10-12".to_string(),
        due_date: None,
        currency: currency.to_string(),
        line_items: vec![],
        subtotal_amount: 0.0,
        tax_amount: 0.0,
        discount_amount: None,
        total_amount,
        payment_info,
    }
}

fn payment(iban: &str, bic: &str, name: &str, reference: &str) -> Option<PaymentInfo> {
    Some(PaymentInfo {
        iban: some(iban),
        bic: some(bic),
        beneficiary_name: some(name),
        reference: some(reference),
    })
}

#[fixture]
fn epc() -> SepaEpcPayload {
    SepaEpcPayload {
        service_tag: "BCD".to_string(),
        version: "002".to_string(),
        character_set: "1".to_string(),
        identification: "SCT".to_string(),
        bic: some("BHBLDEHHXXX"),
        beneficiary_name: "Acme GmbH".to_string(),
        iban: IBAN.to_string(),
        amount: Some(1160.0),
        currency: some("EUR"),
        purpose: None,
        remittance_reference: some("RF18539007547034"),
        remittance_text: some("Invoice 7"),
    }
}

#[fixture]
fn swiss() -> SwissQrPayload {
    SwissQrPayload {
        version: "0200".to_string(),
        currency: "CHF".to_string(),
        amount: Some(1160.0),
        iban: IBAN.to_string(),
        creditor_name: "Acme GmbH".to_string(),
        creditor_address: "8000 Seldwyla, CH".to_string(),
        reference: some("RF18539007547034"),
        message: None,
    }
}

#[fixture]
fn cfdi() -> MexicanSatCfdiPayload {
    MexicanSatCfdiPayload {
        uuid: UUID.to_string(),
        rfc_issuer: "VISM990101474".to_string(),
        rfc_receiver: "XAXX010101000".to_string(),
        total: 1160.0,
        fe: None,
    }
}

fn paths(contradictions: &[ValidationError]) -> Vec<&str> {
    let paths = contradictions.iter();
    paths.map(|error| error.field_path.as_str()).collect()
}

/// An amount that the code does not hold is not set, and neither is a currency.
#[rstest]
#[case::nothing_read("", 0.0)]
#[case::read("USD", 1160.0)]
fn a_code_without_an_amount_changes_neither_total_nor_currency(
    mut epc: SepaEpcPayload,
    #[case] currency: &str,
    #[case] total: f64,
) {
    (epc.amount, epc.currency, epc.bic) = (None, None, None);
    let mut invoice = invoice(currency, total, None);
    assert_eq!(invoice.apply_sepa_epc(&epc), []);
    assert_eq!(invoice.currency, currency);
    assert_eq!(invoice.total_amount, total);
    let payment = invoice.payment_info.expect("payment");
    assert_eq!(payment.iban.as_deref(), Some(IBAN));
    assert_eq!(payment.bic, None);
}

/// The code of a CFDI does not say the currency.
#[rstest]
#[case::not_read("")]
#[case::read("USD")]
fn a_cfdi_code_does_not_change_the_currency(cfdi: MexicanSatCfdiPayload, #[case] currency: &str) {
    let mut invoice = invoice(currency, 0.0, None);
    assert_eq!(invoice.apply_sat_cfdi(&cfdi), []);
    assert_eq!(invoice.currency, currency);
    assert_eq!(invoice.total_amount, 1160.0);
    assert_eq!(invoice.vendor_tax_id.as_deref(), Some("VISM990101474"));
    assert_eq!(invoice.invoice_number.as_deref(), Some(UUID));
}

#[rstest]
fn the_printed_values_win_over_a_cfdi_code_and_the_contradiction_is_reported(
    mut cfdi: MexicanSatCfdiPayload,
    #[values(1159.0, 1160.01)] total: f64,
) {
    cfdi.total = total;
    let mut invoice = invoice("MXN", 1160.0, None);
    invoice.vendor_tax_id = some("AAA010101AAA");
    invoice.invoice_number = some("A-7");
    let contradictions = invoice.apply_sat_cfdi(&cfdi);
    assert_eq!(invoice.total_amount, 1160.0);
    assert_eq!(invoice.vendor_tax_id.as_deref(), Some("AAA010101AAA"));
    // The printed number is the folio of the vendor, which the code does not hold.
    assert_eq!(invoice.invoice_number.as_deref(), Some("A-7"));
    assert_eq!(paths(&contradictions), ["total_amount", "vendor_tax_id"]);
    let message = &contradictions[0].error_message;
    assert!(message.contains("1160"), "{message}");
    assert!(message.contains(&total.to_string()), "{message}");
}

/// The first field may come from another code of the page, so the message does not claim that it was printed.
#[rstest]
fn two_codes_of_one_page_are_compared_with_each_other(
    mut epc: SepaEpcPayload,
    swiss: SwissQrPayload,
) {
    epc.remittance_text = None;
    let mut invoice = invoice("", 0.0, None);
    assert_eq!(invoice.apply_sepa_epc(&epc), []);
    let contradictions = invoice.apply_swiss_qr(&swiss);
    assert_eq!(paths(&contradictions), ["currency"]);
    assert_eq!(
        contradictions[0].error_message,
        "The invoice already holds EUR, and an optical code says CHF"
    );
}

/// 0.00 means "do not use for payment", it is not the total.
#[rstest]
#[case::printed(1160.0)]
#[case::not_read(0.0)]
fn a_swiss_code_that_is_not_for_payment_says_nothing_about_the_total(
    mut swiss: SwissQrPayload,
    #[case] total: f64,
) {
    swiss.amount = Some(0.0);
    let mut invoice = invoice("CHF", total, None);
    assert_eq!(invoice.apply_swiss_qr(&swiss), []);
    assert_eq!(invoice.total_amount, total);
}

/// A printed number in the form of a UUID is the folio that the code holds too.
#[rstest]
#[case::empty("", UUID, false)]
#[case::same_folio(
    "5803eb8d-81cd-4557-8719-26632d2fa434",
    "5803eb8d-81cd-4557-8719-26632d2fa434",
    false
)]
#[case::other_folio(
    "11111111-81CD-4557-8719-26632D2FA434",
    "11111111-81CD-4557-8719-26632D2FA434",
    true
)]
#[case::number_of_the_vendor("A-7", "A-7", false)]
fn the_folio_of_a_cfdi_is_completed_or_compared(
    cfdi: MexicanSatCfdiPayload,
    #[case] printed: &str,
    #[case] expected: &str,
    #[case] contradicts: bool,
) {
    let mut invoice = invoice("MXN", 1160.0, None);
    invoice.invoice_number = some(printed);
    let contradictions = invoice.apply_sat_cfdi(&cfdi);
    assert_eq!(invoice.invoice_number.as_deref(), Some(expected));
    assert_eq!(!contradictions.is_empty(), contradicts);
}

/// The code may hold up to six decimals, the document two.
#[rstest]
fn a_total_rounded_to_cents_is_no_contradiction(mut cfdi: MexicanSatCfdiPayload) {
    cfdi.total = 1_159.995_001;
    let mut invoice = invoice("MXN", 1160.0, None);
    assert_eq!(invoice.apply_sat_cfdi(&cfdi), []);
    assert_eq!(invoice.total_amount, 1160.0);
}

const ALL: [&str; 5] = [
    "payment_info.iban",
    "payment_info.bic",
    "payment_info.beneficiary_name",
    "payment_info.reference",
    "total_amount",
];

#[rstest]
fn the_printed_values_win_over_an_epc_code_and_the_contradictions_are_reported(
    epc: SepaEpcPayload,
) {
    let printed = payment("DE71110220330123456789", "TESTDEFF", "Other", "Invoice 8");
    let mut invoice = invoice("EUR", 116.0, printed.clone());
    assert_eq!(paths(&invoice.apply_sepa_epc(&epc)), ALL);
    assert_eq!(invoice.payment_info, printed);
    assert_eq!(invoice.total_amount, 116.0);
}

#[rstest]
fn the_printed_values_win_over_a_swiss_code_and_the_contradictions_are_reported(
    swiss: SwissQrPayload,
) {
    let printed = payment("DE71110220330123456789", "TESTDEFF", "Other", "Invoice 8");
    let mut invoice = invoice("CHF", 116.0, printed.clone());
    let expected = [ALL[0], ALL[2], ALL[3], ALL[4]];
    assert_eq!(paths(&invoice.apply_swiss_qr(&swiss)), expected);
    assert_eq!(invoice.payment_info, printed);
    assert_eq!(invoice.total_amount, 116.0);
}

/// 1160 euros are not the total of an invoice in dollars, whether a total was read or not.
#[rstest]
fn an_amount_in_another_currency_is_not_taken_as_the_total(
    epc: SepaEpcPayload,
    swiss: SwissQrPayload,
    #[values(0.0, 1160.0)] total: f64,
) {
    let mut by_epc = invoice("USD", total, None);
    assert_eq!(paths(&by_epc.apply_sepa_epc(&epc)), ["currency"]);
    let mut by_swiss = invoice("USD", total, None);
    assert_eq!(paths(&by_swiss.apply_swiss_qr(&swiss)), ["currency"]);
    for invoice in [by_epc, by_swiss] {
        assert_eq!(invoice.currency, "USD");
        assert_eq!(invoice.total_amount, total);
    }
}

/// The same value in another way of writing is no contradiction, and the reference may be either of the two.
#[rstest]
#[case::text("INVOICE 7")]
#[case::creditor_reference("RF18 5390 0754 7034")]
fn the_same_value_written_differently_is_kept_without_a_report(
    epc: SepaEpcPayload,
    #[case] reference: &str,
) {
    let printed = payment(
        "CH64 3196 1000 0044 2155 7",
        "bhbldehhxxx",
        "ACME GmbH",
        reference,
    );
    let mut invoice = invoice("eur", 1160.0, printed.clone());
    assert_eq!(invoice.apply_sepa_epc(&epc), []);
    assert_eq!(invoice.payment_info, printed);
}

/// A field that was read as empty text was not read.
#[rstest]
fn empty_fields_are_completed_from_the_code(swiss: SwissQrPayload) {
    let mut invoice = invoice("", 0.0, payment("", " ", "", ""));
    assert_eq!(invoice.apply_swiss_qr(&swiss), []);
    assert_eq!(invoice.currency, "CHF");
    assert_eq!(invoice.total_amount, 1160.0);
    let payment = invoice.payment_info.expect("payment");
    assert_eq!(payment.iban.as_deref(), Some(IBAN));
    assert_eq!(payment.beneficiary_name.as_deref(), Some("Acme GmbH"));
    assert_eq!(payment.reference.as_deref(), Some("RF18539007547034"));
}

/// An IBAN or RFC is shown in part, and another way of writing it is no contradiction.
#[rstest]
#[case::same("IBAN CH64 3196 1000 0044 2155 7", "")]
#[case::other(
    "DE71110220330123456789",
    "The invoice already holds DE71…6789, and an optical code says CH64…1557"
)]
fn an_iban_is_shown_in_part(epc: SepaEpcPayload, #[case] iban: &str, #[case] expected: &str) {
    let payment = payment(iban, "bhbldehh", "Acme GmbH", "Invoice 7");
    let found = invoice("EUR", 1160.0, payment).apply_sepa_epc(&epc);
    let messages: Vec<_> = found.iter().map(|c| c.error_message.as_str()).collect();
    assert_eq!(messages.concat(), expected);
}

#[rstest]
#[case::hyphens("VISM-990101-474", "")]
#[case::other(
    "AAA010101AAA",
    "The invoice already holds AAA0…1AAA, and an optical code says VISM…1474"
)]
fn an_rfc_is_shown_in_part(cfdi: MexicanSatCfdiPayload, #[case] rfc: &str, #[case] expected: &str) {
    let mut invoice = invoice("MXN", 1160.0, None);
    invoice.vendor_tax_id = some(rfc);
    let found = invoice.apply_sat_cfdi(&cfdi);
    let messages: Vec<_> = found.iter().map(|c| c.error_message.as_str()).collect();
    assert_eq!(messages.concat(), expected);
}

/// The code of a payment receipt always says 0, while the document shows what was paid.
#[rstest]
fn a_cfdi_over_0_says_nothing_about_the_total(mut cfdi: MexicanSatCfdiPayload) {
    cfdi.total = 0.0;
    let mut invoice = invoice("MXN", 1160.0, None);
    assert_eq!(paths(&invoice.apply_sat_cfdi(&cfdi)), Vec::<&str>::new());
    assert_eq!(invoice.total_amount, 1160.0);
}

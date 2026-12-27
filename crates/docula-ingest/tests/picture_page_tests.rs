//! A scan stays a scan when somebody writes digital text on it, and an invoice stays digital when it has a picture.

#[path = "common/pdf_fixture.rs"]
mod pdf_fixture;

use docula_ingest::{DocumentRouter, PageRoute, RouterConfig};
use pdf_fixture::{HELVETICA, form, pdf, pdf_with_page, picture};
use rstest::rstest;

#[derive(Debug, PartialEq)]
enum Reads {
    /// The text layer, as it is.
    Text,
    /// The text layer, and a person has to compare it with the picture.
    TextOfAScan,
    /// The whole page as a picture.
    Picture,
}

fn reads(bytes: &[u8], config: RouterConfig) -> Reads {
    let report = DocumentRouter::with_config(config)
        .route_pdf_bytes(bytes)
        .expect("route");
    match report.routes[0] {
        PageRoute::BornDigital {
            is_searchable_scan: false,
            ..
        } => Reads::Text,
        PageRoute::BornDigital { .. } => Reads::TextOfAScan,
        PageRoute::NeedsOcr { .. } => Reads::Picture,
    }
}

/// A page with Helvetica as `/F1`, `x_object` as `/X` and the graphics state `state` as `/G`.
fn page(content: &str, x_object: &str, state: &str) -> Vec<u8> {
    let resources = format!(
        "/Font << /F1 {HELVETICA} >> /XObject << /X 5 0 R >> /ExtGState << /G << {state} >> >>"
    );
    // A form at number 5 finds the picture at number 6.
    pdf(&resources, content, &[x_object.to_string(), picture("")])
}

const FULL_PAGE: &str = "q 595 0 0 842 0 0 cm /X Do Q";
const LOGO: &str = "q 120 0 0 60 40 760 cm /X Do Q";
const STAMP: &str = "BT /F1 18 Tf 400 760 Td (RECEIVED) Tj 0 -20 Td (12 DEC 2026) Tj ET";
const FAX_HEADER: &str = "BT /F1 8 Tf 20 830 Td [(12/12/2026 10:33) -900 (FROM: ACME TOOLS LTD +44 113 496 0000) \
    -900 (TO: +44 1904 496 0111) -900 (PAGE 1 OF 2)] TJ ET";
const SIGNATURE: &str = "BT /F1 7 Tf 9 TL 330 40 Td (Digitally signed by JANE ROE) Tj T* \
    (DN: cn=JANE ROE, o=Roe Ltd, c=GB, email=jane@example.com) Tj T* \
    (Date: 2026.12.12 10:33:07 +00'00') Tj T* (Envelope 8A7B0C1D-22F3-4E55-9A66-B0C1D2E3F405) Tj ET";
/// A short invoice of one item.
const INVOICE: &str = "BT /F1 10 Tf 14 TL 40 740 Td (Acme Tools Ltd) Tj T* (12 High Street, Leeds LS1 4AB) Tj T* \
    (VAT number GB 123 4567 89) Tj T* (Bill to: Roe Ltd, 4 Mill Lane, York YO1 7AA) Tj T* \
    (Invoice number 2026-0142) Tj T* (Date 12 December 2026, due 11 January 2027) Tj T* \
    [(Description) -9000 (Quantity) -3000 (Price) -3000 (Amount)] TJ T* \
    [(Claw hammer, 450 g) -5000 (2) -7000 (12.50) -3000 (25.00)] TJ T* \
    [(Subtotal) -25000 (25.00)] TJ T* [(VAT 20 %) -25000 (5.00)] TJ T* [(Total GBP) -25000 (30.00)] TJ T* \
    (Pay to Acme Tools Ltd, sort code 00-00-00, account 00000000) Tj ET";

#[rstest]
#[case::stamp(STAMP)]
#[case::fax_header(FAX_HEADER)]
#[case::signature_footer(SIGNATURE)]
#[case::stamp_and_fax_header(&format!("{STAMP} {FAX_HEADER}"))]
fn a_scan_with_text_written_on_it_is_read_as_a_picture(#[case] text: &str) {
    let bytes = page(&format!("{FULL_PAGE} {text}"), &picture(""), "");
    assert_eq!(reads(&bytes, RouterConfig::default()), Reads::Picture);
}

/// How the picture of a scan can be placed. A stamp is on each of them.
#[rstest]
#[case::with_margins("q 500 0 0 700 50 50 cm /X Do Q")]
#[case::narrow_receipt("q 226 0 0 600 180 120 cm /X Do Q")]
#[case::in_steps("q 595 0 0 842 0 0 cm q .5 0 0 .5 .25 .25 cm /X Do Q Q")]
#[case::in_strips(
    "q 595 0 0 211 0 0 cm /X Do 1 0 0 1 0 1 cm /X Do 1 0 0 1 0 1 cm /X Do 1 0 0 1 0 1 cm /X Do Q"
)]
#[case::on_its_side("q 0 842 -595 0 595 0 cm /X Do Q")]
#[case::upside_down("q 595 0 0 -842 0 842 cm /X Do Q")]
#[case::inline("q 595 0 0 842 0 0 cm BI /W 1 /H 1 /CS /G /BPC 8 ID x EI Q")]
#[case::inline_and_packed("q 595 0 0 842 0 0 cm BI /W 1 /H 1 /CS /G /BPC 8 /F /Fl ID xyz EI Q")]
fn the_matrix_gives_the_area_of_the_picture(#[case] draw: &str) {
    let bytes = page(&format!("{draw} {STAMP}"), &picture(""), "");
    assert_eq!(reads(&bytes, RouterConfig::default()), Reads::Picture);
}

#[rstest]
#[case::matrix_of_the_page(FULL_PAGE, "", "/X Do")]
#[case::matrix_of_the_form("/X Do", "/Matrix [595 0 0 842 0 0]", "/X Do")]
#[case::matrix_in_the_form("/X Do", "", FULL_PAGE)]
fn a_scan_in_a_form_is_a_scan(#[case] draw: &str, #[case] entries: &str, #[case] content: &str) {
    let entries = format!("{entries} /Resources << /XObject << /X 6 0 R >> >>");
    let bytes = page(&format!("{draw} {STAMP}"), &form(&entries, content), "");
    assert_eq!(reads(&bytes, RouterConfig::default()), Reads::Picture);
}

#[test]
fn the_share_of_a_turned_page_with_an_inherited_size_is_right() {
    // The picture covers the upper 60 of 200 points of the crop box.
    let page = format!(
        "/CropBox [0 100 595 300] /Rotate 90 /Resources << /Font << /F1 {HELVETICA} >> /XObject << /X 5 0 R >> >>"
    );
    let content = "q 595 0 0 60 0 240 cm /X Do Q BT /F1 9 Tf 40 200 Td (RECEIVED 12 DEC) Tj ET";
    let bytes = pdf_with_page(&page, content, &[picture("")]);
    let with_limit = |share| RouterConfig::default().with_min_picture_share(share);
    assert_eq!(reads(&bytes, with_limit(0.29)), Reads::Picture);
    assert_eq!(reads(&bytes, with_limit(0.31)), Reads::Text);
}

#[rstest]
#[case::logo(&format!("{LOGO} {INVOICE}"))]
#[case::background(&format!("{FULL_PAGE} {INVOICE}"))]
#[case::background_and_logo(&format!("{FULL_PAGE} {LOGO} {INVOICE}"))]
#[case::logo_and_few_words(&format!("{LOGO} BT /F1 9 Tf 40 700 Td (Acme invoice 72.50) Tj ET"))]
#[case::picture_beside_the_page(&format!("q 595 0 0 842 700 0 cm /X Do Q {STAMP}"))]
#[case::picture_not_drawn(STAMP)]
fn an_invoice_with_a_picture_stays_digital(#[case] content: &str) {
    let bytes = page(content, &picture(""), "");
    assert_eq!(reads(&bytes, RouterConfig::default()), Reads::Text);
}

#[rstest]
#[case::invisible(&format!("{FULL_PAGE} 3 Tr {INVOICE}"), "")]
#[case::invisible_with_a_stamp(&format!("{FULL_PAGE} q 3 Tr {INVOICE} Q {STAMP}"), "")]
#[case::invisible_and_short(&format!("{FULL_PAGE} BT /F1 9 Tf 3 Tr 40 700 Td (Acme 72.50 EUR) Tj ET"), "")]
#[case::fully_transparent(&format!("{FULL_PAGE} /G gs {INVOICE}"), "/ca 0")]
#[case::under_the_picture(&format!("{INVOICE} {FULL_PAGE}"), "")]
#[case::stamp_under_the_picture(&format!("{STAMP} {FULL_PAGE}"), "")]
fn hidden_text_of_a_scan_is_for_a_person_to_check(#[case] content: &str, #[case] state: &str) {
    let bytes = page(content, &picture(""), state);
    assert_eq!(reads(&bytes, RouterConfig::default()), Reads::TextOfAScan);
}

/// Such a picture, for example a watermark, lets the text below it show.
#[rstest]
#[case::soft_mask("/SMask 6 0 R", "", "")]
#[case::mask("/Mask [0 0]", "", "")]
#[case::stencil("/ImageMask true", "", "")]
#[case::see_through("", "/ca 0.3", "/G gs")]
#[case::darkens_only("", "/BM /Multiply", "/G gs")]
#[case::darkens_only_by_list("", "/BM [/Multiply /Normal]", "/G gs")]
#[case::masked_by_state("", "/SMask << /S /Alpha >>", "/G gs")]
fn text_shows_through_a_transparent_picture(
    #[case] entries: &str,
    #[case] state: &str,
    #[case] set: &str,
) {
    let content = format!("{INVOICE} q {set} {FULL_PAGE} Q");
    let bytes = page(&content, &picture(entries), state);
    assert_eq!(reads(&bytes, RouterConfig::default()), Reads::Text);
}

#[test]
fn a_graphics_state_ends_with_the_next_one() {
    let resources = format!(
        "/Font << /F1 {HELVETICA} >> /XObject << /X 5 0 R >> \
         /ExtGState << /G << /ca 0.3 /BM /Multiply >> /H << /ca 1 /BM /Normal /SMask /None >> >>"
    );
    let content = format!("{INVOICE} /G gs /H gs {FULL_PAGE}");
    let bytes = pdf(&resources, &content, &[picture("")]);
    assert_eq!(reads(&bytes, RouterConfig::default()), Reads::TextOfAScan);
}

/// A receipt of 80 mm by 100 mm is an eighth of an A4 page.
#[rstest]
#[case::small_receipt("", "q 227 0 0 284 180 300 cm /X Do Q", Reads::Picture)]
#[case::wide_logo("", "q 300 0 0 100 150 740 cm /X Do Q", Reads::Text)]
#[case::pale_watermark("/ca 0.1", "/G gs q 400 0 0 400 100 200 cm /X Do Q", Reads::Text)]
#[case::strong_see_through("/ca 0.7", "/G gs q 400 0 0 400 100 200 cm /X Do Q", Reads::Picture)]
fn a_picture_beside_one_line_of_text(
    #[case] state: &str,
    #[case] draw: &str,
    #[case] expected: Reads,
) {
    let text = "BT /F1 10 Tf 40 700 Td (Expense receipt attached, see picture) Tj ET";
    let bytes = page(&format!("{text} q {draw} Q"), &picture(""), state);
    assert_eq!(reads(&bytes, RouterConfig::default()), expected);
}

#[test]
fn the_amount_of_little_text_can_be_set() {
    let bytes = page(&format!("{FULL_PAGE} {STAMP}"), &picture(""), "");
    let config = RouterConfig::default().with_min_chars_on_picture(10);
    assert_eq!(reads(&bytes, config), Reads::Text);
}

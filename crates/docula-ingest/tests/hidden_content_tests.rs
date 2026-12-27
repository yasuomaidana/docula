//! What nobody sees on the page, on the screen or on paper, is not text of the page.

#[path = "common/pdf_fixture.rs"]
mod pdf_fixture;

use docula_ingest::DocumentRouter;
use pdf_fixture::{HELVETICA, form, helvetica, pdf_with_catalog, text_layer, texts};
use rstest::rstest;

const LAYER: &str = "<< /Type /OCG /Name (Copy) >>";

/// A page with "Total 72.50" and `content`. Objects 5 and 6 are layers, 7 is the form `/X` in the first of them. The
/// properties `/A` and `/B` are the layers, `/G` is `group`.
fn page(properties: &str, group: &str, content: &str) -> Vec<u8> {
    let resources = format!(
        "/Font << /F1 {HELVETICA} >> /XObject << /X 7 0 R >> \
         /Properties << /A 5 0 R /B 6 0 R /G {group} >>"
    );
    let page = format!("/MediaBox [0 0 595 842] /Resources << {resources} >>");
    let content = format!("BT /F1 10 Tf 72 700 Td (Total 72.50) Tj ET {content}");
    let hidden_form = form("/OC 5 0 R", "BT /F1 10 Tf 72 600 Td (hidden 11.11) Tj ET");
    let catalog = format!("/OCProperties << /OCGs [5 0 R 6 0 R] {properties} >>");
    let objects = [LAYER.to_string(), LAYER.to_string(), hidden_form];
    pdf_with_catalog(&catalog, &page, &content, &objects)
}

const FIRST_OFF: &str = "/D << /OFF [5 0 R] >>";

fn shown(mark: &str) -> String {
    format!("{mark} BT /F1 10 Tf 72 600 Td (hidden 11.11) Tj ET EMC")
}

#[rstest]
#[case::layer(FIRST_OFF, "null", &shown("/OC /A BDC"))]
#[case::nested(FIRST_OFF, "null", &format!("/OC /A BDC {} EMC", shown("/Span BMC")))]
#[case::saved_state(FIRST_OFF, "null", &format!("q /OC /A BDC Q {}", shown("/Span BMC")))]
#[case::form_in_a_layer(FIRST_OFF, "null", "/X Do")]
#[case::form_drawn_in_a_layer("/D << /OFF [6 0 R] >>", "null", "/OC /B BDC /X Do EMC")]
#[case::all_off_but_some("/D << /BaseState /OFF /ON [6 0 R] >>", "null", &shown("/OC /A BDC"))]
#[case::group(FIRST_OFF, "<< /Type /OCMD /OCGs [5 0 R] >>", &shown("/OC /G BDC"))]
#[case::group_of_one(FIRST_OFF, "<< /Type /OCMD /OCGs 5 0 R /P /AnyOn >>", &shown("/OC /G BDC"))]
fn text_in_a_layer_that_is_off_is_not_read(
    #[case] properties: &str,
    #[case] group: &str,
    #[case] content: &str,
) {
    let spans = text_layer(&page(properties, group, content));
    assert_eq!(texts(&spans), ["Total 72.50"]);
}

#[rstest]
#[case::other_layer(FIRST_OFF, "null", &shown("/OC /B BDC"))]
#[case::no_configuration("", "null", &shown("/OC /A BDC"))]
#[case::no_layer(FIRST_OFF, "null", &shown("/Span /A BDC"))]
#[case::after_the_layer(FIRST_OFF, "null", &format!("/OC /A BDC EMC {}", shown("/Span BMC")))]
#[case::group_with_one_on(FIRST_OFF, "<< /Type /OCMD /OCGs [5 0 R 6 0 R] >>", &shown("/OC /G BDC"))]
#[case::group_with_another_rule(FIRST_OFF, "<< /Type /OCMD /OCGs [5 0 R] /P /AllOff >>", &shown("/OC /G BDC"))]
#[case::unknown_layer(FIRST_OFF, "null", &shown("/OC /C BDC"))]
fn text_in_a_layer_that_is_on_is_read(
    #[case] properties: &str,
    #[case] group: &str,
    #[case] content: &str,
) {
    let spans = text_layer(&page(properties, group, content));
    assert_eq!(texts(&spans), ["Total 72.50", "hidden 11.11"]);
}

/// The text after a hidden part stands where it would stand with it.
#[test]
fn hidden_text_takes_its_place() {
    let content = "BT /F1 10 Tf 72 600 Td /OC /A BDC (hidden 11.11) Tj EMC (seen) Tj ET";
    let spans = text_layer(&page(FIRST_OFF, "null", content));
    assert_eq!(texts(&spans), ["Total 72.50", "seen"]);
    assert!(spans[1].bbox.top_left.x * 595.0 > 120.0);
}

#[rstest]
#[case::above("72 900")]
#[case::below("72 -20")]
#[case::to_the_right("600 500")]
#[case::to_the_left("-200 500")]
fn text_beside_the_page_is_not_read(#[case] place: &str) {
    let spans = helvetica(&format!(
        "BT /F1 10 Tf 72 700 Td (Total 72.50) Tj ET BT {place} Td (Total 99.99) Tj ET"
    ));
    assert_eq!(texts(&spans), ["Total 72.50"]);
}

#[test]
fn text_that_runs_off_the_page_is_read() {
    let spans = helvetica("BT /F1 10 Tf 590 700 Td (Total 72.50) Tj ET");
    assert_eq!(texts(&spans), ["Total 72.50"]);
}

/// If the text is all beside the page, the page is read by OCR.
#[test]
fn a_page_with_all_text_beside_it_is_not_digital() {
    let bytes = pdf_fixture::pdf(
        &format!("/Font << /F1 {HELVETICA} >>"),
        "BT /F1 10 Tf 72 900 Td (Total 72.50) Tj ET",
        &[],
    );
    let report = DocumentRouter::new()
        .route_pdf_bytes(&bytes)
        .expect("route");
    assert!(report.routes[0].needs_ocr());
}

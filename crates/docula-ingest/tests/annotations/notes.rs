//! Notes, stamps and marks that lie on top of a page.

use crate::fixture::{
    RECT, annotation, appearance, assert_is_in, drawn, field, form_of, found, page_of, page_with,
    read, undrawn,
};
use crate::outlines::outlined;
use crate::pdf_fixture::{HELVETICA, picture, stream};
use rstest::rstest;

const AP: &str = "/AP << /N 6 0 R >>";
const FREE: &str = "/Subtype /FreeText";
const STAMP: &str = "/Subtype /Stamp";

/// A filled field, a note and a stamp on one page, each read from its appearance and in its place.
#[test]
fn a_field_a_note_and_a_stamp_are_read_in_their_places() {
    let at =
        |rect: &str, entries: &str| format!("<< /Type /Annot /F 4 /Rect [{rect}] {entries} >>");
    let objects = [
        at(
            "100 600 300 620",
            "/Subtype /Widget /FT /Tx /T (a) /V (72.50) /AP << /N 8 0 R >>",
        ),
        at(
            "50 400 250 420",
            "/Subtype /FreeText /Contents (Pay by Friday) /AP << /N 9 0 R >>",
        ),
        at("350 100 550 120", "/Subtype /Stamp /AP << /N 10 0 R >>"),
        appearance("72.50"),
        appearance("Pay by Friday"),
        appearance("RECEIVED"),
    ];
    let spans = found(&page_with("", "", "[5 0 R 6 0 R 7 0 R]", &objects));
    let expected = [("72.50", true), ("Pay by Friday", true), ("RECEIVED", true)];
    assert_eq!(read(&spans), expected);
    assert_is_in(&spans[0], [100.0, 600.0, 300.0, 620.0]);
    assert_is_in(&spans[1], [50.0, 400.0, 250.0, 420.0]);
    assert_is_in(&spans[2], [350.0, 100.0, 550.0, 120.0]);
    assert!((spans[0].bbox.top_left.x * 595.0 - 102.0).abs() < 0.1);
}

/// Without an appearance the text comes from the file, one span for each line, and stands in the rectangle.
#[rstest]
#[case::note("/Subtype /FreeText /Contents (Pay by\\rFriday)", &[("Pay by", true), ("Friday", true)])]
#[case::field("/Subtype /Widget /FT /Tx /V (72.50)", &[("72.50", true)])]
#[case::stamp("/Subtype /Stamp /Contents (RECEIVED)", &[("RECEIVED", false)])]
#[case::comment("/Subtype /Text /Contents (Is this right?)", &[("Is this right?", false)])]
#[case::stamp_of_unknown_text("/Subtype /Stamp /Name /Paid", &[("\u{FFFD}", false)])]
#[case::handwriting("/Subtype /Ink /InkList [[1 2 3 4]]", &[("\u{FFFD}", false)])]
#[case::formatted_text_alone("/Subtype /FreeText /RC (<p>Pay</p>)", &[("\u{FFFD}", false)])]
#[case::empty_note("/Subtype /FreeText", &[])]
#[case::mark("/Subtype /Highlight", &[])]
fn text_without_an_appearance(#[case] entries: &str, #[case] expected: &[(&str, bool)]) {
    let spans = found(&page_of(&annotation(entries), &[]));
    assert_eq!(read(&spans), expected);
    for span in &spans {
        assert_is_in(span, [100.0, 600.0, 300.0, 620.0]);
    }
}

#[rstest]
#[case::note_that_says_something_else(FREE, "/Contents (Pay 72.50)", appearance("Pay 7.25"), &[("Pay 7.25", false)])]
#[case::note_of_the_same_text(FREE, "/Contents (Pay\\r7.25)", appearance("Pay 7.25"), &[("Pay 7.25", true)])]
#[case::empty_appearance(FREE, "/Contents (Pay 72.50)", drawn(""), &[("Pay 72.50", false)])]
#[case::stamp_with_a_comment(STAMP, "/Contents (by Ann)", appearance("PAID"), &[("PAID", true), ("by Ann", false)])]
#[case::stamp_that_repeats_its_text(STAMP, "/Contents (Paid)", appearance("PAID"), &[("PAID", true)])]
#[case::stamp_without_text(STAMP, "", drawn("0 0 50 20 re f"), &[("\u{FFFD}", false)])]
#[case::mark_without_a_comment("/Subtype /Highlight", "", drawn("0 0 50 20 re f"), &[])]
#[case::link("/Subtype /Link", "/Contents (Home page)", appearance("acme.example"), &[("acme.example", true)])]
#[case::damaged(STAMP, "", drawn(") > BT (PAID) Tj ET"), &[("\u{FFFD}", false)])]
#[case::invisible_text(FREE, "", drawn("BT 3 Tr /Helv 10 Tf 2 6 Td (Pay) Tj ET"), &[("Pay", false)])]
#[case::text_beside_the_rectangle(FREE, "", drawn("BT /Helv 10 Tf 2 90 Td (Pay) Tj ET"), &[])]
#[case::no_bounds(FREE, "/Contents (Pay)", form_of("", "", "BT ET"), &[("Pay", false)])]
#[case::bounds_without_a_size(STAMP, "", form_of("/BBox [0 0 0 0]", "", "BT ET"), &[("\u{FFFD}", false)])]
fn an_appearance_and_what_the_file_says(
    #[case] kind: &str,
    #[case] entries: &str,
    #[case] form: String,
    #[case] expected: &[(&str, bool)],
) {
    let entries = annotation(&format!("{kind} {entries} {AP}"));
    assert_eq!(read(&found(&page_of(&entries, &[form]))), expected);
}

#[rstest]
#[case::picture("q 20 0 0 20 90 0 cm /X Do Q".to_string())]
#[case::letters_as_shapes(outlined("72.50", (90.0, 5.0), 10.0, "f"))]
fn a_picture_in_a_stamp_is_marked(#[case] drawing: String) {
    let resources =
        format!("/Resources << /Font << /Helv {HELVETICA} >> /XObject << /X 7 0 R >> >>");
    let content = format!("BT /Helv 10 Tf 2 6 Td (PAID) Tj ET {drawing}");
    let form = form_of("/BBox [0 0 200 20]", &resources, &content);
    let bytes = page_of(&annotation(&format!("{STAMP} {AP}")), &[form, picture("")]);
    assert_eq!(read(&found(&bytes)), [("PAID", true), ("\u{FFFD}", false)]);
}

/// The box of the form, moved by its matrix, is fitted into the rectangle.
#[rstest]
#[case::moved("/BBox [500 500 700 520]", "BT /Helv 10 Tf 502 506 Td (Pay) Tj ET", [102.0, 604.0, 130.0, 616.0])]
#[case::larger("/BBox [0 0 400 40]", "BT /Helv 20 Tf 4 12 Td (Pay) Tj ET", [102.0, 604.0, 130.0, 616.0])]
#[case::turned("/BBox [0 0 20 200] /Matrix [0 1 -1 0 0 0]", "BT /Helv 10 Tf 1 2 Td (Pay) Tj ET", [288.0, 601.0, 300.0, 619.0])]
#[case::corners_the_other_way("/BBox [200 20 0 0]", "BT /Helv 10 Tf 2 6 Td (Pay) Tj ET", [102.0, 604.0, 130.0, 616.0])]
fn an_appearance_is_fitted_into_the_rectangle(
    #[case] bounds: &str,
    #[case] content: &str,
    #[case] expected: [f32; 4],
) {
    let resources = format!("/Resources << /Font << /Helv {HELVETICA} >> >>");
    let form = form_of(bounds, &resources, content);
    let spans = found(&page_of(&annotation(&format!("{FREE} {AP}")), &[form]));
    assert_eq!(read(&spans), [("Pay", true)]);
    assert_is_in(&spans[0], expected);
}

/// On a page of 842 by 595 points that is shown upright, the rectangle turns with the page.
#[test]
fn an_annotation_turns_with_its_page() {
    let page = format!(
        "/MediaBox [0 0 842 595] /Rotate 90 /Annots [5 0 R] /Resources << /Font << /F1 {HELVETICA} >> >>"
    );
    let content = "BT /F1 10 Tf 72 500 Td (Invoice of Acme Corp) Tj ET";
    let note = "<< /Type /Annot /F 4 /Rect [100 50 300 70] /Subtype /FreeText /Contents (Pay) >>";
    let spans = found(&crate::pdf_fixture::pdf_with_page(
        &page,
        content,
        &[note.to_string()],
    ));
    assert_eq!(read(&spans), [("Pay", true)]);
    let bbox = spans[0].bbox;
    assert!((bbox.top_left.x - 50.0 / 595.0).abs() < 1e-3, "{bbox:?}");
    assert!((bbox.top_left.y - 100.0 / 842.0).abs() < 1e-3, "{bbox:?}");
}

const HIDE: &str = "/OCProperties << /OCGs [7 0 R] /D << /OFF [7 0 R] >> >>";

fn page_with_flags(entries: &str, catalog: &str, form: &str) -> Vec<u8> {
    let page = format!(
        "/MediaBox [0 0 595 842] /Annots [5 0 R] /Resources << /Font << /F1 {HELVETICA} >> >>"
    );
    let content = "BT /F1 10 Tf 72 780 Td (Invoice of Acme Corp) Tj ET";
    let note = format!("<< /Type /Annot {RECT} {FREE} /Contents (Pay) {AP} {entries} >>");
    let layer = "<< /Type /OCG /Name (Notes) >>";
    let objects = [note, form.to_string(), layer.to_string()];
    crate::pdf_fixture::pdf_with_catalog(catalog, &page, content, &objects)
}

/// What nobody sees is left out. What is only on the screen or only on paper goes to a person.
#[rstest]
#[case::printed("/F 4", &[("Pay", true)])]
#[case::printed_and_locked("/F 196", &[("Pay", true)])]
#[case::invisible_if_it_were_of_an_unknown_kind("/F 5", &[("Pay", true)])]
#[case::invisible_and_of_an_unknown_kind("/F 5 /Subtype /Hologram", &[("Pay", false)])]
#[case::hidden("/F 6", &[])]
#[case::hidden_and_not_printed("/F 2", &[])]
#[case::not_on_the_screen_and_not_printed("/F 32", &[])]
#[case::only_printed("/F 36", &[("Pay", false)])]
#[case::only_on_the_screen("/F 0", &[("Pay", false)])]
#[case::no_flags("", &[("Pay", false)])]
#[case::layer_that_is_off("/F 4 /OC 7 0 R", &[])]
#[case::rectangle_without_a_size("/F 4 /Rect [100 600 100 600]", &[])]
#[case::beside_the_page("/F 4 /Rect [700 600 900 620]", &[])]
#[case::popup("/F 4 /Subtype /Popup", &[])]
#[case::no_rectangle("/F 4 /Rect (none)", &[("\u{FFFD}", false)])]
fn who_sees_an_annotation(#[case] entries: &str, #[case] expected: &[(&str, bool)]) {
    let bytes = page_with_flags(entries, HIDE, &appearance("Pay"));
    assert_eq!(read(&found(&bytes)), expected);
}

#[test]
fn an_appearance_in_a_layer_that_is_off_is_not_shown() {
    let form = form_of("/BBox [0 0 200 20] /OC 7 0 R", "", "BT (Pay 9) Tj ET");
    let bytes = page_with_flags("/F 4", HIDE, &form);
    assert_eq!(read(&found(&bytes)), [("Pay", false)]);
}

/// The text at the place of the annotation, whether the page wrote it in one piece or in several.
#[rstest]
#[case::same("BT /F1 10 Tf 102 606 Td (72.50) Tj ET", &[("72.50", true)])]
#[case::part_of_a_line("BT /F1 10 Tf 74.21 606 Td (Total: 72.50 EUR) Tj ET", &[("Total: 72.50 EUR", true)])]
#[case::beside_it_in_the_line("BT /F1 10 Tf 60 606 Td (Total: 72.50 EUR) Tj ET", &[("Total: 72.50 EUR", true), ("72.50", false)])]
#[case::elsewhere("BT /F1 10 Tf 102 500 Td (72.50) Tj ET", &[("72.50", true), ("72.50", true)])]
#[case::other_text("BT /F1 10 Tf 102 606 Td (99.90) Tj ET", &[("99.90", true), ("72.50", false)])]
#[case::part_of_a_number("BT /F1 10 Tf 102 606 Td (172.50) Tj ET", &[("172.50", true), ("72.50", false)])]
#[case::a_line_to_write_on("BT /F1 10 Tf 90 606 Td (Sum: ________) Tj ET", &[("Sum: ________", true), ("72.50", true)])]
fn a_value_that_the_page_holds_is_read_once(
    #[case] content: &str,
    #[case] expected: &[(&str, bool)],
) {
    let objects = [field(&format!("/V (72.50) {AP}")), appearance("72.50")];
    assert_eq!(
        read(&found(&page_with("", content, "[5 0 R]", &objects))),
        expected
    );
}

/// The doubt about a value is not lost with the value.
#[test]
fn a_disputed_value_that_the_page_holds_is_in_doubt() {
    let content = "BT /F1 10 Tf 102 606 Td (72.50) Tj ET";
    let objects = [field(&format!("/V (99.90) {AP}")), appearance("72.50")];
    let spans = found(&page_with("", content, "[5 0 R]", &objects));
    assert_eq!(read(&spans), [("72.50", false)]);
}

/// Some viewers copy the marked text into the comment.
#[test]
fn a_comment_that_repeats_the_marked_text_is_left_out() {
    let content = "BT /F1 10 Tf 102 606 Td (Pay by Friday) Tj ET";
    let mark = annotation("/Subtype /Highlight /Contents (Pay by Friday)");
    let spans = found(&page_with("", content, "[5 0 R]", &[mark]));
    assert_eq!(read(&spans), [("Pay by Friday", true)]);
}

/// A font whose map is damaged can show other characters than its codes say.
#[test]
fn a_font_with_a_damaged_map_is_marked() {
    let font = HELVETICA.replace(">>", "/ToUnicode 7 0 R >>");
    let form = form_of(
        "/BBox [0 0 200 20]",
        &format!("/Resources << /Font << /Helv {font} >> >>"),
        "BT /Helv 10 Tf 2 6 Td (72.50) Tj ET",
    );
    let bytes = page_of(
        &annotation(&format!("{FREE} {AP}")),
        &[form, stream("", "no map")],
    );
    assert_eq!(read(&found(&bytes)), [("72.50", true), ("\u{FFFD}", false)]);
}

const SCAN: &str = "q 595 0 0 842 0 0 cm /X Do Q";
const DIGITAL: &str = "BT /F1 10 Tf 72 780 Td (Invoice of Acme Corp) Tj ET";

/// Fields on a scan do not make it a digital page, however much text they hold. The rendered page shows their
/// appearances; what it does not show comes beside it, on a digital page too.
#[rstest]
#[case::drawn(field(&format!("/V (72.50) {AP}")), appearance("72.50"), &[])]
#[case::no_appearance(field("/V (72.50)"), "null".to_string(), &["72.50"])]
#[case::other_value(field(&format!("/V (9) {AP}")), appearance("72.50"), &["\u{FFFD}"])]
#[case::only_printed(annotation(&format!("{FREE} /F 36 {AP}")).replace("/F 4 ", ""), appearance("Pay"), &["Pay"])]
#[case::comment(annotation("/Subtype /Text /Contents (Wrong)"), "null".to_string(), &["Wrong"])]
#[case::long_text(field(&format!("/Ff 4096 /V ({}) {AP}", "word ".repeat(100))), appearance(&"word ".repeat(100)), &[])]
fn a_scan_with_fields_stays_a_scan(
    #[case] annotation: String,
    #[case] form: String,
    #[case] expected: &[&str],
    #[values(SCAN, DIGITAL)] content: &str,
) {
    let objects = [annotation, form, picture("")];
    let page = format!(
        "/MediaBox [0 0 595 842] /Annots [5 0 R] /Resources << /Font << /F1 {HELVETICA} >> /XObject << /X 7 0 R >> >>"
    );
    let bytes = crate::pdf_fixture::pdf_with_page(&page, content, &objects);
    let (spans, is_digital) = undrawn(&bytes);
    assert_eq!(is_digital, content == DIGITAL);
    let expected: Vec<_> = expected.iter().map(|text| (*text, false)).collect();
    assert_eq!(read(&spans), expected);
}

/// Letters that are drawn as areas are not in the text layer, so the fields do not speak for the page.
#[rstest]
#[case::nothing_else("", true)]
#[case::shapes("0 0 10 10 re f", false)]
fn a_page_of_annotations_only(#[case] content: &str, #[case] is_digital: bool) {
    let page = "/MediaBox [0 0 595 842] /Annots [5 0 R]";
    let note = annotation(&format!("{FREE} /Contents (Pay by Friday, please)"));
    let bytes = crate::pdf_fixture::pdf_with_page(page, content, &[note]);
    let report = docula_ingest::DocumentRouter::new().route_pdf_bytes(&bytes);
    assert_eq!(
        report.expect("route").routes[0].is_born_digital(),
        is_digital
    );
}

//! References, tabs, breaks and broken XML.

use crate::fixture::{
    DOCX, ODP, ODS, ODT, PPTX, XLSX, certain_texts, doubts, file_with, first_page, paragraph, read,
};
use docula_core::{Doubt, OfficeFormat};
use rstest::rstest;

#[rstest]
fn references_are_characters(
    #[values(DOCX, ODT, PPTX, ODP, XLSX, ODS)] format: OfficeFormat,
    #[values(
        ("AT&amp;T", "AT&T"),
        ("1 &lt; 2 &gt; 0", "1 < 2 > 0"),
        ("&quot;Ab&quot; d&apos;or", "\"Ab\" d'or"),
        ("12.50 &#8364;", "12.50 €"),
        ("12.50 &#x20AC;", "12.50 €"),
        ("a<![CDATA[ & <b>]]>", "a & <b>")
    )]
    (written, expected): (&str, &str),
) {
    let file = file_with(format, &paragraph(format, written), &[]);
    assert_eq!(certain_texts(format, file), [expected]);
}

/// The place of the character is kept, and a person looks at it.
#[rstest]
fn a_reference_without_a_character_is_in_doubt(
    #[values(DOCX, ODT, PPTX, ODP, XLSX, ODS)] format: OfficeFormat,
    #[values("&euro;", "&#0;", "&#xD800;", "&#x;")] reference: &str,
) {
    let content = paragraph(format, &format!("12{reference}50"));
    let spans = first_page(format, file_with(format, &content, &[]));
    assert_eq!(spans[0].text, "12\u{FFFD}50");
    assert_eq!(doubts(&spans), [Doubt::UnreadableText]);
}

#[rstest]
#[case::docx_tab(DOCX, "<w:p><w:r><w:t>Total</w:t><w:tab/><w:t>100.00</w:t></w:r></w:p>", &["Total\t100.00"])]
#[case::docx_aligned_tab(DOCX, "<w:p><w:r><w:t>Total</w:t><w:ptab/><w:t>9</w:t></w:r></w:p>", &["Total\t9"])]
#[case::docx_tab_stop(DOCX, r#"<w:p><w:pPr><w:tabs><w:tab w:val="left"/></w:tabs></w:pPr><w:r><w:t>A</w:t></w:r></w:p>"#, &["A"])]
#[case::docx_break(DOCX, "<w:p><w:r><w:t>12</w:t><w:br/><w:t>50</w:t><w:cr/><w:t>7</w:t></w:r></w:p>", &["12", "50", "7"])]
#[case::docx_hyphen(DOCX, "<w:p><w:r><w:t>A</w:t><w:noBreakHyphen/><w:t>7</w:t></w:r></w:p>", &["A-7"])]
#[case::docx_indented(DOCX, "<w:p>\n <w:r>\n  <w:t>A</w:t>\n </w:r>\n <w:r><w:t>B</w:t></w:r>\n</w:p>", &["AB"])]
#[case::docx_text_box(DOCX, "<w:p><w:r><w:t>12</w:t><mc:AlternateContent><mc:Choice><w:txbxContent><w:p><w:r><w:t>50</w:t></w:r></w:p></w:txbxContent></mc:Choice><mc:Fallback><w:txbxContent><w:p><w:r><w:t>50</w:t></w:r></w:p></w:txbxContent></mc:Fallback></mc:AlternateContent><w:t>9</w:t></w:r></w:p>", &["129", "50"])]
#[case::pptx_break(PPTX, "<a:p><a:r><a:t>12</a:t></a:r><a:br/><a:r><a:t>50</a:t></a:r></a:p>", &["12", "50"])]
#[case::pptx_font(PPTX, r#"<a:p><a:r><a:rPr><a:sym typeface="X"/></a:rPr><a:t>12</a:t></a:r></a:p>"#, &["12"])]
#[case::odt_tab(ODT, "<text:p>Total<text:tab/>100.00</text:p>", &["Total\t100.00"])]
#[case::odt_blanks(ODT, r#"<text:p>12<text:s/>50<text:s text:c="3"/>7</text:p>"#, &["12 50   7"])]
#[case::odt_break(ODT, "<text:p>12<text:line-break/>50</text:p>", &["12", "50"])]
#[case::odt_note(ODT, "<text:p>100<text:note><text:note-citation>1</text:note-citation><text:note-body><text:p>net</text:p></text:note-body></text:note> EUR</text:p>", &["100 EUR", "1", "net"])]
#[case::odt_name_of_picture(ODT, "<text:p>12<draw:frame><svg:title>50</svg:title></draw:frame></text:p>", &["12"])]
#[case::odp_break(ODP, "<text:p>12<text:line-break/>50</text:p>", &["12", "50"])]
#[case::ods_tab(ODS, &paragraph(ODS, "a<text:tab/>b"), &["a\tb"])]
#[case::ods_paragraphs(ODS, &paragraph(ODS, "12</text:p><text:p>50"), &["12\n50"])]
fn blanks_and_breaks_stay(
    #[case] format: OfficeFormat,
    #[case] content: &str,
    #[case] expected: &[&str],
) {
    assert_eq!(
        certain_texts(format, file_with(format, content, &[])),
        expected
    );
}

/// A symbol font decides what such a character looks like.
#[test]
fn a_symbol_is_in_doubt() {
    let content = r#"<w:p><w:r><w:t>5</w:t><w:sym w:font="Wingdings" w:char="F0FC"/></w:r></w:p>"#;
    let spans = first_page(DOCX, file_with(DOCX, content, &[]));
    assert_eq!(spans[0].text, "5\u{FFFD}");
    assert_eq!(doubts(&spans), [Doubt::UnreadableText]);
}

/// The text before the fault is not the whole document.
#[rstest]
fn broken_xml_is_an_error(
    #[values(DOCX, ODT, PPTX, ODP, XLSX, ODS)] format: OfficeFormat,
    #[values("</b>", "AT&T", "<b", "<b>")] fault: &str,
) {
    let content = paragraph(format, "A") + fault;
    let error = read(format, file_with(format, &content, &[])).expect_err("broken");
    let error = error.to_string();
    assert!(error.contains(crate::fixture::body_part(format)), "{error}");
}

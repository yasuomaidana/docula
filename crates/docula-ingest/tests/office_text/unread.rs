//! What is not read is named, with a cause, and sends the document to a person.

use crate::fixture::{
    DOCX, ODP, ODS, ODT, PPTX, XLSX, certain_texts, doubts, file_with, first_page, paragraph,
};
use docula_core::Doubt::{self, UnreadPart, UnreadPicture};
use docula_core::{BoundingBox, OfficeFormat};
use rstest::rstest;

const HEADER: &str = "<w:hdr><w:p><w:r><w:t>No. 7</w:t></w:r></w:p></w:hdr>";
const NOTES: &str = "<p:notes><p:sp><a:p><a:r><a:t>Say 50</a:t></a:r></a:p></p:sp></p:notes>";
const COMMENT: &str = "<p:cmLst><p:cm><p:text>Why?</p:text></p:cm></p:cmLst>";
const LAYOUT: &str =
    "<p:sldLayout><p:sp><a:p><a:r><a:t>Draft</a:t></a:r></a:p></p:sp></p:sldLayout>";
const LOGO: &str = "<p:sldMaster><p:pic><p:blipFill><a:blip/></p:blipFill></p:pic></p:sldMaster>";
const STYLES: &str =
    "<office:styles><style:header><text:p>No. 7</text:p></style:header></office:styles>";

/// Text and pictures that stand in other parts of the file than the body.
#[rstest]
#[case::header(DOCX, "word/header2.xml", HEADER, UnreadPart)]
#[case::footer(DOCX, "word/footer1.xml", HEADER, UnreadPart)]
#[case::footnotes(DOCX, "word/footnotes.xml", HEADER, UnreadPart)]
#[case::endnotes(DOCX, "word/endnotes.xml", HEADER, UnreadPart)]
#[case::comments(DOCX, "word/comments.xml", HEADER, UnreadPart)]
#[case::logo_in_header(
    DOCX,
    "word/header1.xml",
    "<w:hdr><w:p><w:drawing><a:blip/></w:drawing></w:p></w:hdr>",
    UnreadPicture
)]
#[case::watermark(
    DOCX,
    "word/header1.xml",
    r#"<w:hdr><w:p><v:textpath string="COPY"/></w:p></w:hdr>"#,
    UnreadPart
)]
#[case::notes_of_slide(PPTX, "ppt/notesSlides/notesSlide1.xml", NOTES, UnreadPart)]
#[case::comment_on_slide(PPTX, "ppt/comments/comment1.xml", COMMENT, UnreadPart)]
#[case::layout(PPTX, "ppt/slideLayouts/slideLayout1.xml", LAYOUT, UnreadPart)]
#[case::logo_of_master(PPTX, "ppt/slideMasters/slideMaster1.xml", LOGO, UnreadPicture)]
#[case::odt_header(ODT, "styles.xml", STYLES, UnreadPart)]
#[case::ods_header(ODS, "styles.xml", STYLES, UnreadPart)]
fn a_part_that_is_not_read_is_named(
    #[case] format: OfficeFormat,
    #[case] part: &str,
    #[case] xml: &str,
    #[case] expected: Doubt,
) {
    let spans = first_page(
        format,
        file_with(format, &paragraph(format, "A"), &[(part, xml)]),
    );
    assert_eq!(spans[0].text, "A");
    assert_eq!(doubts(&spans), [expected]);
}

/// Parts that every such file has, without a text of the document.
#[rstest]
#[case::no_footnotes(
    DOCX,
    "word/footnotes.xml",
    "<w:footnotes><w:footnote><w:p><w:r><w:separator/></w:r></w:p></w:footnote></w:footnotes>"
)]
#[case::empty_header(DOCX, "word/header1.xml", "<w:hdr><w:p/></w:hdr>")]
#[case::number_of_slide(
    PPTX,
    "ppt/notesSlides/notesSlide1.xml",
    "<p:notes><a:p><a:fld><a:t>1</a:t></a:fld></a:p></p:notes>"
)]
#[case::placeholder(
    PPTX,
    "ppt/slideMasters/slideMaster1.xml",
    "<p:sldMaster><p:sp><p:nvPr><p:ph/></p:nvPr><a:p><a:r><a:t>Click to edit</a:t></a:r></a:p></p:sp></p:sldMaster>"
)]
#[case::page_number(
    ODS,
    "styles.xml",
    "<office:styles><style:header><text:p><text:sheet-name>???</text:sheet-name></text:p></style:header><style:footer><text:p>Page <text:page-number>1</text:page-number>/<text:page-count>99</text:page-count></text:p></style:footer></office:styles>"
)]
#[case::hidden_header(ODT, "styles.xml", r#"<office:styles><style:header style:display="false"><text:p>No. 7</text:p></style:header></office:styles>"#)]
fn a_part_without_text_is_no_reason(
    #[case] format: OfficeFormat,
    #[case] part: &str,
    #[case] xml: &str,
) {
    let file = file_with(format, &paragraph(format, "A"), &[(part, xml)]);
    assert_eq!(certain_texts(format, file), ["A"]);
}

/// Elements in the body, on the slide or in the sheet.
#[rstest]
#[case::picture(DOCX, "<w:p><w:r><w:drawing><pic:pic><a:blip/></pic:pic></w:drawing></w:r></w:p>", &[UnreadPicture])]
#[case::old_picture(DOCX, "<w:p><w:r><w:pict><v:imagedata/></w:pict></w:r></w:p>", &[UnreadPicture])]
#[case::chart(DOCX, "<w:p><w:r><w:drawing><c:chart/></w:drawing></w:r></w:p>", &[UnreadPicture])]
#[case::deleted(DOCX, "<w:p><w:del><w:r><w:delText>50</w:delText></w:r></w:del></w:p>", &[UnreadPart])]
#[case::moved(DOCX, "<w:moveFrom><w:p><w:r><w:t>50</w:t></w:r></w:p></w:moveFrom>", &[UnreadPart])]
#[case::fraction(DOCX, "<w:p><m:oMath><m:t>1</m:t><m:t>2</m:t></m:oMath></w:p>", &[UnreadPart])]
#[case::other_file(DOCX, "<w:altChunk/>", &[UnreadPart])]
#[case::slide_picture(PPTX, "<p:pic><a:blip/></p:pic><p:pic><a:blip/></p:pic>", &[UnreadPicture])]
#[case::diagram(PPTX, "<p:graphicFrame><dgm:relIds/></p:graphicFrame>", &[UnreadPicture])]
#[case::sheet_drawing(XLSX, "<drawing/>", &[UnreadPicture])]
#[case::sheet_comments(XLSX, "<legacyDrawing/>", &[UnreadPart])]
#[case::sheet_header(XLSX, "<headerFooter><oddHeader>&amp;C&amp;\"Arial,Bold\"&amp;12No. 7</oddHeader></headerFooter>", &[UnreadPart])]
#[case::sheet_page_number(XLSX, "<headerFooter><oddFooter>&amp;LPage &amp;P&amp;R&amp;D &amp;K00FF00&amp;A</oddFooter></headerFooter>", &[])]
#[case::odt_picture(ODT, "<text:p><draw:frame><draw:image/></draw:frame></text:p>", &[UnreadPicture])]
#[case::odt_comment(ODT, "<text:p><office:annotation><dc:creator>Ann</dc:creator><text:p>50</text:p></office:annotation></text:p>", &[UnreadPart])]
#[case::odt_deleted(ODT, "<text:tracked-changes><text:p>50</text:p></text:tracked-changes>", &[UnreadPart])]
#[case::odt_no_changes(ODT, "<text:tracked-changes/>", &[])]
#[case::odp_picture(ODP, "<draw:frame><draw:image/></draw:frame>", &[UnreadPicture])]
#[case::ods_picture(ODS, "<table:shapes><draw:frame><draw:image/></draw:frame></table:shapes>", &[UnreadPicture])]
#[case::ods_text_box(ODS, "<table:shapes><draw:text-box><text:p>50</text:p></draw:text-box></table:shapes>", &[UnreadPart])]
#[case::ods_comment(ODS, "<table:table-row><table:table-cell><office:annotation><text:p>50</text:p></office:annotation></table:table-cell></table:table-row>", &[UnreadPart])]
fn an_element_that_is_not_read_is_named(
    #[case] format: OfficeFormat,
    #[case] element: &str,
    #[case] expected: &[Doubt],
) {
    let content = paragraph(format, "A") + element;
    let spans = first_page(format, file_with(format, &content, &[]));
    assert_eq!(spans[0].text, "A");
    assert_eq!(doubts(&spans), expected);
    assert_eq!(spans.len(), 1 + expected.len());
}

/// The footer of an ODP deck stands before the first slide.
#[test]
fn the_footer_of_a_deck_is_named() {
    let xml = "<office:body><presentation:footer-decl>Draft</presentation:footer-decl><draw:page><text:p>A</text:p></draw:page></office:body>";
    let spans = first_page(ODP, crate::fixture::zip_archive(&[("content.xml", xml)]));
    assert_eq!(doubts(&spans), [UnreadPart]);
}

/// Otherwise the reason would quote a line that is right.
#[rstest]
fn the_notes_have_lines_of_their_own(
    #[values(DOCX, PPTX, XLSX)] format: OfficeFormat,
    #[values(1, 2, 3, 40)] lines: usize,
) {
    let line = match format {
        XLSX => "<row><c><v>5</v></c></row>".to_string(),
        _ => paragraph(format, "A"),
    };
    let unread = match format {
        DOCX => "<w:altChunk/><a:blip/>",
        PPTX => "<m:oMath><m:t>1</m:t></m:oMath><a:blip/>",
        _ => "<drawing/><legacyDrawing/>",
    };
    let spans = first_page(
        format,
        file_with(format, &(line.repeat(lines) + unread), &[]),
    );
    assert_eq!(spans.len(), lines + 2);
    let boxes: Vec<_> = spans.iter().map(|span| span.bbox).collect();
    assert_eq!(BoundingBox::rows(&boxes).len(), spans.len(), "{spans:?}");
}

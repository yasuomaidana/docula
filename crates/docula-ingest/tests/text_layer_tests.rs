//! No text of a digital page may be lost in silence: it is read, or a span with confidence 0 stands in its place.

#[path = "common/pdf_fixture.rs"]
mod pdf_fixture;

use docula_core::{Doubt, SpatialSpan};
use docula_ingest::DocumentRouter;
use pdf_fixture::{HELVETICA, form, helvetica, pdf, pdf_with_page, stream, text_layer, texts};
use rstest::rstest;

/// Left and lower edge of a span in points on an A4 page; the lower edge is a fifth of the size below the baseline.
fn corner(span: &SpatialSpan) -> (f32, f32) {
    let (left, lower) = (span.bbox.top_left.x, span.bbox.bottom_right.y);
    (left * 595.0, (1.0 - lower) * 842.0)
}

#[track_caller]
fn assert_corner(span: &SpatialSpan, x: f32, baseline: f32, size: f32) {
    let (left, lower) = corner(span);
    let expected = (x, baseline - 0.2 * size);
    assert!(
        (left - expected.0).abs() < 0.1 && (lower - expected.1).abs() < 0.1,
        "{:?} is at {left}, {lower}, not at {expected:?}",
        span.text
    );
}

#[test]
fn both_show_operators_of_a_page_are_read_with_their_position() {
    let spans = helvetica(
        "BT /F1 10 Tf 72 700 Td (Acme invoice) Tj 0 -50 Td [(T) 80 (otal) -300 (72.50)] TJ ET",
    );
    assert_eq!(texts(&spans), ["Acme invoice", "Total 72.50"]);
    assert_corner(&spans[0], 72.0, 700.0, 10.0);
    assert_corner(&spans[1], 72.0, 650.0, 10.0);
    assert!(spans.iter().all(|span| span.confidence > 0.99));
}

#[rstest]
#[case::kerning("[(Invoi) 15 (ce ) -40 (n) -120 (o. 1234)] TJ", &["Invoice no. 1234"])]
#[case::numbers_as_blanks("[(Total) -250 (due) -333 (72.50)] TJ", &["Total due 72.50"])]
#[case::split_number_as_blank("[(Total) -150 -150 (72.50)] TJ", &["Total 72.50"])]
#[case::blank_is_not_doubled("[(Total ) -300 (72.50)] TJ", &["Total 72.50"])]
#[case::column("[(Total amount) -9000 (72.50)] TJ", &["Total amount", "72.50"])]
#[case::number_at_the_end("[(Total amount) -300] TJ (72.50) Tj", &["Total amount 72.50"])]
#[case::word_in_parts("(Total amount 7) Tj (2.5) Tj [(0)] TJ", &["Total amount 72.50"])]
#[case::next_line("14 TL (Total amount) Tj (72.50) '", &["Total amount", "72.50"])]
#[case::next_line_with_spacing("14 TL (Total amount) Tj 1 0.5 (72.50) \"", &["Total amount", "72.50"])]
#[case::letter_spacing("3 Tc (TOTAL 72.50) Tj", &["TOTAL 72.50"])]
#[case::octal_and_hexadecimal("[(Caf\\351 total) -300 <37322E3530>] TJ", &["Caf\u{e9} total 72.50"])]
fn text_is_put_together(#[case] shows: &str, #[case] expected: &[&str]) {
    let spans = helvetica(&format!("BT /F1 10 Tf 72 700 Td {shows} ET"));
    assert_eq!(texts(&spans), expected);
    assert!(spans.iter().all(|span| span.confidence > 0.99));
}

/// The last span starts at (`x`, `y`) with the given size.
#[rstest]
#[case::leading("BT /F1 10 Tf 14 TL 72 700 Td (Acme invoice) Tj T* (72.50) Tj ET", (72.0, 686.0, 10.0))]
#[case::leading_of_td("BT /F1 10 Tf 72 700 Td 0 -20 TD (Acme invoice) Tj T* (72.50) Tj ET", (72.0, 660.0, 10.0))]
#[case::scaled_matrix("BT /F1 1 Tf 10 0 0 10 72 700 Tm (Acme invoice) Tj 5 -2 Td (72.50) Tj ET", (122.0, 680.0, 10.0))]
#[case::current_matrix("q 2 0 0 2 10 20 cm BT /F1 5 Tf 30 300 Td (Acme invoice 72.50) Tj ET Q", (70.0, 620.0, 10.0))]
#[case::matrix_restored("q 2 0 0 2 10 20 cm Q BT /F1 10 Tf 72 700 Td (Acme invoice 72.50) Tj ET", (72.0, 700.0, 10.0))]
#[case::new_text_object("BT /F1 10 Tf 72 700 Td (Acme invoice) Tj ET BT 30 40 Td (72.50) Tj ET", (30.0, 40.0, 10.0))]
fn text_matrices_give_the_position(#[case] content: &str, #[case] (x, y, size): (f32, f32, f32)) {
    let spans = helvetica(content);
    assert_corner(spans.last().expect("text"), x, y, size);
}

/// "Total" is 22.23 points wide in Helvetica, which needs no `/Widths`.
#[rstest]
#[case::plain("", 22.23)]
#[case::character_spacing("2 Tc", 32.23)]
#[case::narrow("50 Tz", 11.115)]
#[case::narrow_with_character_spacing("50 Tz 2 Tc", 16.115)]
#[case::word_spacing_without_a_blank("7 Tw", 22.23)]
fn spacing_moves_the_next_string(#[case] state: &str, #[case] advance: f32) {
    let content = format!("BT /F1 10 Tf {state} 72 700 Td [(Total) -2000 (amount 72.50)] TJ ET");
    let spans = helvetica(&content);
    let scale = if state.contains("Tz") { 0.5 } else { 1.0 };
    assert_corner(&spans[1], 72.0 + advance + 20.0 * scale, 700.0, 10.0);
}

#[test]
fn word_spacing_and_widths_of_the_font_count() {
    let font = "<< /Type /Font /Subtype /TrueType /BaseFont /Arial /Encoding /WinAnsiEncoding \
        /FirstChar 32 /LastChar 33 /Widths [300 700] >>";
    let content = "BT /F1 10 Tf 5 Tw 72 700 Td [(! !) -1000 (Total 72.50)] TJ ET";
    let spans = text_layer(&pdf(&format!("/Font << /F1 {font} >>"), content, &[]));
    assert_corner(&spans[1], 72.0 + 7.0 + 8.0 + 7.0 + 10.0, 700.0, 10.0);
}

#[rstest]
#[case::quarter_turn(90, (0.5, 0.1))]
#[case::half_turn(180, (0.9, 0.5))]
#[case::three_quarters(270, (0.5, 0.9))]
fn a_turned_page_has_its_text_where_it_is_shown(#[case] turn: i32, #[case] (x, y): (f32, f32)) {
    let page = format!(
        "/MediaBox [100 100 1100 1100] /Rotate {turn} /Resources << /Font << /F1 {HELVETICA} >> >>"
    );
    let content = "BT /F1 10 Tf 200 600 Td (Acme invoice) Tj ET";
    let spans = text_layer(&pdf_with_page(&page, content, &[]));
    let bbox = spans[0].bbox;
    let near = bbox.with_padding(0.02);
    let point = docula_core::Point::new(x, y).expect("point");
    assert!(near.contains_point(&point), "{bbox:?}");
}

const FONTS: &str = "/Resources << /Font << /F1 5 0 R >> >>";

/// `/X` draws "Total 72.50" at (72, 700).
#[rstest]
#[case::own_font("/X Do", vec![form(FONTS, "BT /F1 10 Tf 72 700 Td [(Total) -300 (72.50)] TJ ET")])]
#[case::font_of_the_page("/X Do", vec![form("", "BT /F1 10 Tf 72 700 Td [(Total) -300 (72.50)] TJ ET")])]
#[case::own_matrix("/X Do", vec![form(
    &format!("{FONTS} /Matrix [2 0 0 2 12 100]"),
    "BT /F1 5 Tf 30 300 Td (Total 72.50) Tj ET"
)])]
#[case::placed("q 1 0 0 1 72 0 cm /X Do Q", vec![form(FONTS, "BT /F1 10 Tf 0 700 Td (Total 72.50) Tj ET")])]
#[case::nested("/X Do", vec![
    form("/Resources << /XObject << /Y 7 0 R >> >>", "q 1 0 0 1 72 0 cm /Y Do Q"),
    form(FONTS, "BT /F1 10 Tf 0 700 Td (Total 72.50) Tj ET"),
])]
#[case::draws_itself("/X Do", vec![form(
    "/Resources << /Font << /F1 5 0 R >> /XObject << /X 6 0 R >> >>",
    "BT /F1 10 Tf 72 700 Td (Total 72.50) Tj ET /X Do"
)])]
fn text_in_a_form_is_read(#[case] draw: &str, #[case] forms: Vec<String>) {
    let objects = [vec![HELVETICA.to_string()], forms].concat();
    let resources = "/Font << /F1 5 0 R >> /XObject << /X 6 0 R >>";
    let content = format!("BT /F1 10 Tf 72 750 Td (Acme invoice) Tj ET {draw}");
    let spans = text_layer(&pdf(resources, &content, &objects));
    assert_eq!(texts(&spans), ["Acme invoice", "Total 72.50"]);
    assert_corner(&spans[1], 72.0, 700.0, 10.0);
    assert!(spans.iter().all(|span| span.confidence > 0.99));
}

/// A `/ToUnicode` map: 0003 is the space, 0011 to 001A are the digits, 000F is a full stop.
fn digits() -> String {
    let map = "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapName /X def\n\
        1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n\
        2 beginbfchar\n<0003> <0020>\n<000F> <002E>\nendbfchar\n\
        1 beginbfrange\n<0011> <001A> <0030>\nendbfrange\n\
        endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
    stream("", map)
}

const SUBSET: &str = "<< /Type /Font /Subtype /Type0 /BaseFont /ABCDEF+Arial /Encoding /Identity-H \
    /ToUnicode 5 0 R /DescendantFonts [<< /Type /Font /Subtype /CIDFontType2 /DW 500 /W [3 [250] 17 26 600] >>] >>";
const EMBEDDED: &str = "/FontDescriptor << /Type /FontDescriptor /Flags 4 /FontFile2 5 0 R >>";

/// Shows `codes` with `font` between two words in Helvetica.
fn shown_with(font: &str, codes: &str) -> Vec<SpatialSpan> {
    let resources = format!("/Font << /F1 {HELVETICA} /F2 {font} >>");
    let content = format!(
        "BT /F1 10 Tf 72 700 Td (Total amount to be paid in euros) Tj 0 -20 Td /F2 10 Tf {codes} Tj ET"
    );
    text_layer(&pdf(&resources, &content, &[digits()]))
}

#[rstest]
#[case::two_byte_codes(SUBSET.to_string(), "<00180013000F00160011>", "72.50")]
#[case::map_before_encoding(
    "<< /Type /Font /Subtype /TrueType /BaseFont /A /Encoding /WinAnsiEncoding /ToUnicode 5 0 R >>".to_string(),
    "<18130F1611>",
    "72.50"
)]
#[case::map_of_an_embedded_font(
    format!("<< /Type /Font /Subtype /TrueType /BaseFont /A /ToUnicode 5 0 R {EMBEDDED} >>"),
    "<18130F1611>",
    "72.50"
)]
#[case::glyph_names(
    "<< /Type /Font /Subtype /Type3 /Encoding << /Differences [1 /seven /two.tnum /uni002E /five /zero] >> >>"
        .to_string(),
    "<0102030405>",
    "72.50"
)]
#[case::bullets("<< /Type /Font /Subtype /Type1 /BaseFont /ZapfDingbats >>".to_string(), "(l)", "\u{2022}")]
fn codes_are_read_with_the_map_of_their_font(
    #[case] font: String,
    #[case] codes: &str,
    #[case] expected: &str,
) {
    let spans = shown_with(&font, codes);
    assert_eq!(texts(&spans)[1], expected);
    assert!(spans[1].confidence > 0.99);
}

/// Word writes the bullet of a list as a private code of the font Symbol.
#[test]
fn a_bullet_of_the_symbol_font_is_read() {
    let map = |target: &str| {
        stream(
            "",
            &format!("begincmap 1 beginbfchar <0078> <{target}> endbfchar endcmap"),
        )
    };
    for (font, target, expected) in [
        ("ABCDEE+Symbol", "F0B7", "\u{2022}"),
        ("ABCDEE+Wingdings", "F0A7", "\u{2022}"),
        ("ABCDEE+Symbol", "F0B8", "\u{FFFD}"),
        ("ABCDEE+Icons", "F0B7", "\u{FFFD}"),
    ] {
        let font = SUBSET.replace("ABCDEF+Arial", font);
        let resources = format!("/Font << /F1 {HELVETICA} /F2 {font} >>");
        let content =
            "BT /F1 10 Tf 72 700 Td (Total amount to be paid) Tj 0 -20 Td /F2 10 Tf <0078> Tj ET";
        let spans = text_layer(&pdf(&resources, content, &[map(target)]));
        assert_eq!(texts(&spans)[1], expected, "{font} {target}");
    }
}

/// Chrome gives a line end for some blanks. In the text it would tear an amount from its label.
#[rstest]
#[case::line_end("000A")]
#[case::return_code("000D")]
#[case::tab("0009")]
#[case::form_feed("000C")]
#[case::line_separator("2028")]
#[case::both("000D000A")]
fn a_blank_that_ends_a_line_is_a_plain_blank(#[case] target: &str) {
    let map = format!(
        "begincmap 2 beginbfchar <0003> <{target}> <0004> <0054006F00740061006C{target}00350030> endbfchar endcmap"
    );
    let resources = format!("/Font << /F1 {HELVETICA} /F2 {SUBSET} >>");
    let content = "BT /F1 10 Tf 72 700 Td (Total amount to be paid) Tj 0 -20 Td /F2 10 Tf <000400030004> Tj ET";
    let spans = text_layer(&pdf(&resources, content, &[stream("", &map)]));
    let words: Vec<_> = spans[1]
        .text
        .split(' ')
        .filter(|word| !word.is_empty())
        .collect();
    assert_eq!(words, ["Total", "50", "Total", "50"]);
    assert!(spans[1].confidence > 0.99);
}

/// Some writers give the number of the glyph as its character, which shows nothing.
#[rstest]
#[case::control_code("0013")]
#[case::nothing("0000")]
#[case::private_code("E013")]
fn a_character_without_a_meaning_is_not_known(#[case] target: &str) {
    let map = format!("begincmap 1 beginbfchar <0013> <{target}> endbfchar endcmap");
    let resources = format!("/Font << /F1 {HELVETICA} /F2 {SUBSET} >>");
    let content =
        "BT /F1 10 Tf 72 700 Td (Total amount to be paid) Tj 0 -20 Td /F2 10 Tf <0013> Tj ET";
    let spans = text_layer(&pdf(&resources, content, &[stream("", &map)]));
    assert_eq!(texts(&spans)[1], "\u{FFFD}");
    assert!(spans[1].confidence.abs() < 1e-6);
}

/// U+FFFD with confidence 0 sends the document to a person, as with a region that OCR could not read.
#[rstest]
#[case::code_missing_in_the_map(SUBSET.to_string(), "<00180013000F00160099>", "72.5\u{FFFD}")]
#[case::glyph_without_a_known_name(
    "<< /Type /Font /Subtype /Type3 /Encoding << /Type /Encoding /Differences [55 /g17] >> >>".to_string(),
    "(72)",
    "\u{FFFD}2"
)]
#[case::embedded_font_without_a_map(
    format!("<< /Type /Font /Subtype /TrueType /BaseFont /A {EMBEDDED} >>"),
    "(72)",
    "\u{FFFD}\u{FFFD}"
)]
#[case::other_code_table(
    "<< /Type /Font /Subtype /Type0 /BaseFont /A /Encoding /90ms-RKSJ-H >>".to_string(),
    "(72)",
    "\u{FFFD}"
)]
#[case::symbols("<< /Type /Font /Subtype /Type1 /BaseFont /Symbol >>".to_string(), "(a)", "\u{FFFD}")]
fn a_code_without_a_character_is_marked(
    #[case] font: String,
    #[case] codes: &str,
    #[case] expected: &str,
) {
    let spans = shown_with(&font, codes);
    assert_eq!(texts(&spans)[1], expected);
    assert!(spans[0].confidence > 0.99);
    assert!(spans[1].confidence.abs() < 1e-6);
    assert_eq!(
        (spans[0].doubt, spans[1].doubt),
        (None, Some(Doubt::UnreadableText))
    );
}

#[rstest]
#[case::font_not_named("BT /F9 10 Tf 72 600 Td (7) Tj ET", vec![])]
#[case::no_string("BT /F1 10 Tf 72 600 Td 7 Tj ET", vec![])]
#[case::array_with_something_else("BT /F1 10 Tf 72 600 Td [/Name] TJ ET", vec![])]
#[case::content_ends_in_garbage(") > BT /F1 10 Tf 72 600 Td (Total 72.50) Tj ET", vec![])]
#[case::damaged_form("/X Do", vec![form("", ") > BT (Total 72.50) Tj ET")])]
#[case::form_that_cannot_be_unpacked("/X Do", vec![form("/Filter /NoSuchFilter", "Total 72.50")])]
fn text_operators_that_are_not_understood_are_marked(
    #[case] content: &str,
    #[case] forms: Vec<String>,
) {
    let resources = format!("/Font << /F1 {HELVETICA} >> /XObject << /X 5 0 R >>");
    let content = format!("BT /F1 10 Tf 72 700 Td (Acme invoice, page one) Tj ET {content}");
    let spans = text_layer(&pdf(&resources, &content, &forms));
    assert_eq!(texts(&spans), ["Acme invoice, page one", "\u{FFFD}"]);
    assert!(spans[1].confidence.abs() < 1e-6);
}

/// Each form draws the next one ten times: read to the end, this would take for ever.
#[test]
fn forms_that_multiply_are_not_followed_for_ever() {
    let forms: Vec<_> = (0..20)
        .map(|i| {
            let next = 6 + i;
            let resources = format!("/Resources << /XObject << /X {next} 0 R >> >>");
            form(&resources, &"/X Do ".repeat(10))
        })
        .collect();
    let resources = format!("/Font << /F1 {HELVETICA} >> /XObject << /X 5 0 R >>");
    let content = "BT /F1 10 Tf 72 700 Td (Acme invoice) Tj ET /X Do";
    let spans = text_layer(&pdf(&resources, content, &forms));
    assert_eq!(texts(&spans), ["Acme invoice", "\u{FFFD}"]);
}

#[test]
fn a_page_in_codes_nobody_can_map_is_read_by_ocr() {
    let font = format!("<< /Type /Font /Subtype /TrueType /BaseFont /A {EMBEDDED} >>");
    let content = "BT /F1 10 Tf 72 700 Td (Acme invoice 72.50) Tj ET";
    let bytes = pdf(&format!("/Font << /F1 {font} >>"), content, &[digits()]);
    let report = DocumentRouter::new()
        .route_pdf_bytes(&bytes)
        .expect("route");
    assert!(report.routes[0].needs_ocr(), "{report:?}");
}

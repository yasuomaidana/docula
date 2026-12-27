//! A small file must not make the reader work for minutes or fill the memory. What it does not read is marked.
//!
//! Without the limits each of these tests runs from a minute to days, or takes all of the memory. They do not measure
//! the time, because that says little on a computer that is busy with other tests.

#[path = "common/pdf_fixture.rs"]
mod pdf_fixture;

use docula_ingest::{DocumentRouter, PageRoute};
use pdf_fixture::{HELVETICA, form, packed_pdf, packed_stream, pdf, pdf_with_page, picture};
use rstest::rstest;
use std::fmt::Write;

const WORDS: &str = "BT /F1 10 Tf 72 700 Td (Acme invoice, page one) Tj ET";
/// Text that was read, and whether the page says that something is missing.
#[track_caller]
fn read(bytes: &[u8]) -> (usize, bool) {
    let report = DocumentRouter::new().route_pdf_bytes(bytes).expect("route");
    match &report.routes[0] {
        PageRoute::BornDigital { text_layer, .. } => {
            let length = text_layer.iter().map(|span| span.text.len()).sum();
            (length, text_layer.iter().any(|span| span.confidence < 0.01))
        }
        PageRoute::NeedsOcr { .. } => (0, true),
    }
}

/// A page with [`WORDS`] and `content`; `/F2` is object 6.
fn page_with(resources: &str, content: &str, objects: &[String]) -> Vec<u8> {
    let resources = format!("/Font << /F1 {HELVETICA} /F2 6 0 R >> {resources}");
    packed_pdf(&resources, &format!("{WORDS} {content}"), objects)
}

fn packed_form(content: &str) -> String {
    packed_stream("/Type /XObject /Subtype /Form /BBox [0 0 595 842]", content)
}

#[rstest]
#[case::long_text_in_a_form(page_with(
    "/XObject << /X 5 0 R >>",
    &"/X Do ".repeat(20_000),
    &[packed_form(&format!("BT /F1 10 Tf 72 600 Td ({}) Tj ET", "A".repeat(200_000)))],
))]
#[case::pictures_over_text(page_with(
    "/XObject << /X 5 0 R >>",
    &"q 595 0 0 842 0 0 cm /X Do Q BT 900 900 Td (a) Tj ET ".repeat(100_000),
    &[picture("")],
))]
#[case::many_short_texts(page_with(
    "/XObject << /X 5 0 R >>",
    &"/X Do ".repeat(1_000),
    &[packed_form(&"1 0 0 1 9 -9 cm BT /F1 1 Tf (a) Tj ET ".repeat(2_000))],
))]
#[case::many_columns(page_with("", &format!("BT /F1 1 Tf [{}] TJ ET", "(a)-1999".repeat(100_000)), &[]))]
#[case::many_operators(page_with("", &"n ".repeat(1_500_000), &[]))]
#[case::saved_states(page_with("", &"q ".repeat(500_000), &[]))]
#[case::blanks_in_a_stream(page_with(
    "/XObject << /X 5 0 R >>",
    "/X Do",
    &[packed_form(&" ".repeat(30_000_000))],
))]
fn work_that_multiplies_ends_soon_and_is_marked(#[case] bytes: Vec<u8>) {
    let (length, is_marked) = read(&bytes);
    assert!(is_marked);
    assert!(length < 20_000_000, "{length}");
}

fn composite_font(entries: &str) -> String {
    format!(
        "<< /Type /Font /Subtype /Type0 /BaseFont /A /Encoding /Identity-H /ToUnicode 5 0 R \
         /DescendantFonts [<< /Type /Font /Subtype /CIDFontType2 {entries} >>] >>"
    )
}

fn map(lines: &str) -> String {
    packed_stream("", &format!("/CIDInit begincmap {lines} endcmap"))
}

/// The page shows the code 3 with the font, and is read although a table of the font is out of all bounds.
#[rstest]
#[case::range_of_all_codes(
    map("beginbfrange <00000000> <FFFFFFFF> <0041> <0003> <0003> <0041> endbfrange"),
    "/DW 500",
    "A"
)]
#[case::width_of_the_last_code(
    map("beginbfchar <0003> <0041> endbfchar"),
    "/W [4294967295 [500 500 500]]",
    "A"
)]
#[case::width_of_all_codes(
    map("beginbfchar <0003> <0041> endbfchar"),
    "/W [0 4294967295 500]",
    "A"
)]
#[case::text_of_a_code(map(&format!("beginbfchar <0003> <{}> endbfchar", "0041".repeat(100_000))), "/DW 500", "\u{FFFD}")]
fn tables_of_a_font_are_bounded(#[case] map: String, #[case] widths: &str, #[case] expected: &str) {
    let bytes = page_with(
        "",
        "BT /F2 10 Tf 72 600 Td <0003> Tj ET",
        &[map, composite_font(widths)],
    );
    let report = DocumentRouter::new()
        .route_pdf_bytes(&bytes)
        .expect("route");
    let PageRoute::BornDigital { text_layer, .. } = &report.routes[0] else {
        panic!("{report:?}");
    };
    assert_eq!(text_layer[1].text, expected);
}

#[test]
fn the_last_code_can_be_the_first_of_the_widths() {
    let font = "<< /Type /Font /Subtype /TrueType /BaseFont /A /Encoding /WinAnsiEncoding \
        /FirstChar 4294967295 /Widths [500 500 500] >>";
    let content = "BT /F2 10 Tf 72 600 Td (Total 72.50) Tj ET";
    let bytes = page_with("", content, &[String::from("null"), font.to_string()]);
    assert_eq!(read(&bytes), (33, false));
}

/// A thousand fonts share one map and one table of widths.
#[test]
fn a_table_that_many_fonts_share_is_not_read_for_each_without_end() {
    let mut names = String::new();
    let mut objects = vec![
        map(&"beginbfchar <0003> <0041> endbfchar ".repeat(30_000)),
        format!("[0 [{}]]", "500 ".repeat(300_000)),
    ];
    let mut content = WORDS.to_string();
    for i in 0..1_000 {
        write!(names, "/G{i} {} 0 R ", 7 + i).expect("text");
        write!(content, " BT /G{i} 10 Tf 72 600 Td <0003> Tj ET").expect("text");
        objects.push(composite_font("/W 6 0 R"));
    }
    let resources = format!("/Font << /F1 {HELVETICA} {names} >>");
    assert!(read(&pdf(&resources, &content, &objects)).1);
}

/// Each form names all the others. The page does not draw them, but it looks for pictures in them.
#[test]
fn forms_that_name_each_other_are_searched_once() {
    let names: String = (0..200).map(|i| format!("/X{i} {} 0 R ", 5 + i)).collect();
    let resources = format!("/Resources << /XObject << {names} >> >>");
    let forms: Vec<_> = (0..200).map(|_| form(&resources, "")).collect();
    let page = format!("/Font << /F1 {HELVETICA} >> /XObject << {names} >>");
    assert_eq!(read(&pdf(&page, WORDS, &forms)), (22, false));
}

/// The work is counted for the file and not for each page.
#[test]
fn many_pages_do_not_multiply_the_work() {
    let text = format!("BT /F1 10 Tf 72 600 Td ({}) Tj ET", "A".repeat(200_000));
    let resources = format!("<< /Font << /F1 {HELVETICA} >> /XObject << /X 5 0 R >> >>");
    let page = format!("<< /Type /Page /Parent 3 0 R /Contents 4 0 R /Resources {resources} >>");
    let mut objects = vec![packed_form(&text)];
    objects.extend(vec![page; 200]);
    let kids: String = (0..200).map(|i| format!("{} 0 R ", 6 + i)).collect();
    // The entries replace those of the page: it becomes the node above the others.
    let node = format!("/Type /Pages /Kids [{kids}] /Count 200");
    let bytes = pdf_with_page(&node, &format!("{WORDS} /X Do /X Do"), &objects);

    let report = DocumentRouter::new()
        .route_pdf_bytes(&bytes)
        .expect("route");
    let is_complete = |route: &&PageRoute| match route {
        PageRoute::BornDigital { text_layer, .. } => {
            text_layer.iter().all(|span| span.confidence > 0.99)
        }
        PageRoute::NeedsOcr { .. } => false,
    };
    let complete = report.routes.iter().filter(is_complete).count();
    assert_eq!(report.routes.len(), 200);
    assert!((1..100).contains(&complete), "{complete}");
}

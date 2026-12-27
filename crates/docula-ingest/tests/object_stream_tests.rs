//! Fonts, pages and other objects can be packed in object streams, which are unpacked when a file is loaded. A small
//! file must not fill the memory with them, and what is left out must not go unnoticed.

#[path = "common/pdf_fixture.rs"]
mod pdf_fixture;

use docula_ingest::{DocumentRouter, IngestError, RouterConfig};
use pdf_fixture::{HELVETICA, packed_stream, text_layer, texts};
use rstest::rstest;
use std::fmt::Write;

/// An object stream of `objects`, each with its number.
fn object_stream(objects: &[(usize, &str)]) -> String {
    let (mut index, mut data) = (String::new(), String::new());
    for (number, object) in objects {
        write!(index, "{number} {} ", data.len()).expect("text");
        data += &format!("{object} ");
    }
    indexed_stream(objects.len(), &index, &data)
}

fn indexed_stream(count: usize, index: &str, data: &str) -> String {
    let entries = format!("/Type /ObjStm /N {count} /First {}", index.len());
    packed_stream(&entries, &format!("{index}{data}"))
}

/// A page that shows text in the font number 5. The objects from number 10 on are `streams`; `packed` says which
/// object is in which of them.
fn page_with(streams: &[String], packed: &[(usize, usize)]) -> Vec<u8> {
    let content = "BT /F1 10 Tf 72 700 Td (Invoice 42, total 72.50) Tj ET";
    let mut objects = vec![
        (1, "<< /Type /Catalog /Pages 2 0 R >>".to_string()),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string()),
        (
            3,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R >> >> >>"
                .to_string(),
        ),
        (4, pdf_fixture::stream("", content)),
    ];
    objects.extend((10..).zip(streams.iter().cloned()));
    let size = 11 + streams.len();
    let mut rows = vec!["00000000000000".to_string(); size];
    let mut file = "%PDF-1.5\n".to_string();
    for (number, object) in &objects {
        rows[*number] = format!("01{:08x}0000", file.len());
        file += &format!("{number} 0 obj\n{object}\nendobj\n");
    }
    for (number, container) in packed {
        rows[*number] = format!("02{container:08x}0000");
    }
    rows[size - 1] = format!("01{:08x}0000", file.len());
    let entries =
        format!("/Type /XRef /Size {size} /W [1 4 2] /Root 1 0 R /Filter /ASCIIHexDecode");
    let table = pdf_fixture::stream(&entries, &format!("{}>", rows.concat()));
    let start = file.len();
    file += &format!(
        "{} 0 obj\n{table}\nendobj\nstartxref\n{start}\n%%EOF\n",
        size - 1
    );
    file.into_bytes()
}

const FONT: (usize, &str) = (5, HELVETICA);

fn is_refused(bytes: &[u8], router: &DocumentRouter) -> bool {
    let result = router.route_pdf_bytes(bytes);
    matches!(result, Err(IngestError::UnpacksTooLarge { .. }))
}

#[test]
fn objects_in_object_streams_are_read() {
    let other = object_stream(&[(6, "<< /A [1 2 (])] >>")]);
    let bytes = page_with(&[object_stream(&[FONT]), other], &[(5, 10), (6, 11)]);
    let spans = text_layer(&bytes);
    assert_eq!(texts(&spans), ["Invoice 42, total 72.50"]);
    assert!(spans[0].confidence > 0.99);
}

/// The table of the file says which copy of an object counts.
#[rstest]
#[case::first(10, "Invoice 42, total 72.50")]
#[case::second(11, "NeedsOcr")]
fn an_old_copy_of_an_object_is_not_read(#[case] container: usize, #[case] expected: &str) {
    let other = "<< /Type /Font /Subtype /Type0 /BaseFont /A /Encoding /Identity-H >>";
    let streams = [object_stream(&[FONT]), object_stream(&[(5, other)])];
    let report = DocumentRouter::new()
        .route_pdf_bytes(&page_with(&streams, &[(5, container)]))
        .expect("route");
    assert!(format!("{report:?}").contains(expected), "{report:?}");
}

#[rstest]
#[case::blanks(vec![object_stream(&[FONT, (6, &" ".repeat(30_000_000))])])]
#[case::numbers(vec![object_stream(&[FONT, (6, &format!("[{}]", "0 ".repeat(1_500_000)))])])]
#[case::many_streams((0..20)
    .map(|i| object_stream(&[(5 + i % 5, &format!("[{}]", "0 ".repeat(200_000)))]))
    .collect())]
fn a_file_that_unpacks_to_too_much_is_refused(#[case] streams: Vec<String>) {
    let bytes = page_with(&streams, &[(5, 10)]);
    assert!(is_refused(&bytes, &DocumentRouter::new()));
}

/// Every entry of the index names the same long list, and each would be read on its own.
#[test]
fn an_object_that_is_named_many_times_is_not_multiplied() {
    let index: String = (20..5_000).map(|number| format!("{number} 0 ")).collect();
    let list = format!("[{}]", "0 ".repeat(100_000));
    let bytes = page_with(&[indexed_stream(4_980, &index, &list)], &[]);
    assert!(is_refused(&bytes, &DocumentRouter::new()));
}

#[test]
fn the_limit_can_be_changed() {
    let blanks = " ".repeat(5_000_000);
    let bytes = page_with(&[object_stream(&[FONT, (6, &blanks)])], &[(5, 10)]);
    assert!(is_refused(&bytes, &DocumentRouter::new()));
    let config = RouterConfig::default().with_max_unpacked_objects(6_000_000);
    let report = DocumentRouter::with_config(config).route_pdf_bytes(&bytes);
    assert_eq!(report.expect("route").born_digital_count(), 1);
}

/// `lopdf` unpacks what it can of a damaged stream, and says nothing about the rest.
#[rstest]
#[case::no_packed_data("/N 1 /First 4 /Filter /FlateDecode", "no packed data")]
#[case::cut_off("/N 2 /First 9", "6 0 5 90 << >>")]
#[case::cut_off_before_the_last("/N 2 /First 8", "6 0 5 5 << >>")]
#[case::first_by_reference("/N 1 /First 4 0 R", "5 0 << >>")]
#[case::without_an_index("/N 1", "5 0 << >>")]
fn a_file_with_a_broken_object_stream_is_refused(#[case] entries: &str, #[case] data: &str) {
    let stream = pdf_fixture::stream(&format!("/Type /ObjStm {entries}"), data);
    let result = DocumentRouter::new().route_pdf_bytes(&page_with(&[stream], &[(5, 10)]));
    let error = result.expect_err("refused");
    assert!(matches!(error, IngestError::ParseError(_)), "{error}");
}

/// Nothing can be missing where nobody refers to it. Some writers leave such entries behind.
#[rstest]
#[case::empty_at_the_end("5 0 6 END")]
#[case::beyond_the_data("5 0 6 9000")]
fn an_unused_entry_without_an_object_is_skipped(
    #[case] index: &str,
    #[values(&[(5, 10)], &[(5, 10), (6, 10)])] packed: &[(usize, usize)],
) {
    let index = index.replace("END", &HELVETICA.len().to_string()) + " ";
    let stream = indexed_stream(2, &index, HELVETICA);
    let spans = text_layer(&page_with(&[stream], packed));
    assert_eq!(texts(&spans), ["Invoice 42, total 72.50"]);
}

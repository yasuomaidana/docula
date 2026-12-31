//! Every way into the pipeline, and every way text or pages can get lost before the model sees them.

use super::*;
use docula::llm::MockLlmBackend;
use docula::pipeline::DoculaPipelineError;
use docula::preprocess::PageRasterBuffer;
use docula::{OfficeFormat, SpreadsheetSubtype, WordSubtype};
use docula_compliance::CensorPattern;
use docula_core::Doubt;
use std::path::Path;

#[path = "../../crates/docula-ingest/tests/common/zip_fixture.rs"]
mod zip_fixture;

#[path = "../../crates/docula-ingest/tests/common/image_fixture.rs"]
mod image_fixture;

const IBAN: &str = "ES9121000418450200051332";

/// The public functions that extract data from a document.
#[derive(Clone, Copy, Debug)]
pub(super) enum Entry {
    Process,
    ProcessDocument,
    Buffer,
    Reconstruct,
    Segment,
}

impl Entry {
    pub(super) async fn run(
        self,
        pipeline: &DoculaPipeline,
        source: &DocumentSource,
    ) -> ExtractionResult<Doc> {
        self.try_run(pipeline, source).await.expect("extraction")
    }

    async fn try_run(
        self,
        pipeline: &DoculaPipeline,
        source: &DocumentSource,
    ) -> Result<ExtractionResult<Doc>, DoculaPipelineError> {
        match self {
            Self::Process => pipeline.process(source).await,
            Self::ProcessDocument => pipeline.process_document("doc", source).await,
            Self::Buffer => {
                let page = pipeline.render_or_load_source(source).expect("page");
                pipeline.extract_from_buffer("doc", &page).await
            }
            Self::Reconstruct => {
                let fragments = std::slice::from_ref(source);
                pipeline.reconstruct_and_extract(fragments, None).await
            }
            Self::Segment => pipeline
                .segment_and_extract_batch(source, None)
                .await
                .map(|mut batch| batch.results.remove(0).1),
        }
    }
}

fn span(text: &str, (x0, y0, x1, y1): (f32, f32, f32, f32), confidence: f32) -> SpatialSpan {
    SpatialSpan {
        text: text.to_string(),
        bbox: BoundingBox::from_coords_clamped(x0, y0, x1, y1),
        page_index: 0,
        confidence,
        doubt: None,
    }
}

pub(super) fn clear(y: f32) -> SpatialSpan {
    span("Acme", (0.05, y, 0.2, y + 0.03), 0.99)
}

fn digital_pdf(pages: &[Page]) -> DocumentSource {
    DocumentSource::from_pdf_bytes(pdf(pages))
}

/// The reasons for review; a result must not look trustworthy when it has some.
pub(super) fn reasons(result: &ExtractionResult<Doc>) -> String {
    assert!(result.routed_to_triage, "passed: {result:?}");
    result.triage_reasons.join("\n")
}

#[rstest]
#[tokio::test]
async fn doubtful_and_missing_text_is_seen_from_every_entry_point(
    scan: DocumentSource,
    #[values(
        Entry::Process,
        Entry::ProcessDocument,
        Entry::Buffer,
        Entry::Reconstruct,
        Entry::Segment
    )]
    entry: Entry,
    #[values(
        (vec![("72.50", 0.30)], "\"72.50\" read at 0.30", 0.30),
        (vec![], "No text was read from the page", 0.0)
    )]
    (parts, reason, confidence): (Vec<(&str, f32)>, &str, f32),
) {
    let pipeline = pipeline(MockOcrEngine::with_spans(row(0.1, &parts)));
    let result = entry.run(&pipeline, &scan).await;
    assert!(reasons(&result).contains(reason), "{result:?}");
    assert!((result.confidence - confidence).abs() < 1e-6);
    assert_eq!(pipeline.triage_queue().pending_count(), 1);
}

#[rstest]
#[tokio::test]
async fn unread_pages_are_seen_from_every_entry_point_that_gets_the_file(
    #[values(
        Entry::Process,
        Entry::ProcessDocument,
        Entry::Reconstruct,
        Entry::Segment
    )]
    entry: Entry,
) {
    let source = digital_pdf(&[Page::Scanned, Page::Digital("Total 72.50, page two")]);
    let pipeline = pipeline(MockOcrEngine::with_spans(vec![clear(0.1)]));
    let result = entry.run(&pipeline, &source).await;
    assert!(reasons(&result).contains("page 2"), "{result:?}");
    assert!(result.confidence.abs() < 1e-6, "{}", result.confidence);
}

#[rstest]
#[case::two_pages(image_fixture::tiff(2, 0))]
#[case::damaged(image_fixture::tiff(1, 9_999_999))]
#[case::endless(image_fixture::tiff(2, image_fixture::FIRST_PAGE))]
#[tokio::test]
async fn later_pages_of_a_tiff_are_reported(
    #[values(
        Entry::Process,
        Entry::ProcessDocument,
        Entry::Reconstruct,
        Entry::Segment
    )]
    entry: Entry,
    #[values(true, false)] from_file: bool,
    #[case] data: Vec<u8>,
) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("scan.tiff");
    std::fs::write(&path, &data).expect("tiff");
    let source = if from_file {
        DocumentSource::from_image_path(path)
    } else {
        DocumentSource::from_image_bytes(data, Some("tiff"))
    };
    let pipeline = pipeline(MockOcrEngine::with_spans(vec![clear(0.1)]));
    let result = entry.run(&pipeline, &source).await;
    assert_eq!(reasons(&result), "1 page was not read: page 2");
    assert!(result.confidence.abs() < 1e-6, "{}", result.confidence);
}

#[rstest]
#[tokio::test]
async fn unread_pages_of_a_fragment_name_the_fragment(scan: DocumentSource) {
    let two_pages = digital_pdf(&[Page::Scanned, Page::Scanned]);
    let pipeline = pipeline(MockOcrEngine::with_spans(vec![clear(0.1)]));
    let result: ExtractionResult<Doc> = pipeline
        .reconstruct_and_extract(&[scan, two_pages], None)
        .await
        .expect("extraction");
    assert_eq!(
        reasons(&result),
        "1 page was not read: page 2 of fragment 2"
    );
}

fn workbook() -> DocumentSource {
    let sheet = |text: &str| {
        format!(
            r#"<worksheet><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>{text}</t></is></c><c r="B1"><v>72.50</v></c></row></sheetData></worksheet>"#
        )
    };
    let bytes = zip_fixture::zip_archive(&[
        ("xl/worksheets/sheet1.xml", &sheet("Acme")),
        ("xl/worksheets/sheet2.xml", &sheet("Other")),
    ]);
    DocumentSource::from_office_bytes(bytes, OfficeFormat::Spreadsheet(SpreadsheetSubtype::Xlsx))
}

fn long_text() -> DocumentSource {
    let lines = "Acme invoice\n".repeat(90);
    DocumentSource::from_office_bytes(lines, OfficeFormat::WordProcessing(WordSubtype::PlainText))
}

#[rstest]
#[case::digital_pages(
    digital_pdf(&[Page::Digital("Acme invoice, one"), Page::Digital("Acme invoice, two")]),
    "1 page was not read: page 2"
)]
#[case::sheets(workbook(), "1 page was not read: page 2")]
#[case::long_text(long_text(), "2 pages were not read, the first is page 2")]
#[tokio::test]
async fn later_pages_with_a_text_layer_are_unread_too(
    #[case] source: DocumentSource,
    #[case] reason: &str,
) {
    let (_, result) = extract(&source, NoOcrExpected).await;
    assert_eq!(reasons(&result), reason);
    assert!(result.confidence.abs() < 1e-6, "{}", result.confidence);
}

/// The code of [`page`] covers about (0.56, 0.17) to (0.87, 0.39).
#[rstest]
#[case::beside_a_code(vec![span("Total 72.50", (0.40, 0.25, 0.60, 0.28), 0.30)], 0.30)]
#[case::beside_a_code_and_clear(vec![span("Total 72.50", (0.40, 0.25, 0.60, 0.28), 0.95)], 0.95)]
#[case::beside_an_iban(
    vec![span(IBAN, (0.1, 0.7, 0.5, 0.73), 0.99), span("Total 72.50", (0.45, 0.7, 0.8, 0.73), 0.30)],
    0.30
)]
#[tokio::test]
async fn text_removed_with_its_neighbour_is_reported_and_not_quoted(
    #[case] mut spans: Vec<SpatialSpan>,
    #[case] weakest: f32,
) {
    spans.push(clear(0.6));
    let (_, result) = extract(&png(&page()), MockOcrEngine::with_spans(spans)).await;
    assert!(!result.formatted_text.contains("72.50"), "was removed");
    let reasons = reasons(&result);
    assert_eq!(
        reasons,
        format!(
            "1 line is missing because it touches an optical code or censored text (read at {weakest:.2})"
        )
    );
    assert!((result.confidence - weakest).abs() < 1e-6);
}

#[tokio::test]
async fn a_doubtful_censored_line_is_reported_and_not_quoted() {
    let spans = vec![clear(0.6), span(IBAN, (0.1, 0.7, 0.5, 0.73), 0.30)];
    let (_, result) = extract(&png(&page()), MockOcrEngine::with_spans(spans)).await;
    assert_eq!(
        reasons(&result),
        "1 censored line needs a check (read at 0.30)"
    );
}

const OTHER_TEXT: &str = "1 censored line held other text too, which is missing";
const MAY_BE_ANOTHER: &str = "1 censored line looks like a card number, but may be another number";

/// A line of an article is kept with its number. A number that is no sure article number is censored.
#[rstest]
#[case::article(&["7501055300075 COCA COLA 600ML 37.00"], "COLA", &[])]
#[case::card(&["4111 1111 1111 1111"], "", &[])]
#[case::card_and_name(&["4111 1111 1111 1111 JOHN SMITH"], "", &[OTHER_TEXT])]
#[case::article_number_alone(&[" 7501055300075 "], "", &[MAY_BE_ANOTHER])]
#[case::misread_card(&["4111 1111 1111 1112"], "", &[MAY_BE_ANOTHER])]
#[case::article_with_a_quantity(&["7501000000067 2 COCA COLA 74.00"], "COLA", &[])]
#[case::passes_both_checks(&["4006381000093 COCA COLA 37.00"], "", &[OTHER_TEXT, MAY_BE_ANOTHER])]
#[case::two_of_them(
    &["COCA COLA 7501055300075 37.00", "PAN 7501000111206"],
    "",
    &["2 censored lines held other text too, which is missing", "2 censored lines look like card numbers, but may be other numbers"]
)]
#[case::card_cut_in_two(&["Tarjeta 622202", "7501055300075 COCA COLA 37.00"], "Tarjeta", &[OTHER_TEXT, MAY_BE_ANOTHER])]
#[case::long_number(&["6222020200112345679"], "", &[])]
#[case::long_number_that_may_be_another(&["646180111800000017"], "", &[MAY_BE_ANOTHER])]
#[case::clabe(&["CLABE 646180111800000059"], "CLABE", &[])]
#[case::hard_spaces(&["4111\u{a0}1111\u{a0}1111\u{a0}1111"], "", &[])]
#[case::points(&["4111.1111.1111.1111"], "", &[])]
#[case::misread_letter(&["41l1 1111 1111 1111"], "", &[MAY_BE_ANOTHER])]
#[case::name_at_the_number(&["VISA4111111111111111"], "", &[OTHER_TEXT])]
#[case::two_rows(&["4111 1111", "1111 1111"], "", &["2 censored lines look like card numbers, but may be other numbers"])]
#[case::two_rows_with_a_name(&["VISA", "4111 1111", "1111 1111"], "VISA", &[])]
#[tokio::test]
async fn a_card_number_is_censored_and_a_doubtful_one_goes_to_review(
    scan: DocumentSource,
    #[case] lines: &[&str],
    #[case] kept: &str,
    #[case] expected: &[&str],
) {
    let mut spans = vec![clear(0.1)];
    for (i, line) in lines.iter().enumerate() {
        let y = 0.3 + 0.04 * i as f32;
        spans.push(span(line, (0.1, y, 0.8, y + 0.03), 0.99));
    }
    let pipeline = pipeline(MockOcrEngine::with_spans(spans));
    let result = pipeline.process::<Doc>(&scan).await.expect("extraction");
    let text = &result.formatted_text;
    assert_eq!(text.matches("Acme").count(), 1);
    assert!(text.contains(kept), "{text}");
    assert_eq!(text.contains("COLA"), kept == "COLA", "{text}");
    assert_eq!(result.triage_reasons, expected);
    assert_eq!(result.routed_to_triage, !expected.is_empty());
}

#[tokio::test]
async fn what_was_read_inside_a_code_or_censored_clearly_is_no_doubt() {
    let spans = vec![
        clear(0.6),
        span("#%&", (0.60, 0.20, 0.80, 0.25), 0.10),
        span(IBAN, (0.1, 0.7, 0.5, 0.73), 0.99),
    ];
    let (_, result) = extract(&png(&page()), MockOcrEngine::with_spans(spans)).await;
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
    assert!((result.confidence - 0.95).abs() < 1e-6);
}

#[rstest]
#[case::only_a_code(vec![])]
#[case::noise_inside_the_code(vec![span("#%&", (0.60, 0.20, 0.80, 0.25), 0.99)])]
#[case::blank(vec![span(" \t", (0.1, 0.6, 0.5, 0.63), 1.0), span("", (0.1, 0.7, 0.5, 0.73), 1.0)])]
#[tokio::test]
async fn a_page_with_a_code_and_no_text_goes_to_review(#[case] spans: Vec<SpatialSpan>) {
    let (_, result) = extract(&png(&page()), MockOcrEngine::with_spans(spans)).await;
    assert_eq!(result.optical_codes.len(), 1);
    assert_eq!(reasons(&result), "No text was read from the page");
    assert!(result.confidence.abs() < 1e-6, "{}", result.confidence);
}

#[tokio::test]
async fn a_page_with_nothing_but_censored_text_goes_to_review() {
    let spans = vec![span(IBAN, (0.1, 0.7, 0.5, 0.73), 0.99)];
    let (_, result) = extract(&png(&page()), MockOcrEngine::with_spans(spans)).await;
    assert_eq!(reasons(&result), "All text of the page was censored");
}

/// The native engine gives U+FFFD for a region that looks like text but has no character it can read.
#[rstest]
#[tokio::test]
async fn a_region_without_a_character_goes_to_review(scan: DocumentSource) {
    let mut region = span("\u{FFFD}", (0.1, 0.5, 0.3, 0.53), 0.0);
    region.distrust(Doubt::UnreadableRegion);
    let spans = vec![clear(0.1), region];
    let (_, result) = extract(&scan, MockOcrEngine::with_spans(spans)).await;
    let cause = "something is printed there that could not be read";
    assert!(reasons(&result).contains(cause), "{result:?}");
    assert!(result.confidence.abs() < 1e-6, "{}", result.confidence);
}

/// An engine that scores in per cent, or does not know, has not shown that it read the text well.
#[rstest]
#[case::nan(f32::NAN)]
#[case::negative_nan(-f32::NAN)]
#[case::per_cent(30.0)]
#[case::infinite(f32::INFINITY)]
#[case::negative(-1.0)]
#[tokio::test]
async fn a_confidence_that_is_none_counts_as_zero(scan: DocumentSource, #[case] confidence: f32) {
    let spans = vec![clear(0.1), span("72.50", (0.1, 0.5, 0.3, 0.53), confidence)];
    let (_, result) = extract(&scan, MockOcrEngine::with_spans(spans)).await;
    assert!(
        reasons(&result).contains("\"72.50\": the OCR engine gave no valid confidence"),
        "{result:?}"
    );
    assert!(result.confidence.abs() < 1e-6, "{}", result.confidence);
}

#[rstest]
#[case::searchable_scan(Page::SearchableScan("Acme invoice, total 72.50"), true)]
#[case::logo(Page::DigitalWithLogo("Acme invoice, total 72.50"), false)]
#[tokio::test]
async fn the_invisible_text_of_a_scan_is_not_trusted(#[case] page: Page, #[case] review: bool) {
    // The logo is looked at, and has no text.
    let (_, result) = extract(&digital_pdf(&[page]), MockOcrEngine::new()).await;
    assert!(result.formatted_text.contains("72.50"));
    let expected: &[&str] = if review {
        &["Scanned page with an embedded text layer, which was not compared with the picture"]
    } else {
        &[]
    };
    assert_eq!(result.triage_reasons, expected);
    assert_eq!(result.routed_to_triage, review);
}

fn example(dir: &Path) {
    PageRasterBuffer::new(0, RgbaImage::from_pixel(60, 60, Rgba([255; 4])), 150)
        .expect("page")
        .image
        .save(dir.join("smudged.png"))
        .expect("png");
    std::fs::write(dir.join("smudged.json"), r#"{"vendor":"Acme"}"#).expect("json");
}

#[rstest]
#[case::blank(" ", 1.0)]
#[case::a_region_without_a_character("\u{FFFD}", 0.0)]
fn an_example_without_text_is_refused(#[case] text: &str, #[case] confidence: f32) {
    let dir = tempfile::tempdir().expect("tempdir");
    example(dir.path());
    let blank = span(text, (0.1, 0.1, 0.2, 0.2), confidence);
    let error = pipeline(MockOcrEngine::with_spans(vec![blank]))
        .load_exemplar_pool(dir.path())
        .expect_err("nothing to learn from");
    assert!(error.to_string().contains("smudged"), "{error}");
}

#[rstest]
#[case::doubtful(0.30, 1)]
#[case::clear(0.99, 0)]
fn a_doubtful_example_is_warned_about(#[case] confidence: f32, #[case] warnings: usize) {
    let dir = tempfile::tempdir().expect("tempdir");
    example(dir.path());
    let ocr = MockOcrEngine::with_spans(row(0.1, &[("72.50", confidence)]));
    let pool = pipeline(ocr).load_exemplar_pool(dir.path()).expect("pool");
    let doubts = DoculaPipeline::builder()
        .with_exemplar_pool(pool)
        .build()
        .exemplar_doubts();
    assert_eq!(doubts.len(), warnings, "{doubts:?}");
    assert!(doubts.iter().all(|d| d.starts_with("Example smudged: Low")));
}

#[rstest]
#[case::searchable_scan(Page::SearchableScan("Acme invoice, total 72.50"), 1)]
#[case::digital(Page::DigitalWithLogo("Acme invoice, total 72.50"), 0)]
fn an_example_with_the_text_layer_of_a_scan_is_warned_about(
    #[case] page: Page,
    #[case] warnings: usize,
) {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("old.pdf"), pdf(&[page])).expect("pdf");
    std::fs::write(dir.path().join("old.json"), ANSWER).expect("json");
    let pool = pipeline(MockOcrEngine::new())
        .load_exemplar_pool(dir.path())
        .expect("pool");
    let doubts = DoculaPipeline::builder()
        .with_exemplar_pool(pool)
        .build()
        .exemplar_doubts();
    assert_eq!(doubts.len(), warnings, "{doubts:?}");
    assert!(
        doubts
            .iter()
            .all(|d| d.starts_with("Example old: Scanned page with an embedded text layer"))
    );
}

/// A redactor with other patterns hides its text from the reasons too.
#[rstest]
#[tokio::test]
async fn text_censored_by_a_custom_pattern_is_not_quoted(scan: DocumentSource) {
    let pattern = CensorPattern::new("name", "Jane", docula_compliance::ActionDirective::Censor)
        .expect("pattern");
    let spans = vec![clear(0.1), span("Jane Doe", (0.1, 0.5, 0.3, 0.53), 0.2)];
    let result = DoculaPipeline::builder()
        .with_ocr_engine(Arc::new(MockOcrEngine::with_spans(spans)))
        .with_llm_backend(Arc::new(MockLlmBackend::with_canned_response(ANSWER)))
        .with_compliance_redactor(docula_compliance::ComplianceRedactor::new(vec![pattern]))
        .build()
        .process::<Doc>(&scan)
        .await
        .expect("extraction");
    assert!(!reasons(&result).contains("Jane"));
}

/// The router refuses a PDF that would fill the memory. The renderer has no such limit, so it must not come first.
#[rstest]
#[case::process(Entry::Process)]
#[case::reconstruct(Entry::Reconstruct)]
#[case::segment(Entry::Segment)]
#[tokio::test]
async fn a_pdf_is_checked_before_it_is_rendered(#[case] entry: Entry) {
    let source = DocumentSource::from_pdf_bytes(b"%PDF-1.7 and nothing else".to_vec());
    let result = entry.try_run(&pipeline(NoOcrExpected), &source).await;
    assert!(
        matches!(result, Err(DoculaPipelineError::Ingest(_))),
        "{result:?}"
    );
}

#[test]
fn an_example_is_checked_before_it_is_rendered() {
    let dir = tempfile::tempdir().expect("dir");
    std::fs::write(dir.path().join("a.json"), "{}").expect("json");
    std::fs::write(dir.path().join("a.pdf"), "%PDF-1.7 and nothing else").expect("pdf");
    let result = pipeline(NoOcrExpected).load_exemplar_pool(dir.path());
    assert!(matches!(result, Err(DoculaPipelineError::Ingest(_))));
}

/// Whatever the way in, a pipeline that was given no model must not answer.
#[rstest]
#[case::process(Entry::Process)]
#[case::process_document(Entry::ProcessDocument)]
#[case::buffer(Entry::Buffer)]
#[case::reconstruct(Entry::Reconstruct)]
#[case::segment(Entry::Segment)]
#[tokio::test]
async fn no_entry_answers_without_a_backend(#[case] entry: Entry, scan: DocumentSource) {
    let pipeline = DoculaPipeline::builder()
        .with_ocr_engine(Arc::new(MockOcrEngine::with_spans(vec![clear(0.1)])))
        .build();
    let error = entry
        .try_run(&pipeline, &scan)
        .await
        .expect_err("nothing read this document");
    assert!(
        error.to_string().contains("No LLM backend is configured"),
        "{error}"
    );
}

//! A picture beside digital text is read, or the document goes to review with a reason that names it.

use super::every_path::{Entry, reasons};
use super::pdf_fixture::{HELVETICA, grey_picture, pdf, picture_of};
use super::*;

const LINES: [&str; 6] = [
    "Dear customer, thank you for your order. We confirm the delivery of the goods below.",
    "The goods leave our warehouse on Monday and reach you within three working days.",
    "Please check them on arrival and report any damage to your contact person in writing.",
    "Payment is due within 30 days without deduction. The receipt of the taxi is below.",
    "With kind regards,",
    "Jane Roe, Sales",
];
/// The lower left corner is at (100, 100), so the picture covers 0.168 to 0.55 across and 0.543 to 0.881 down.
const RECEIPT: &str = "q 227 0 0 284 100 100 cm /X Do Q";
/// Strokes of one line in the middle of the page, and at its head.
const LINE: &str = "q 300 0 0 60 100 300 cm /X Do Q";
const LETTERHEAD: &str = "q 300 0 0 60 100 780 cm /X Do Q";
const LOGO: &str = "q 120 0 0 60 400 760 cm /X Do Q";

/// A letter with 250 characters and more, and with this content. `/X` is `picture`.
fn letter(content: &str, picture: &str) -> DocumentSource {
    let lines: String = LINES.map(|line| format!("({line}) Tj T* ")).concat();
    let resources = format!("/Font << /F1 {HELVETICA} >> /XObject << /X 5 0 R >>");
    let content = format!("BT /F1 10 Tf 20 TL 60 720 Td {lines} ET {content}");
    DocumentSource::from_pdf_bytes(pdf(&resources, &content, &[picture.to_string()]))
}

/// Rows of dark strokes on light paper, like `rows` lines of print, each with 20 strokes.
fn print(rows: usize) -> String {
    let pixel = |x: usize, y: usize| {
        let is_print = (y / 6) % 2 == 1 && y / 12 < rows && (20..180).contains(&x);
        if is_print && x % 8 < 4 { ' ' } else { '~' }
    };
    let data: String = (0..200 * 240).map(|i| pixel(i % 200, i / 200)).collect();
    grey_picture(200, 240, "", &data)
}

/// One line with 40 strokes, in the middle of the picture.
fn long_line() -> String {
    let is_print =
        |x: usize, y: usize| (16..24).contains(&y) && (20..180).contains(&x) && x % 4 < 2;
    let pixel = |i: usize| if is_print(i % 200, i / 200) { ' ' } else { '~' };
    let data: String = (0..200 * 40).map(pixel).collect();
    grey_picture(200, 40, "", &data)
}

/// A letter with a receipt on it.
#[fixture]
fn receipt() -> DocumentSource {
    letter(RECEIPT, &print(8))
}

/// Gives one line of text in the middle of whatever it gets, and checks that there is a picture to see.
struct OneLine(&'static str, f32);

impl OcrEngine for OneLine {
    fn extract_spans(&self, image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
        assert!(image.pixels().any(|pixel| pixel[0] < 90), "a picture");
        let place = BoundingBox::from_coords_clamped(0.25, 0.45, 0.75, 0.55);
        let span = SpatialSpan::with_clamped_confidence(self.0, place, 0, self.1);
        Ok(vec![span])
    }
}

#[rstest]
#[tokio::test]
async fn a_receipt_beside_a_letter_is_read(
    receipt: DocumentSource,
    #[values(Entry::Process, Entry::ProcessDocument)] entry: Entry,
) {
    let result = entry
        .run(&pipeline(OneLine("Total 72.50", 0.97)), &receipt)
        .await;
    assert!(result.formatted_text.contains("Total 72.50"), "{result:?}");
    assert!(result.formatted_text.contains("Dear customer"));
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
}

#[rstest]
#[case::amount(RECEIPT, 8, "Total 72.50", 0.4, true)]
#[case::amount_in_a_logo(LOGO, 1, "72.50", 0.4, true)]
#[case::word_in_a_receipt(RECEIPT, 8, "Total", 0.4, true)]
#[case::name_in_a_logo(LOGO, 1, "Acme", 0.4, false)]
#[tokio::test]
async fn doubtful_text_of_a_picture_goes_to_review(
    #[case] place: &str,
    #[case] rows: usize,
    #[case] text: &'static str,
    #[case] confidence: f32,
    #[case] review: bool,
) {
    let source = letter(place, &print(rows));
    let (_, result) = extract(&source, OneLine(text, confidence)).await;
    assert_eq!(result.routed_to_triage, review, "{result:?}");
    assert_eq!(result.formatted_text.contains(text), review);
}

/// The text gets its place on the page and not the one in the picture.
#[rstest]
#[tokio::test]
async fn the_text_of_a_picture_stands_where_the_picture_is(receipt: DocumentSource) {
    let (_, result) = extract(&receipt, OneLine("Total 72.50", 0.97)).await;
    let lines: Vec<_> = result.formatted_text.lines().collect();
    let of = |text: &str| lines.iter().position(|line| line.contains(text));
    assert!(of("Jane Roe") < of("Total 72.50"), "{lines:?}");
}

const NOT_READ: &str =
    "1 picture was not read: on page 1, 17 % from the left and 54 % from the top, 13 % of the page";

#[rstest]
#[case::receipt(RECEIPT, print(8), &[NOT_READ])]
#[case::photo_without_lines(RECEIPT, print(1), &[NOT_READ])]
#[case::logo(LOGO, print(1), &[])]
#[case::receipt_in_the_head("q 100 0 0 120 460 690 cm /X Do Q", print(8), &["1 picture was not read: on page 1, 77 % from the left and 4 % from the top, 2 % of the page"])]
#[case::long_line(LINE, long_line(), &[LINE_NOT_READ])]
#[case::long_line_in_the_letterhead(LETTERHEAD, long_line(), &[])]
#[tokio::test]
async fn without_an_engine_a_picture_is_reported_unless_it_is_a_decoration(
    #[case] place: &str,
    #[case] picture: String,
    #[case] expected: &[&str],
) {
    let source = letter(place, &picture);
    let pipeline = DoculaPipeline::builder()
        .with_llm_backend(Arc::new(MockLlmBackend::with_canned_response(ANSWER)))
        .build();
    let result = pipeline.process::<Doc>(&source).await.expect("extraction");
    assert_eq!(result.triage_reasons, expected);
}

const LINE_NOT_READ: &str =
    "1 picture was not read: on page 1, 17 % from the left and 57 % from the top, 4 % of the page";

/// An amount that the engine does not see must not be lost without a word.
#[rstest]
#[case::receipt(RECEIPT, print(8), &[NOT_READ])]
#[case::long_line(LINE, long_line(), &[LINE_NOT_READ])]
#[case::logo(LOGO, print(1), &[])]
#[tokio::test]
async fn a_picture_in_which_ocr_finds_nothing_is_reported_unless_it_is_a_decoration(
    #[case] place: &str,
    #[case] picture: String,
    #[case] expected: &[&str],
) {
    let (_, result) = extract(&letter(place, &picture), MockOcrEngine::new()).await;
    assert_eq!(result.triage_reasons, expected);
}

/// The renderer leaves out what it cannot unpack, and then there is nothing to read.
#[tokio::test]
async fn a_picture_that_cannot_be_drawn_is_reported() {
    let source = letter(RECEIPT, &picture_of(60, 80, "/Filter /JPXDecode"));
    let (_, result) = extract(&source, NoOcrExpected).await;
    assert_eq!(reasons(&result), NOT_READ);
    assert!(result.confidence.abs() < 1e-6);
}

/// The digital text on a preprinted form is not read a second time.
#[tokio::test]
async fn digital_text_on_a_picture_is_painted_over() {
    struct Darkest;
    impl OcrEngine for Darkest {
        fn extract_spans(&self, image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
            let dark = image.pixels().filter(|pixel| pixel[0] < 20).count();
            assert_eq!(dark, 0, "black letters are left");
            Ok(Vec::new())
        }
    }
    let content = format!("{RECEIPT} BT /F1 14 Tf 130 200 Td (Jagged quay 72.50) Tj ET");
    let (_, result) = extract(&letter(&content, &print(8)), Darkest).await;
    assert_eq!(result.formatted_text.matches("72.50").count(), 1);
}

#[rstest]
#[tokio::test]
async fn an_example_with_a_picture_is_read_too(receipt: DocumentSource) {
    let dir = tempfile::tempdir().expect("tempdir");
    let DocumentSource::PdfBytes(bytes) = receipt else {
        panic!("a PDF in memory");
    };
    std::fs::write(dir.path().join("old.pdf"), bytes).expect("pdf");
    std::fs::write(dir.path().join("old.json"), ANSWER).expect("json");
    let pool = pipeline(OneLine("Total 72.50", 0.97))
        .load_exemplar_pool(dir.path())
        .expect("pool");
    let lines = &pool.all()[0].spatial_layout.lines;
    assert!(lines.iter().any(|line| line.text.contains("72.50")));
}

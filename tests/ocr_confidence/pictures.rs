//! A picture beside digital text is read, or the document goes to review with a reason that names it.

use super::every_path::{Entry, reasons};
use super::pdf_fixture::{HELVETICA, grey_picture, pdf, picture_of};
use super::*;
use docula_core::Doubt;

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

/// Dark strokes on light paper, `width` wide, with gaps of the same width.
fn strokes(size: (usize, usize), width: usize, is_print: impl Fn(usize, usize) -> bool) -> String {
    let pixel = |x: usize, y: usize| {
        if is_print(x, y) && x % (2 * width) < width {
            ' '
        } else {
            '~'
        }
    };
    let data = (0..size.0 * size.1).map(|i| pixel(i % size.0, i / size.0));
    grey_picture(size.0, size.1, "", &data.collect::<String>())
}

/// What is read of a letter with this content and picture.
async fn read(
    content: &str,
    picture: &str,
    engine: impl OcrEngine + 'static,
) -> ExtractionResult<Doc> {
    extract(&letter(content, picture), engine).await.1
}

/// Something like `rows` lines of print, each with 20 strokes.
fn print(rows: usize) -> String {
    let is_print = |x: usize, y: usize| (y / 6) % 2 == 1 && y / 12 < rows && (20..180).contains(&x);
    strokes((200, 240), 4, is_print)
}

/// Eight lines of print.
#[fixture]
fn rows() -> String {
    print(8)
}

/// One line with 40 strokes, in the middle of the picture.
fn long_line() -> String {
    strokes((200, 40), 2, |x, y| {
        (16..24).contains(&y) && (20..180).contains(&x)
    })
}

/// A line that is eight times as long as high, like "Total EUR 72.50".
fn short_line() -> String {
    strokes((200, 40), 4, |x, y| {
        (12..24).contains(&y) && (20..116).contains(&x)
    })
}

/// Light on the left and dark on the right, without an edge.
fn soft_colours() -> String {
    let data: String = (0..200 * 40)
        .map(|i| char::from(b'~' - (i % 200 / 4) as u8))
        .collect();
    grey_picture(200, 40, "", &data)
}

/// A letter with a receipt of one line on it.
#[fixture]
fn receipt() -> DocumentSource {
    letter(RECEIPT, &long_line())
}

/// Gives one line of text over the middle of whatever it gets, and checks that there is a picture to see.
struct OneLine(&'static str, f32);

impl OcrEngine for OneLine {
    fn extract_spans(&self, image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
        assert!(image.pixels().any(|pixel| pixel[0] < 90), "a picture");
        let place = BoundingBox::from_coords_clamped(0.05, 0.3, 0.95, 0.7);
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

/// The letters of a sender say nothing about the document, and OCR gives a few for a scribble or a leaf too. Everything else
/// can.
#[rstest]
#[case::amount(LINE, long_line(), "Total 72.50", 0.4, true)]
#[case::word(LINE, long_line(), "PAID", 0.4, true)]
#[case::word_in_a_short_line(LINE, short_line(), "PAID", 0.4, true)]
#[case::amount_in_the_letterhead(LOGO, short_line(), "72.50", 0.4, true)]
#[case::name_in_the_letterhead(LOGO, short_line(), "Acme", 0.6, false)]
#[case::region_that_cannot_be_read(LOGO, short_line(), "\u{FFFD}", 0.4, true)]
#[case::scribble(LINE, soft_colours(), "Wul", 0.4, false)]
#[case::digit_for_a_scribble(LINE, soft_colours(), "8", 0.4, true)]
#[case::large_letters_on_their_side(LINE, soft_colours(), "園", 0.58, true)]
#[case::sign_in_a_photo(RECEIPT, soft_colours(), "B", 0.4, false)]
#[case::word_in_a_photo(RECEIPT, soft_colours(), "Bar", 0.4, true)]
#[tokio::test]
async fn doubtful_text_of_a_picture_goes_to_review(
    #[case] place: &str,
    #[case] picture: String,
    #[case] text: &'static str,
    #[case] confidence: f32,
    #[case] review: bool,
) {
    let result = read(place, &picture, OneLine(text, confidence)).await;
    assert_eq!(result.routed_to_triage, review, "{result:?}");
    assert_eq!(result.formatted_text.contains(text), review);
}

/// Letters of 32 points are too high for a line of ordinary print. An engine that finds nothing in them, or a sign, must not
/// hide them.
#[rstest]
#[case::nothing(None)]
#[case::one_sign(Some("W"))]
#[tokio::test]
async fn a_headline_that_is_not_read_is_reported(#[case] sign: Option<&str>) {
    let picture = strokes((200, 100), 6, |x, y| {
        (40..70).contains(&y) && (20..180).contains(&x)
    });
    let place = BoundingBox::from_coords_clamped(0.0, 0.0, 1.0, 1.0);
    let span = |text| SpatialSpan::with_clamped_confidence(text, place, 0, 0.4);
    let engine = MockOcrEngine::with_spans(sign.map(span).into_iter().collect());
    let content = "q 160 0 0 80 100 300 cm /X Do Q";
    let result = read(content, &picture, engine).await;
    assert_eq!(result.triage_reasons.len(), 1, "{result:?}");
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

const LINE_NOT_READ: &str =
    "1 picture was not read: on page 1, 17 % from the left and 57 % from the top, 4 % of the page";

/// An amount must not be lost without a word, neither without an engine nor when the engine finds nothing. The last value
/// says whether that is so without an engine too: it cannot tell a sender from an amount in the letterhead.
#[rstest]
#[case::receipt(RECEIPT, print(8), &[NOT_READ], true)]
#[case::receipt_in_the_head("q 100 0 0 120 460 690 cm /X Do Q", print(8), &["1 picture was not read: on page 1, 77 % from the left and 4 % from the top, 2 % of the page"], true)]
#[case::long_line(LINE, long_line(), &[LINE_NOT_READ], true)]
#[case::short_line(LINE, short_line(), &[LINE_NOT_READ], true)]
#[case::line_of_12_points("q 100 0 0 20 100 300 cm /X Do Q", short_line(), &["1 picture was not read: on page 1, 17 % from the left and 62 % from the top, less than 1 % of the page"], true)]
#[case::line_in_the_letterhead(LETTERHEAD, long_line(), &["1 picture was not read: on page 1, 17 % from the left and 0 % from the top, 4 % of the page"], false)]
#[case::soft_colours(LINE, soft_colours(), &[], true)]
#[case::side_strip("q 42 0 0 842 0 0 cm /X Do Q", soft_colours(), &[], true)]
#[tokio::test]
async fn a_picture_with_print_that_nobody_read_is_reported(
    #[case] place: &str,
    #[case] picture: String,
    #[case] expected: &[&str],
    #[case] is_reported_without_engine: bool,
    #[values(false, true)] has_engine: bool,
) {
    let source = letter(place, &picture);
    let llm = Arc::new(MockLlmBackend::with_canned_response(ANSWER));
    let mut builder = DoculaPipeline::builder().with_llm_backend(llm);
    if has_engine {
        builder = builder.with_ocr_engine(Arc::new(MockOcrEngine::new()));
    }
    let result = builder.build().process::<Doc>(&source).await;
    let result = result.expect("extraction");
    let is_reported = has_engine || is_reported_without_engine;
    let expected = if is_reported { expected } else { &[] };
    assert_eq!(result.triage_reasons, expected);
}

/// The engine reads a receipt of eight lines, all but `left_out`. The strokes stand below each other like the letters of a
/// printer, which looks like lines across the text.
#[rstest]
#[case::all(8, &[])]
#[case::without_the_fifth_line(4, &[NOT_READ])]
#[case::without_the_last_line(7, &[NOT_READ])]
#[tokio::test]
async fn a_picture_that_is_read_in_part_is_reported(
    rows: String,
    #[case] left_out: usize,
    #[case] expected: &[&str],
) {
    // The place goes from 0.535 to 0.885 down the page, the picture from 0.543 to 0.881.
    let down = |y: usize| (0.543 - 0.535 + y as f32 / 240.0 * 0.337) / 0.35;
    let line = |row: usize| {
        let (top, bottom) = (down(row * 12 + 4), down(row * 12 + 14));
        let place = BoundingBox::from_coords_clamped(0.09, top, 0.91, bottom);
        SpatialSpan::with_clamped_confidence(format!("Taxi {row}2.40"), place, 0, 0.99)
    };
    let lines = (0..8).filter(|row| *row != left_out).map(line);
    let engine = MockOcrEngine::with_spans(lines.collect());
    let result = read(RECEIPT, &rows, engine).await;
    assert!(result.formatted_text.contains("Taxi 02.40"));
    assert_eq!(result.triage_reasons, expected);
}

/// "PAID" on its side beside lines that are read.
#[tokio::test]
async fn print_on_its_side_beside_what_is_read_is_reported() {
    let picture = strokes((200, 240), 4, |x, y| {
        (6..12).contains(&y) && (20..180).contains(&x)
            || (100..112).contains(&x) && y > 60 && y % 8 < 4
    });
    let place = BoundingBox::from_coords_clamped(0.09, 0.01, 0.91, 0.06);
    let span = SpatialSpan::with_clamped_confidence("Taxi 12.40", place, 0, 0.99);
    let result = read(RECEIPT, &picture, MockOcrEngine::with_spans(vec![span])).await;
    assert_eq!(result.triage_reasons, [NOT_READ]);
}

/// What OCR reads below slanted letters can be wrong: "431.16" became ".16".
#[rstest]
#[tokio::test]
async fn a_picture_below_slanted_text_is_reported_and_not_read(rows: String) {
    let content = format!("{RECEIPT} BT /F1 24 Tf 0.7 0.7 -0.7 0.7 180 200 Tm (COPY) Tj ET");
    let result = read(&content, &rows, NoOcrExpected).await;
    assert_eq!(result.triage_reasons, [NOT_READ]);
}

/// A tall picture and a low one beside its foot are one place. The corner between them is painted over, the pictures are
/// not.
#[rstest]
#[tokio::test]
async fn what_is_beside_a_picture_is_painted_over_and_no_more(rows: String) {
    struct Corner;
    impl OcrEngine for Corner {
        fn extract_spans(&self, image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
            let (width, height) = image.dimensions();
            let dark = |from: u32, to: u32| {
                let columns = from * width / 300..to * width / 300;
                let points = columns.flat_map(|x| (0..height / 2).map(move |y| (x, y)));
                points
                    .filter(|(x, y)| image.get_pixel(*x, *y)[0] < 90)
                    .count()
            };
            assert!(dark(70, 90) > 100, "the end of the lines is missing");
            assert_eq!(dark(120, 300), 0, "digital text is left");
            Ok(Vec::new())
        }
    }
    let content = "q 100 0 0 240 100 100 cm /X Do Q q 200 0 0 60 200 100 cm /X Do Q \
                   BT /F1 14 Tf 260 250 Td (Jagged quay 72.50) Tj ET";
    let result = read(content, &rows, Corner).await;
    assert_eq!(result.formatted_text.matches("72.50").count(), 1);
}

/// "SALE" in large letters beside a table.
#[tokio::test]
async fn large_letters_of_a_picture_do_not_join_the_rows_beside_them() {
    let row = |i: usize| format!("BT /F1 10 Tf 420 {} Td (Row {i}) Tj ET ", 260 - 14 * i);
    let rows: String = (0..5).map(row).collect();
    let content = format!("q 300 0 0 100 100 180 cm /X Do Q {rows}");
    let result = read(&content, &long_line(), OneLine("SALE", 0.99)).await;
    let lines = result.formatted_text.lines();
    let lines: Vec<_> = lines.filter(|line| line.contains("Row")).collect();
    assert_eq!(lines.len(), 5, "{lines:?}");
    assert!(result.formatted_text.contains("SALE"));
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
#[rstest]
#[tokio::test]
async fn digital_text_on_a_picture_is_painted_over(rows: String) {
    struct Darkest;
    impl OcrEngine for Darkest {
        fn extract_spans(&self, image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
            let dark = image.pixels().filter(|pixel| pixel[0] < 20).count();
            assert_eq!(dark, 0, "black letters are left");
            Ok(Vec::new())
        }
    }
    let content = format!("{RECEIPT} BT /F1 14 Tf 130 200 Td (Jagged quay 72.50) Tj ET");
    let result = read(&content, &rows, Darkest).await;
    assert_eq!(result.formatted_text.matches("72.50").count(), 1);
}

/// If it cannot be read, the example says that a picture is missing.
#[rstest]
#[case::read(vec![SpatialSpan::with_clamped_confidence("Total 72.50", BoundingBox::from_coords_clamped(0.05, 0.3, 0.95, 0.7), 0, 0.97)], ("Total 72.50", None))]
#[case::not_read(vec![], ("\u{FFFD}", Some(Doubt::UnreadPicture)))]
#[tokio::test]
async fn an_example_with_a_picture_is_read_too(
    receipt: DocumentSource,
    #[case] read: Vec<SpatialSpan>,
    #[case] expected: (&str, Option<Doubt>),
) {
    let dir = tempfile::tempdir().expect("tempdir");
    let DocumentSource::PdfBytes(bytes) = receipt else {
        panic!("a PDF in memory");
    };
    std::fs::write(dir.path().join("old.pdf"), bytes).expect("pdf");
    std::fs::write(dir.path().join("old.json"), ANSWER).expect("json");
    let pool = pipeline(MockOcrEngine::with_spans(read))
        .load_exemplar_pool(dir.path())
        .expect("pool");
    let lines = &pool.all()[0].spatial_layout.lines;
    let mut spans = lines.iter().flat_map(|line| &line.spans);
    assert!(spans.any(|span| (span.text.as_str(), span.doubt) == expected));
}

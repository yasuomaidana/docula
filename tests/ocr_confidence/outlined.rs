//! Letters that are drawn as shapes beside digital text are read, or the document goes to review and says where they are.

use super::every_path::{Entry, reasons};
use super::outlines::outlined;
use super::pdf_fixture::{HELVETICA, pdf};
use super::*;

/// A letter, and "72.50" as shapes at the lower left. Its own text does not say the amount.
#[fixture]
fn letter() -> DocumentSource {
    let amount = outlined("72.50", (100.0, 400.0), 12.0, "f");
    let content = format!("BT /F1 10 Tf 60 720 Td (Dear customer, you owe us:) Tj ET {amount}");
    let resources = format!("/Font << /F1 {HELVETICA} >>");
    DocumentSource::from_pdf_bytes(pdf(&resources, &content, &[]))
}

/// Gives these texts in the middle of what it gets, and checks that there is something dark to see.
struct Reads(&'static [(&'static str, f32)]);

impl OcrEngine for Reads {
    fn extract_spans(&self, image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
        assert!(image.pixels().any(|pixel| pixel[0] < 90), "the letters");
        assert!(image.height() < 800, "only that part of the page");
        let place = BoundingBox::from_coords_clamped(0.1, 0.3, 0.9, 0.7);
        let span = |(text, confidence): &(&str, f32)| {
            SpatialSpan::with_clamped_confidence(*text, place, 0, *confidence)
        };
        Ok(self.0.iter().map(span).collect())
    }
}

#[rstest]
#[tokio::test]
async fn an_outlined_amount_is_read(
    letter: DocumentSource,
    #[values(Entry::Process, Entry::ProcessDocument)] entry: Entry,
) {
    let result = entry
        .run(&pipeline(Reads(&[("72.50", 0.97)])), &letter)
        .await;
    assert!(result.formatted_text.contains("72.50"), "{result:?}");
    assert!(result.formatted_text.contains("Dear customer"));
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
}

/// A word counts too, not only a digit as in a logo that is a picture.
#[rstest]
#[case::amount("72.50")]
#[case::word("Paid")]
#[tokio::test]
async fn an_outlined_text_that_is_read_with_doubt_goes_to_review(
    letter: DocumentSource,
    #[case] text: &'static str,
) {
    let reads: &'static [_] = Box::leak(Box::new([(text, 0.4)]));
    let (_, result) = extract(&letter, Reads(reads)).await;
    assert!(result.routed_to_triage);
    assert!(reasons(&result).contains(text), "{result:?}");
}

/// Finds text only up to the middle of the amount.
struct ReadsHalf;

impl OcrEngine for ReadsHalf {
    fn extract_spans(&self, _: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
        let place = BoundingBox::from_coords_clamped(0.1, 0.3, 0.5, 0.7);
        Ok(vec![SpatialSpan::with_clamped_confidence(
            "72", place, 0, 0.97,
        )])
    }
}

/// The file says how long the line is, so what OCR leaves out of it is known.
#[rstest]
#[tokio::test]
async fn an_outlined_line_that_is_read_in_part_goes_to_review(letter: DocumentSource) {
    let (_, result) = extract(&letter, ReadsHalf).await;
    assert!(result.formatted_text.contains("72"), "{result:?}");
    assert!(
        reasons(&result).contains("1 outlined text was not read: on page 1, 17 %"),
        "{result:?}"
    );
}

const NOT_READ: &str =
    "1 outlined text was not read: on page 1, 16 % from the left and 50 % from the top";

#[rstest]
#[tokio::test]
async fn outlined_text_in_which_ocr_finds_nothing_goes_to_review(letter: DocumentSource) {
    let (_, result) = extract(&letter, Reads(&[])).await;
    assert_eq!(reasons(&result), NOT_READ);
    assert!(result.confidence.abs() < 1e-6);
}

#[rstest]
#[tokio::test]
async fn without_an_engine_outlined_text_goes_to_review(letter: DocumentSource) {
    let pipeline = DoculaPipeline::builder()
        .with_llm_backend(Arc::new(MockLlmBackend::with_canned_response(ANSWER)))
        .build();
    let result = pipeline.process::<Doc>(&letter).await.expect("extraction");
    assert_eq!(result.triage_reasons, [NOT_READ]);
}

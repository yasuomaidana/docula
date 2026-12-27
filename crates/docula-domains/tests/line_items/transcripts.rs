//! The hand-checked transcripts of the pictures in `tests/fixtures`, as spans.
//!
//! `tests/native/receipts.rs` of the workspace reads the pictures themselves, but needs the OCR models.

use crate::reasons;
use docula_core::{BoundingBox, SpatialSpan};
use docula_domains::line_items::{Reconciliation, UnparsedReason, parse_receipt};
use rstest::rstest;

const TEXT_HEIGHT: f32 = 12.0;
const PAGE: f32 = 1100.0;

/// Every line of kind, `x0 y0 x1 y1` of the centre line, text.
fn spans(transcript: &str) -> Vec<SpatialSpan> {
    let read = |line: &str| {
        let fields: Vec<&str> = line.split('\t').collect();
        let at = |i: usize| fields[i].parse::<f32>().unwrap();
        let bbox = BoundingBox::from_coords_clamped(
            at(1) / PAGE,
            (at(2) - TEXT_HEIGHT / 2.0) / PAGE,
            at(3) / PAGE,
            (at(4) + TEXT_HEIGHT / 2.0) / PAGE,
        );
        SpatialSpan::with_clamped_confidence(fields[5], bbox, 0, 0.95)
    };
    let lines = transcript.lines().filter(|line| !line.starts_with('#'));
    lines.map(read).collect()
}

#[rstest]
#[case::german(
    include_str!("../../../../tests/fixtures/ocr/receipt.tsv"),
    &[90_000, 50_000, 220_000, 185_000],
    545_000,
    // "Bar | Tisch 7/01" stands directly above the first item and could be a part of it.
    &[UnparsedReason::NoAmount]
)]
#[case::digital_invoice(
    include_str!("../../../../tests/fixtures/ocr/invoice_example.tsv"),
    &[1_000_000, 300_000, 150_000],
    1_540_600,
    &[]
)]
#[case::spanish(
    include_str!("../../../../tests/fixtures/ocr/recibo-sintetico.tsv"),
    &[550_000, 899_000, 540_000, 1_245_000, 1_314_000, 762_000],
    6_159_600,
    &[]
)]
fn reads_the_transcript_of_a_picture(
    #[case] transcript: &str,
    #[case] amounts: &[i64],
    #[case] total: i64,
    #[case] unparsed: &[UnparsedReason],
) {
    let receipt = parse_receipt(&spans(transcript));
    let read = receipt.items.iter().map(|item| item.amount.value());
    assert_eq!(read.collect::<Vec<_>>(), amounts);
    assert!(receipt.items.iter().all(|item| item.quantity.is_some()));
    assert_eq!(
        receipt.total.as_ref().map(|t| t.amount.value()),
        Some(total)
    );
    assert_eq!(receipt.reconcile(), Reconciliation::Balanced);
    assert_eq!(reasons(&receipt), unparsed);
}

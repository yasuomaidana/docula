#![cfg(feature = "line-items")]
//! Receipts laid out as cells on rows, as an OCR engine returns them.

mod leftovers;
mod money;
mod receipts;
mod rows;
mod sums;
mod transcripts;
mod two_sizes;

use docula_core::{BoundingBox, SpatialSpan};
use docula_domains::line_items::{ParsedReceipt, Reconciliation, UnparsedReason, parse_receipt};

/// One span per `|`-separated cell; every line is a row, and the cells spread over the width.
pub fn spans(receipt: &str) -> Vec<SpatialSpan> {
    let lines: Vec<&str> = receipt
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let height = 1.0 / lines.len() as f32;
    let mut spans = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        let width = 1.0 / cells.len() as f32;
        for (column, cell) in cells.iter().enumerate() {
            let (x, y) = (column as f32 * width, row as f32 * height);
            let bbox = BoundingBox::from_coords_clamped(x, y, x + width * 0.9, y + height * 0.8);
            spans.push(SpatialSpan::with_clamped_confidence(*cell, bbox, 0, 0.95));
        }
    }
    spans
}

pub fn parse(receipt: &str) -> ParsedReceipt {
    parse_receipt(&spans(receipt))
}

/// `(description, quantity, unit price, amount)` in ten-thousandths, `-1` where the row shows none.
pub fn items(receipt: &ParsedReceipt) -> Vec<(&str, i64, i64, i64)> {
    let raw = |value: Option<docula_domains::Money>| value.map_or(-1, |v| v.value());
    receipt
        .items
        .iter()
        .map(|i| {
            (
                i.description.as_str(),
                raw(i.quantity),
                raw(i.unit_price),
                i.amount.value(),
            )
        })
        .collect()
}

pub fn reasons(receipt: &ParsedReceipt) -> Vec<UnparsedReason> {
    receipt.unparsed.iter().map(|row| row.reason).collect()
}

/// True when nothing would make a person look at the receipt.
pub fn is_silent(receipt: &ParsedReceipt) -> bool {
    receipt.reconcile() == Reconciliation::Balanced && !receipt.needs_review(0.85)
}

/// Asserts that no item is read and that a row is unparsed for `reason`.
pub fn assert_withheld(receipt: &ParsedReceipt, reason: UnparsedReason) {
    assert_eq!(items(receipt), []);
    assert!(reasons(receipt).contains(&reason), "{receipt:?}");
}

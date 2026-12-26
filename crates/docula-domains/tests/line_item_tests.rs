#![cfg(feature = "line-items")]
//! Receipts laid out as cells on rows, as an OCR engine returns them.

use docula_core::{BoundingBox, SpatialSpan};
use docula_domains::line_items::{ParsedReceipt, Reconciliation, UnparsedReason, parse_receipt};
use rstest::rstest;

/// One span per `|`-separated cell; every line is a row, and the cells spread over the width.
fn spans(receipt: &str) -> Vec<SpatialSpan> {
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

fn parse(receipt: &str) -> ParsedReceipt {
    parse_receipt(&spans(receipt))
}

/// `(description, quantity, unit price, amount)` in ten-thousandths, `-1` where the row shows none.
fn items(receipt: &ParsedReceipt) -> Vec<(&str, i64, i64, i64)> {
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

fn reasons(receipt: &ParsedReceipt) -> Vec<UnparsedReason> {
    receipt.unparsed.iter().map(|row| row.reason).collect()
}

const MEXICAN: &str = "
    ABARROTES LA ESPAÑOLA
    RFC: XAXX010101000
    Folio: A-004512 | Caja: 03
    Fecha: 14/03/2026 | Hora: 18:42
    CANT DESCRIPCIÓN | P.UNIT | IMPORTE
    2 Leche entera 1 L | 27.50 | 55.00
    1 Piñón tostado 200 g | 89.90 | 89.90
    0.535 Jamón kg | 180.00 | 96.30
    SUBTOTAL | 241.20
    IVA 16% | 38.59
    TOTAL | $279.79
    EFECTIVO | $300.00
    CAMBIO | $20.21
    ¡Gracias por su compra!";

#[test]
fn reads_a_mexican_receipt() {
    let receipt = parse(MEXICAN);
    assert_eq!(
        items(&receipt),
        [
            ("Leche entera 1 L", 20_000, 275_000, 550_000),
            ("Piñón tostado 200 g", 10_000, 899_000, 899_000),
            ("Jamón kg", 5_350, 1_800_000, 963_000),
        ]
    );
    assert_eq!(receipt.subtotal.as_ref().unwrap().amount.value(), 2_412_000);
    assert_eq!(receipt.taxes[0].amount.value(), 385_900);
    assert_eq!(receipt.total.as_ref().unwrap().amount.value(), 2_797_900);
    assert_eq!(receipt.folio.as_ref().unwrap().value, "A-004512");
    assert_eq!(receipt.date.as_ref().unwrap().value, "14/03/2026");
    assert_eq!(receipt.payments.len(), 2);
    assert_eq!(receipt.unparsed, []);
    assert_eq!(receipt.reconcile(), Reconciliation::Balanced);
    assert!(!receipt.needs_review(0.85));
    assert!(receipt.needs_review(0.99), "the spans have confidence 0.95");
}

/// The printed layouts of the photographed fixtures.
#[rstest]
#[case::count_joined_to_the_name("2xLatte Macchiato | à 4.50 CHF | 9.00", ("Latte Macchiato", 20_000, 45_000, 90_000))]
#[case::spaced_times("3 x Pan | 5.00 | 15.00 A", ("Pan", 30_000, 50_000, 150_000))]
#[case::no_quantity("Sm Cheese Pizza | $9.98", ("Sm Cheese Pizza", -1, -1, 99_800))]
#[case::unit_equals_amount("Pan | 5.00 | 5.00", ("Pan", -1, 50_000, 50_000))]
#[case::size_in_the_name("Chaudfontaine Still 0,75 | 7,00", ("Chaudfontaine Still 0,75", -1, -1, 70_000))]
#[case::quantity_column("3 | Labor 3hrs | 5.00 | 15.00", ("Labor 3hrs", 30_000, 50_000, 150_000))]
#[case::discount("Descuento socio | -10.00", ("Descuento socio", -1, -1, -100_000))]
fn reads_item_layouts(#[case] row: &str, #[case] expected: (&str, i64, i64, i64)) {
    let receipt = parse(row);
    assert_eq!(items(&receipt), [expected]);
    assert_eq!(receipt.unparsed, []);
}

#[rstest]
#[case::price_not_read("Pan | 5.00 \n Leche entera \n Queso | 7.00", UnparsedReason::NoAmount)]
#[case::damaged_digit("Pan | 5.00 \n Leche | 6,0I \n Queso | 7.00", UnparsedReason::NoAmount)]
#[case::last_price_not_read(
    "Pan | 5.00 \n Leche | 6,0I \n TOTAL | 11.00",
    UnparsedReason::NoAmount
)]
#[case::tax_not_read("Pan | 5.00 \n TOTAL | 5.00 \n IVA 16%", UnparsedReason::NoAmount)]
#[case::no_name("| 5.00", UnparsedReason::NoDescription)]
#[case::four_columns("2 Pan | 5.00 | 1.00 | 9.00", UnparsedReason::TooManyAmounts)]
#[case::wrong_product("2 Pan | 5.00 | 11.00", UnparsedReason::AmountsDisagree)]
#[case::unknown_columns("Pan | 5.00 | 11.00", UnparsedReason::AmountsDisagree)]
#[case::damaged_total("Pan | 5.00 \n taal incl. BTW: | 5.00", UnparsedReason::UnclearLabel)]
#[case::after_the_total(
    "Pan | 5.00 \n TOTAL | 5.00 \n Puntos | 1.25",
    UnparsedReason::UnknownLabel
)]
#[case::two_totals(
    "Pan | 5.00 \n TOTAL | 5.00 \n TOTAL | 6.00",
    UnparsedReason::Contradiction
)]
#[case::total_not_read("Pan | 5.00 \n TOTAL", UnparsedReason::NoAmount)]
fn returns_what_it_does_not_understand(#[case] text: &str, #[case] reason: UnparsedReason) {
    let receipt = parse(text);
    assert_eq!(reasons(&receipt), [reason]);
    assert!(receipt.needs_review(0.0));
}

/// Prices one row too low: every name has the price of the row above it, and the sum still fits.
const SLIPPED: &str = "
    Fries |
    Croque Madam | 7.50
    Burrito | 12.50
     | 14.00
    TOTAL | 34.00";

#[test]
fn a_price_without_a_name_puts_the_other_items_in_doubt() {
    let receipt = parse(SLIPPED);
    assert_eq!(receipt.items, []);
    let slipped = [
        UnparsedReason::NoDescription,
        UnparsedReason::RowsSlipped,
        UnparsedReason::RowsSlipped,
    ];
    assert_eq!(reasons(&receipt), slipped);
}

#[test]
fn items_that_multiply_out_survive_a_lost_name() {
    let receipt = parse("3 Pan | 5.00 | 15.00 \n | 4.00 \n 2 Queso | 7.00 | 14.00");
    assert_eq!(receipt.items.len(), 2);
    assert_eq!(reasons(&receipt), [UnparsedReason::NoDescription]);
}

#[test]
fn a_rule_between_items_and_total_is_not_a_lost_item() {
    let receipt = parse("Pan | 5.00 \n ------ \n TOTAL | 5.00 \n Gracias");
    assert_eq!(receipt.unparsed, []);
    assert_eq!(receipt.other.len(), 2);
}

#[test]
fn an_ambiguous_number_is_not_read() {
    assert_eq!(items(&parse("Cable | 1,234")), []);
    let receipt = parse("Cable | 1,234 \n Pan | 5,00");
    assert_eq!(items(&receipt)[0], ("Cable", -1, -1, 12_340));
}

#[rstest]
#[case::taxes_included(
    "Pan | 5.00 \n TOTAL | 5.00 \n IVA 16% | 0.69",
    Reconciliation::Balanced
)]
#[case::no_total("Pan | 5.00", Reconciliation::Incomplete)]
#[case::no_items("TOTAL | 5.00", Reconciliation::Incomplete)]
fn reconciles(#[case] text: &str, #[case] expected: Reconciliation) {
    assert_eq!(parse(text).reconcile(), expected);
}

#[test]
fn one_cent_is_already_unbalanced() {
    let receipt = parse("Pan | 5.00 \n Queso | 7.00 \n TOTAL | 12.01");
    let Reconciliation::Unbalanced { items } = receipt.reconcile() else {
        panic!("{:?}", receipt.reconcile());
    };
    assert_eq!(items.value(), 120_000);
    assert!(receipt.needs_review(0.0));
}

#[test]
fn every_span_ends_up_in_exactly_one_row() {
    let text = format!(
        "{MEXICAN}\n TOTAL | 1.00 \n TOTAL | $279.79 \n Pan | 1.00 | 2.00 | 3.00 | 4.00 \n Bar"
    );
    let given = spans(&text);
    let receipt = parse_receipt(&given);
    let stated = receipt
        .subtotal
        .iter()
        .chain(&receipt.taxes)
        .chain(&receipt.total);
    let mut seen: Vec<usize> = stated
        .chain(&receipt.payments)
        .map(|s| &s.printed)
        .chain(receipt.items.iter().map(|i| &i.printed))
        .chain(receipt.unparsed.iter().map(|u| &u.printed))
        .chain(&receipt.other)
        .flat_map(|printed| printed.spans.iter().copied())
        .collect();
    seen.sort_unstable();
    assert_eq!(seen, (0..given.len()).collect::<Vec<_>>());
}

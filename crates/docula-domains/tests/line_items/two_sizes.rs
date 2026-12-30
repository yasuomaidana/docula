//! Receipts with small, raised cents, and with sideways text at the edge.

#[path = "../../../docula-core/tests/common/print.rs"]
mod print;

use super::{is_silent, items};
use docula_core::{Doubt, SpatialSpan};
use docula_domains::line_items::{ParsedReceipt, UnparsedReason, parse_receipt};
use print::{SIZE, parts, right, sideways, text};
use rstest::rstest;

const PRICES: [(&str, &str, &str); 4] = [
    ("Coffee", "3", "50"),
    ("Bread", "12", "25"),
    ("Butter", "4", "99"),
    ("Total", "20", "74"),
];

/// Each cents part is raised, and `currency` stands before each amount.
fn raised(currency: &str) -> Vec<SpatialSpan> {
    let rows = PRICES.into_iter().zip([100.0, 130.0, 160.0, 190.0]);
    rows.flat_map(|((name, whole, cents), y)| {
        let whole = format!("{currency}{whole}");
        let price = parts(300.0, y, &[(&whole, 1.0, 0.0), (cents, 0.55, 0.32)]);
        [vec![text(name, 50.0, y, SIZE)], price].concat()
    })
    .collect()
}

fn amounts(receipt: &ParsedReceipt) -> Vec<i64> {
    receipt
        .items
        .iter()
        .map(|item| item.amount.value())
        .collect()
}

#[test]
fn raised_cents_beside_a_currency_are_read() {
    let receipt = parse_receipt(&raised("$"));
    assert_eq!(amounts(&receipt), [35_000, 122_500, 49_900]);
    assert_eq!(
        receipt.total.as_ref().map(|t| t.amount.value()),
        Some(207_400)
    );
    assert!(is_silent(&receipt), "{receipt:?}");
    // Every span given is named, also the parts.
    assert_eq!(receipt.items[1].printed.spans, [3, 4, 5]);
    assert_eq!(receipt.items[1].printed.text, "Bread $12.25");
}

/// Every word is placed by itself, and the price is a little smaller than the quantity one blank before it.
#[test]
fn a_quantity_beside_a_smaller_price_is_no_part_of_it() {
    let rows = [
        ("Milk", "2", "12.50"),
        ("Bread", "3", "4.10"),
        ("Butter", "1", "7.80"),
    ];
    let row = |((name, quantity, price), y): ((&str, &str, &str), f32)| {
        let words = [(quantity, 1.0, 0.0), ("_", 0.23, 0.0), (price, 0.83, 0.0)];
        [vec![text(name, 50.0, y, SIZE)], parts(300.0, y, &words)].concat()
    };
    let spans: Vec<_> = rows
        .into_iter()
        .zip([100.0, 130.0, 160.0])
        .flat_map(row)
        .collect();
    let receipt = parse_receipt(&spans);
    assert_eq!(items(&receipt), []);
    assert_eq!(receipt.unparsed[0].printed.text, "Milk 2 12.50");
}

#[test]
fn raised_digits_without_a_currency_go_to_a_person() {
    let receipt = parse_receipt(&raised(""));
    assert_eq!(items(&receipt), []);
    assert!(receipt.total.is_none());
    assert!(receipt.needs_review(0.0));
    assert!(
        receipt
            .unparsed
            .iter()
            .all(|row| row.printed.confidence < 0.1)
    );
    let causes = receipt.unparsed.iter().map(|row| row.printed.doubt);
    assert!(
        causes
            .into_iter()
            .all(|cause| cause == Some(Doubt::SplitAmount))
    );
}

/// The cause that the engine gives stays with the row, whether the row is an item or not and whether the sums agree or not.
#[rstest]
#[case::whole_amount("890", "28.90", UnparsedReason::UnclearAmount)]
#[case::name_that_ends_in_a_number("Refresco 600", "30.00", UnparsedReason::UnclearAmount)]
#[case::second_total("Total", "28.90", UnparsedReason::Contradiction)]
fn the_cause_of_a_doubt_stays_with_its_row(
    #[case] doubtful: &str,
    #[case] total: &str,
    #[case] reason: UnparsedReason,
) {
    let row = |name: &str, price: &str, y: f32| [text(name, 50.0, y, SIZE), right(price, 330.0, y)];
    let mut second = match doubtful {
        "890" => row("Yogur", "890", 130.0),
        name => row(name, "18.00", 130.0),
    };
    if doubtful == "Total" {
        second = row("Total", "19.00", 190.0);
    }
    second[1].distrust(Doubt::CentsElsewhere);
    let spans = [
        row("Pan", "20.00", 100.0),
        row("Total", total, 160.0),
        second,
    ]
    .concat();
    let receipt = parse_receipt(&spans);
    let found = receipt
        .unparsed
        .iter()
        .find(|row| row.printed.doubt.is_some());
    let found = found.unwrap_or_else(|| panic!("{receipt:?}"));
    assert_eq!(
        (found.reason, found.printed.doubt),
        (reason, Some(Doubt::CentsElsewhere))
    );
}

/// A name with its price on the line below it.
#[rstest]
#[case::name(0)]
#[case::price(1)]
fn the_cause_stays_when_two_lines_are_joined(#[case] doubtful: usize) {
    let mut spans = vec![
        text("Coca Cola", 50.0, 100.0, SIZE),
        text("2 x 15.50", 50.0, 130.0, SIZE),
        right("31.00", 330.0, 130.0),
    ];
    spans[doubtful].distrust(Doubt::SmallCents);
    let receipt = parse_receipt(&spans);
    assert_eq!(receipt.items[0].printed.text, "Coca Cola 2 x 15.50 31.00");
    assert_eq!(receipt.items[0].printed.doubt, Some(Doubt::SmallCents));
}

/// A score that is no number between 0 and 1 says nothing, in a row as in a span of its own.
#[rstest]
#[case::nan(f32::NAN)]
#[case::per_cent(97.0)]
#[case::negative(-1.0)]
fn a_score_that_is_none_gives_no_confidence(
    #[case] score: f32,
    #[values(false, true)] is_alone: bool,
) {
    let mut spans = if is_alone {
        vec![text("Pan 20.00", 50.0, 100.0, SIZE)]
    } else {
        vec![text("Pan", 50.0, 100.0, SIZE), right("20.00", 330.0, 100.0)]
    };
    spans.last_mut().expect("a span").confidence = score;
    let receipt = parse_receipt(&spans);
    let printed = &receipt.items[0].printed;
    assert_eq!(
        (printed.confidence, printed.doubt),
        (0.0, Some(Doubt::NoConfidence))
    );
}

/// The receipt in one size, with a sideways text beside it.
fn with_sideways(note: &str, x: f32) -> ParsedReceipt {
    let rows = PRICES.into_iter().zip([100.0, 130.0, 160.0, 190.0]);
    let mut spans: Vec<SpatialSpan> = rows
        .flat_map(|((name, whole, cents), y)| {
            [
                text(name, 50.0, y, SIZE),
                right(&format!("{whole}.{cents}"), 330.0, y),
            ]
        })
        .collect();
    spans.push(sideways(note, x, 85.0));
    parse_receipt(&spans)
}

#[rstest]
#[case::word_on_the_right("ORIGINAL", 380.0, true)]
#[case::word_on_the_left("ORIGINAL", 20.0, true)]
#[case::amount_on_the_right("Original 77.10", 380.0, false)]
#[case::amount_on_the_left("77.10", 20.0, false)]
fn sideways_text_is_in_no_row(#[case] note: &str, #[case] x: f32, #[case] silent: bool) {
    let receipt = with_sideways(note, x);
    let names: Vec<_> = receipt
        .items
        .iter()
        .map(|item| item.description.as_str())
        .collect();
    assert_eq!(names, ["Coffee", "Bread", "Butter"]);
    assert_eq!(amounts(&receipt), [35_000, 122_500, 49_900]);
    assert_eq!(is_silent(&receipt), silent, "{receipt:?}");
    let of_note = |spans: &[usize]| spans == [8];
    let rows = receipt
        .other
        .iter()
        .chain(receipt.unparsed.iter().map(|row| &row.printed));
    let of_notes: Vec<_> = rows.filter(|row| of_note(&row.spans)).collect();
    let cause = (!silent).then_some(Doubt::Sideways);
    assert_eq!(
        of_notes.iter().map(|row| row.doubt).collect::<Vec<_>>(),
        [cause]
    );
}

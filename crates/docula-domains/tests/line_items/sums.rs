//! Labels of summary rows, and when the sums may be called balanced.

use crate::{is_silent, items, parse, reasons};
use docula_domains::line_items::{Reconciliation, UnparsedReason, parse_receipt};
use rstest::rstest;

#[rstest]
#[case::second_receipt("Pan | 5.00 \n TOTAL | 5.00 \n Queso | 7.00 \n TOTAL | 12.00")]
#[case::two_totals("Pan | 5.00 \n TOTAL | 5.00 \n TOTAL | 6.00")]
#[case::unknown_amount("Pan | 5.00 \n TOTAL | 5.00 \n Puntos | 1.25")]
#[case::unclear_label("Pan | 5.00 \n TOTAL | 5.00 \n taal incl. BTW: | 5.00")]
#[case::unclear_amount("Pan | 5.00 \n TOTAL | 5.00 \n TOTAL | 1 005.00")]
#[case::refund("Pan | -5.00 \n TOTAL | -5.00")]
fn sums_with_another_amount_in_doubt_are_incomplete(#[case] text: &str) {
    assert_eq!(parse(text).reconcile(), Reconciliation::Incomplete);
}

#[rstest]
#[case::total_tax("Pan | 100.00 \n TOTAL IVA | 16.00 \n TOTAL | 116.00")]
#[case::subtotal_tax("Pan | 100.00 \n SUBTOTAL IVA | 16.00 \n TOTAL | 116.00")]
fn the_total_of_the_taxes_is_not_the_total(#[case] text: &str) {
    let receipt = parse(text);
    assert_eq!(receipt.total.as_ref().unwrap().amount.value(), 1_160_000);
    assert_eq!(receipt.subtotal, None);
    assert_eq!(reasons(&receipt), [UnparsedReason::UnclearLabel]);
}

/// A tax whose label was damaged must not become a purchase.
#[rstest]
#[case::rate("Pan | 100.00 \n 1WA 16% | 16.00 \n TOTAL | 116.00")]
#[case::zero_for_a_letter("Pan | 100.00 \n IMPUEST0 | 16.00 \n TOTAL | 116.00")]
#[case::l_for_i("Pan | 100.00 \n lVA | 16.00 \n TOTAL | 116.00")]
fn a_damaged_tax_is_no_item(#[case] text: &str) {
    let receipt = parse(text);
    assert_eq!(items(&receipt), [("Pan", -1, -1, 1_000_000)]);
    assert_eq!(reasons(&receipt), [UnparsedReason::UnclearLabel]);
}

#[rstest]
#[case::added("Pan | 100.00 \n SUBTOTAL | 100.00 \n IVA 16% | 16.00 \n TOTAL | 116.00")]
#[case::added_without_subtotal("Pan | 100.00 \n IVA | 16.00 \n TOTAL | 116.00")]
#[case::zero("Pan | 100.00 \n IVA | 0.00 \n TOTAL | 100.00")]
#[case::included_at_the_printed_rate("Pan | 100.00 \n TOTAL | 100.00 \n IVA 16% | 13.79")]
#[case::included_in_a_part(
    "Leche | 50.00 \n Jabón | 116.00 \n TOTAL | 166.00 \n IVA 16% | 100.00 | 16.00"
)]
#[case::two_rates(
    "Leche | 50.00 \n Jabón | 116.00 \n TOTAL | 166.00 \n IVA 0% | 50.00 | 0.00 \n IVA 16% | 100.00 | 16.00"
)]
#[case::rate_apart("Pan | 100.00 \n TOTAL | 100.00 \n IVA 16.00 % | 13.79")]
#[case::included_beside_a_net_subtotal(
    "Pan | 116.00 \n SUBTOTAL | 100.00 \n IVA | 16.00 \n TOTAL | 116.00"
)]
fn a_tax_that_fits_balances(#[case] text: &str) {
    let receipt = parse(text);
    assert!(is_silent(&receipt), "{receipt:?}");
}

#[rstest]
#[case::base_larger_than_the_total("Pan | 100.00 \n TOTAL | 100.00 \n IVA 16% | 100.00 | 16.00")]
#[case::bases_larger_than_the_total(
    "Pan | 100.00 \n TOTAL | 100.00 \n IVA 16% | 50.00 | 8.00 \n IVA 8% | 50.00 | 4.00"
)]
#[case::part_without_base("Leche | 50.00 \n Jabón | 116.00 \n TOTAL | 166.00 \n IVA 16% | 16.00")]
#[case::neither_reading("Pan | 100.00 \n SUBTOTAL | 100.00 \n IVA | 16.00 \n TOTAL | 100.00")]
#[case::rate_does_not_fit("Pan | 100.00 \n IVA 16% | 16.00 \n TOTAL | 100.00")]
#[case::rate_of_the_wrong_base("Pan | 100.00 \n IVA 16% | 12.12 \n TOTAL | 100.00")]
#[case::nothing_proves_it_is_included("Pan | 100.00 \n TOTAL | 100.00 \n IVA | 13.79")]
fn a_tax_that_fits_nothing_is_not_proven(#[case] text: &str) {
    let receipt = parse(text);
    assert_eq!(receipt.reconcile(), Reconciliation::TaxNotProven);
    assert!(receipt.needs_review(0.0));
}

#[rstest]
#[case::subtotal("Pan | 100.00 \n SUBTOTAL | 90.00 \n TOTAL | 100.00")]
#[case::subtotal_and_tax("Pan | 100.00 \n SUBTOTAL | 90.00 \n IVA | 16.00 \n TOTAL | 100.00")]
#[case::total("Pan | 100.00 \n IVA | 16.00 \n TOTAL | 110.00")]
fn sums_that_differ_are_unbalanced(#[case] text: &str) {
    assert!(matches!(
        parse(text).reconcile(),
        Reconciliation::Unbalanced { .. }
    ));
}

#[test]
fn an_uncertain_payment_is_reviewed() {
    let mut given = crate::spans("Pan | 5.00 \n TOTAL | 5.00 \n Efectivo | 10.00");
    given.last_mut().unwrap().confidence = 0.3;
    assert!(parse_receipt(&given).needs_review(0.85));
}

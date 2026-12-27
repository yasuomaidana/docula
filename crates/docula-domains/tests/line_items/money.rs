//! Reading one printed amount: nothing that may belong to it is dropped without a word.

use crate::{is_silent, items, parse, reasons};
use docula_domains::line_items::UnparsedReason;
use rstest::rstest;

/// An item and a total printed the same way, so that the same wrong reading of both would balance.
#[rstest]
#[case::space_as_thousands_mark("Laptop | $ 1 234.50 \n TOTAL | $ 1 234.50")]
#[case::space_and_decimal_comma("Laptop | 1 234,50 \n TOTAL | 1 234,50")]
#[case::sign_joined_to_the_first_group("Laptop | $1 234.50 \n TOTAL | $1 234.50")]
#[case::groups_in_two_columns("Laptop | 1 | 234.50 \n TOTAL | 1 | 234.50")]
#[case::three_groups("Casa | 1 234 500.00 \n TOTAL | 1 234 500.00")]
#[case::damaged_group("Laptop | $ l 234.50 \n TOTAL | $ 1 234.50")]
#[case::code_before_the_groups("Laptop | MXN 1 234.50 \n TOTAL | MXN 1 234.50")]
#[case::colon_between("Laptop | 1 : 234.50 \n TOTAL | 1 : 234.50")]
#[case::star_between("Laptop | 1 * 234.50 \n TOTAL | 1 * 234.50")]
#[case::code_between("Laptop | 1 MXN 234.50 \n TOTAL | 1 MXN 234.50")]
#[case::every_amount_of_the_row("1 Laptop | 1 234.50 | 1 234.50 \n TOTAL | 1 234.50")]
fn a_part_left_before_an_amount_makes_the_row_unclear(#[case] text: &str) {
    let receipt = parse(text);
    assert_eq!(items(&receipt), []);
    assert!(receipt.total.is_none());
    assert_eq!(reasons(&receipt), [UnparsedReason::UnclearAmount; 2]);
}

/// A "1" read as a letter, in the item and lost in the total.
#[rstest]
#[case("Laptop | l 234.50")]
#[case("Laptop I | 234.50")]
fn a_lone_letter_may_be_a_damaged_group(#[case] row: &str) {
    let receipt = parse(&format!("{row} \n TOTAL | 234.50"));
    assert_eq!(reasons(&receipt), [UnparsedReason::UnclearAmount]);
}

/// A space read anywhere inside an amount, the same way in the item and in the total.
#[rstest]
fn no_split_of_an_amount_gives_another_one(
    #[values(
        "1,234.50",
        "1.234,50",
        "12.50",
        "7,50",
        "$1,234.50",
        "1234.50",
        "-123.45"
    )]
    printed: &str,
    #[values(" ", " | ")] gap: &str,
) {
    for at in 1..printed.len() {
        let (left, right) = printed.split_at(at);
        let receipt = parse(&format!(
            "Laptop | {left}{gap}{right} \n TOTAL | {left}{gap}{right}"
        ));
        let whole = parse(&format!("Laptop | {printed} \n TOTAL | {printed}"));
        let is_right = items(&receipt) == items(&whole);
        assert!(
            is_right || !is_silent(&receipt),
            "{left}{gap}{right}: {receipt:?}"
        );
    }
}

#[test]
fn a_quantity_is_not_joined_to_a_price() {
    let receipt = parse("Pan | 2 150.00 \n TOTAL | 150.00");
    assert_eq!(items(&receipt), []);
    assert_eq!(reasons(&receipt), [UnparsedReason::UnclearAmount]);
}

#[rstest]
#[case::space("Descuento | - 5.00")]
#[case::own_column("Descuento | - | 5.00")]
#[case::before_the_sign("Descuento | - $ 5.00")]
#[case::joined_to_the_sign("Descuento | -$ 5.00")]
#[case::dash("Descuento | – 5.00")]
#[case::joined_to_the_name("Descuento- | 5.00")]
fn a_detached_minus_is_not_dropped(#[case] row: &str) {
    let receipt = parse(&format!("Pan | 20.00 \n {row} \n TOTAL | 25.00"));
    assert_eq!(items(&receipt), [("Pan", -1, -1, 200_000)]);
    assert_eq!(reasons(&receipt), [UnparsedReason::UnclearAmount]);
}

#[rstest]
#[case::leader_dots("Pan ..... | 5.00")]
#[case::currency_apart("Pan | $ 5.00")]
#[case::code_apart("Pan | 5.00 MXN")]
fn harmless_marks_beside_an_amount_do_not_matter(#[case] row: &str) {
    let receipt = parse(&format!("{row} \n TOTAL | 5.00"));
    assert_eq!(receipt.items[0].amount.value(), 50_000);
    assert!(is_silent(&receipt));
}

#[rstest]
#[case::total("Pan | 5.00 \n TOTAL | 34.00 | 5.00")]
#[case::subtotal("Pan | 5.00 \n SUBTOTAL | 5.00 | 5.00 \n TOTAL | 5.00")]
#[case::tax("Pan | 5.00 \n TOTAL | 5.00 \n IVA | 5.00 | 0.69")]
#[case::tax_that_misses_its_rate("Pan | 5.00 \n TOTAL | 5.00 \n IVA 16% | 5.00 | 0.96")]
#[case::payment("Pan | 5.00 \n TOTAL | 5.00 \n Efectivo | 10.00 | 5.00")]
#[case::two_labels("Pan | 5.00 \n TOTAL | 5.00 \n Efectivo 10.00 Cambio 5.00")]
fn a_summary_row_with_several_amounts_is_not_read(#[case] text: &str) {
    let receipt = parse(text);
    assert_eq!(reasons(&receipt), [UnparsedReason::TooManyAmounts]);
    assert!(!is_silent(&receipt));
}

/// `Incl. 7.6% MwSt 54.50 CHF: 3.85`: the rate shows which amount is the tax.
#[rstest]
#[case::included(
    "Pan | 54.50 \n TOTAL | 54.50 \n Incl. 7.6% MwSt | 54.50 CHF: | 3.85",
    38_500
)]
#[case::added("Pan | 100.00 \n IVA 16% | 100.00 | 16.00 \n TOTAL | 116.00", 160_000)]
fn a_tax_row_may_state_its_base(#[case] text: &str, #[case] tax: i64) {
    let receipt = parse(text);
    assert_eq!(receipt.taxes[0].amount.value(), tax);
    assert!(is_silent(&receipt), "{receipt:?}");
}

#[rstest]
#[case::printed_up("0.350 Jamón | 89.90 | 31.47", true)]
#[case::printed_down("0.350 Jamón | 89.90 | 31.46", true)]
#[case::a_cent_off("0.350 Jamón | 89.90 | 31.48", false)]
#[case::whole_pieces_a_cent_off("3 Pan | 5.00 | 15.01", false)]
fn a_product_may_be_rounded_by_half_a_cent(#[case] row: &str, #[case] read: bool) {
    let receipt = parse(row);
    assert_eq!(receipt.items.len(), usize::from(read));
    assert_eq!(receipt.unparsed.is_empty(), read);
}

/// The picture ends at the last digit, in the item and in the total alike.
#[test]
fn an_amount_without_all_its_cents_is_unclear() {
    let receipt = parse("Laptop | 1,234.5 \n TOTAL | 1,234.5");
    assert_eq!(reasons(&receipt), [UnparsedReason::UnclearAmount; 2]);
}

/// A thousand read as a bit more than one, in the item and in the total alike.
#[rstest]
#[case::a_size("Still 0,75 \n Cable | 1,234 \n TOTAL | 1,234")]
#[case::a_size_above_one("Agua 1,50 \n Cable | 1,234 \n TOTAL | 1,234")]
#[case::a_date("Fecha 30.07 \n Cable | 1.234 \n TOTAL | 1.234")]
#[case::another_price("Pan | 5,00 \n Cable | 1,234 \n TOTAL | 6,234")]
fn an_amount_has_no_thousandths(#[case] text: &str) {
    let receipt = parse(text);
    assert!(receipt.total.is_none());
    assert!(items(&receipt).iter().all(|item| item.3 != 12_340));
    assert!(!is_silent(&receipt));
}

#[rstest]
#[case::times("Pan 2 x 5.00")]
#[case::at("Pan @ 5.00")]
fn a_unit_price_alone_is_not_the_amount(#[case] row: &str) {
    let receipt = parse(&format!("{row} \n TOTAL | 5.00"));
    assert_eq!(reasons(&receipt), [UnparsedReason::UnclearAmount]);
}

#[rstest]
#[case::card_with_its_number("DEBIT CARD ****9087 | 16.40")]
#[case::one_word("DEBIT | 16.40")]
fn a_debit_card_is_a_payment(#[case] row: &str) {
    let receipt = parse(&format!("Pan | 16.40 \n TOTAL | 16.40 \n {row}"));
    let paid = receipt
        .payments
        .iter()
        .map(|payment| payment.amount.value());
    assert_eq!(paid.collect::<Vec<_>>(), [164_000]);
    assert!(is_silent(&receipt), "{receipt:?}");
}

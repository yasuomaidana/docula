//! Which name, quantity and price belong together.

use crate::{assert_withheld, is_silent, items, parse, reasons, spans};
use docula_domains::line_items::{UnparsedReason, parse_receipt};
use rstest::rstest;

/// A price without a name: what the other rows need to be believed.
#[rstest]
#[case::one_piece_confirms_nothing(
    "1 Fries | \n 1 Croque | 7.50 | 7.50 \n 1 Burrito | 12.50 | 12.50 \n | 14.00 | 14.00 \n TOTAL | 34.00"
)]
#[case::equal_quantities_fit_either_name(
    "2 Fries | \n 2 Croque | 7.50 | 15.00 \n 2 Burrito | 12.50 | 25.00 \n | 14.00 | 28.00 \n TOTAL | 68.00"
)]
#[case::nothing_costs_nothing(
    "2 Fries | \n 3 Croque | 0.00 | 0.00 \n | 14.00 | 28.00 \n TOTAL | 28.00"
)]
#[case::a_quantity_in_its_own_column(
    "2 | Fries | | \n 3 | Croque | 7.50 | 22.50 \n | | 14.00 | 14.00 \n TOTAL | 36.50"
)]
#[case::the_quantity_stands_with_the_price(
    "Coca Cola \n 2 x 15.50 | 31.00 \n Pan \n 3 x 5.00 | 15.00 \n | 4.00 \n TOTAL | 50.00"
)]
#[case::the_quantity_stands_behind_the_name(
    "Pan 2 x 5.00 | 10.00 \n Queso 3 x 5.00 | 15.00 \n | 4.00 \n TOTAL | 29.00"
)]
#[case::prices_one_row_up("DESCRIPCIÓN | 7.50 \n Fries | 12.50 \n Croque | 14.00 \n TOTAL | 34.00")]
#[case::names_below_their_prices(
    "2 x 15.50 | 31.00 \n Coca Cola \n 3 x 5.00 | 15.00 \n Pan \n TOTAL | 46.00"
)]
fn slipped_rows_are_withdrawn(#[case] text: &str) {
    assert_withheld(&parse(text), UnparsedReason::RowsSlipped);
}

/// Two articles side by side: the price of the first must not vanish into a name.
#[rstest]
#[case::cells("Pan | 10.00 | Leche | 20.00")]
#[case::one_cell("Pan 10.00 Leche | 20.00")]
fn a_price_inside_the_name_is_not_dropped(#[case] row: &str) {
    let receipt = parse(&format!("{row} \n TOTAL | 20.00"));
    assert_eq!(reasons(&receipt), [UnparsedReason::TooManyAmounts]);
}

#[rstest]
#[case::board("2X4 Madera | 50.00", "2X4 Madera")]
#[case::spaced_board("2 x 4 Madera | 50.00", "2 x 4 Madera")]
#[case::clothes_size("2XL Camiseta | 50.00", "2XL Camiseta")]
#[case::brand("7 Up | 15.00", "7 Up")]
#[case::pack("6 Huevos | 15.00", "6 Huevos")]
fn an_unconfirmed_number_stays_in_the_description(#[case] row: &str, #[case] name: &str) {
    let receipt = parse(row);
    assert_eq!(receipt.items[0].description, name);
    assert_eq!(receipt.items[0].quantity, None);
}

#[rstest]
#[case::times("3 x Pan | 15.00", ("Pan", 30_000, -1, 150_000))]
#[case::joined_times("3xPan | 15.00", ("Pan", 30_000, -1, 150_000))]
#[case::unit_price("3 Pan | 5.00 | 15.00", ("Pan", 30_000, 50_000, 150_000))]
#[case::boards("3 2X4 Madera | 5.00 | 15.00", ("2X4 Madera", 30_000, 50_000, 150_000))]
fn a_clear_quantity_is_read(#[case] row: &str, #[case] expected: (&str, i64, i64, i64)) {
    assert_eq!(items(&parse(row)), [expected]);
}

#[rstest]
#[case::boards("2X4 Madera | 50.00 | 100.00")]
#[case::clothes("2XL Camiseta | 50.00 | 100.00")]
fn a_size_is_no_quantity_even_when_it_multiplies(#[case] row: &str) {
    assert_eq!(reasons(&parse(row)), [UnparsedReason::AmountsDisagree]);
}

#[rstest]
#[case::size("Leche Alpura \n 1.5 L | 27.50 \n TOTAL | 27.50")]
#[case::joined_size("Leche Alpura \n 1.5L | 27.50 \n TOTAL | 27.50")]
#[case::weight("Jamón \n 0.5 kg | 100.00 | 50.00 \n TOTAL | 50.00")]
fn a_measure_is_not_a_name(#[case] text: &str) {
    let receipt = parse(text);
    assert_eq!(items(&receipt), []);
    assert!(!is_silent(&receipt));
}

#[rstest]
#[case::first_item("Pechuga de pollo \n sin hueso | 89.90 \n TOTAL | 89.90")]
#[case::below_a_heading(
    "DESCRIPCIÓN | IMPORTE \n Pechuga de pollo \n sin hueso | 89.90 \n TOTAL | 89.90"
)]
#[case::later_item("Pan | 5.00 \n Pechuga de pollo \n sin hueso | 89.90 \n TOTAL | 94.90")]
#[case::lost_price("Fries \n Croque | 7.50 \n TOTAL | 7.50")]
fn a_line_that_may_belong_to_an_item_is_shown(#[case] text: &str) {
    let receipt = parse(text);
    assert_eq!(reasons(&receipt), [UnparsedReason::NoAmount]);
    assert!(!is_silent(&receipt));
}

/// The first item starts with its own quantity, so the line above is not the start of its name.
#[rstest]
#[case::proven("Bar | Tisch 7/01 \n 2xLatte | 4.50 | 9.00 \n TOTAL | 9.00", true)]
#[case::one_piece("Bar | Tisch 7/01 \n 1xLatte | 9.00 | 9.00 \n TOTAL | 9.00", false)]
#[case::own_cell("Bar | Tisch 7/01 \n 2 | Latte | 4.50 | 9.00 \n TOTAL | 9.00", false)]
#[case::quantity_behind("Pechuga \n sin hueso 2 x 4.50 | 9.00 \n TOTAL | 9.00", false)]
#[case::sum_off("Fries \n 2 Latte | 4.50 | 9.00 \n TOTAL | 12.00", false)]
#[case::table("Mesa 5 \n 2xLatte | 4.50 | 9.00 \n TOTAL | 9.00", true)]
#[case::split_price("Fries | 7. 00 \n 2xLatte | 4.50 | 9.00 \n TOTAL | 9.00", false)]
#[case::whole_price("Fries 7 \n 2xLatte | 4.50 | 9.00 \n TOTAL | 9.00", false)]
#[case::whole_discount("Descuento | -5 \n 2xLatte | 4.50 | 9.00 \n TOTAL | 9.00", false)]
#[case::dash_for_point("Fries | 7-00 \n 2xLatte | 4.50 | 9.00 \n TOTAL | 9.00", false)]
#[case::unread_price("Fries | 7.O0 \n 2 Latte | 4.50 | 9.00 \n TOTAL | 9.00", false)]
fn a_quantity_clears_the_line_above_the_first_item(#[case] text: &str, #[case] cleared: bool) {
    let receipt = parse(text);
    assert_eq!(receipt.unparsed.is_empty(), cleared, "{receipt:?}");
    assert_eq!(is_silent(&receipt), cleared);
}

/// A date or a folio makes a line a header, but not the number beside it harmless.
#[rstest]
#[case::time("Menu 12:30")]
#[case::date("Fecha 14/03/2026 | Fries 7")]
#[case::folio("Folio 123 | Fries | 7. 00")]
fn an_unknown_number_in_a_header_is_shown(#[case] header: &str) {
    let receipt = parse(&format!("{header} \n Pan | 5.00 \n TOTAL | 5.00"));
    assert!(!is_silent(&receipt), "{receipt:?}");
}

#[rstest]
#[case::currency("EUR")]
#[case::heading("CANT DESCRIPCIÓN | P.UNIT | IMPORTE")]
#[case::english_heading("QTY | DESCRIPTION | UNIT PRICE | AMOUNT")]
#[case::date("Fecha: 14/03/2026 | Hora: 18:42")]
#[case::folio("Folio: A-004512")]
#[case::rule("Tienda \n ----------")]
fn a_header_above_the_first_item_is_no_lost_name(#[case] header: &str) {
    let receipt = parse(&format!("{header} \n Pan | 5.00 \n TOTAL | 5.00"));
    assert_eq!(receipt.unparsed, []);
    assert!(is_silent(&receipt));
}

#[test]
fn reads_items_printed_on_two_lines() {
    let text = "Coca Cola \n 2 x 15.50 | 31.00 \n Pan | 5.00 \n Jamón \n 0.350 x 89.90 | 31.47 \n TOTAL | 67.47";
    let given = spans(text);
    let receipt = parse_receipt(&given);
    assert_eq!(
        items(&receipt),
        [
            ("Coca Cola", 20_000, 155_000, 310_000),
            ("Pan", -1, -1, 50_000),
            ("Jamón", 3_500, 899_000, 314_700),
        ]
    );
    assert_eq!(receipt.items[0].printed.spans, [0, 1, 2]);
    assert!(is_silent(&receipt));
}

#[rstest]
#[case::one_piece("Coca Cola \n 1 x 15.50 | 15.50 \n TOTAL | 15.50")]
#[case::wrong_product("Coca Cola \n 2 x 15.50 | 30.00 \n TOTAL | 30.00")]
#[case::no_times_sign("Coca Cola \n 2 | 15.50 | 31.00 \n TOTAL | 31.00")]
#[case::unread_price_above("Coca Cola | 6,0I \n 2 x 15.50 | 31.00 \n TOTAL | 31.00")]
#[case::whole_price_above("Coca Cola | 6O \n 2 x 15.50 | 31.00 \n TOTAL | 31.00")]
#[case::split_price_above("Coca Cola 7. 00 \n 2 x 15.50 | 31.00 \n TOTAL | 31.00")]
#[case::price_with_letters_above("Coca Cola | 7 OO \n 2 x 15.50 | 31.00 \n TOTAL | 31.00")]
#[case::currency_above("Coca Cola | MXN \n 2 x 15.50 | 31.00 \n TOTAL | 31.00")]
#[case::heading_above("DESCRIPCIÓN | IMPORTE \n 2 x 15.50 | 31.00 \n TOTAL | 31.00")]
#[case::price_above("Coca Cola | 6.00 \n 2 x 15.50 | 31.00 \n TOTAL | 37.00")]
fn two_lines_are_not_joined_without_proof(#[case] text: &str) {
    let receipt = parse(text);
    assert_eq!(items(&receipt), []);
    assert!(!is_silent(&receipt));
}

/// Two photos of one long receipt: each has its own `page_index`, and the heights start again.
#[test]
fn reads_pages_in_order() {
    let first = spans("Pan | 5.00 \n Queso | 7.00 \n Leche | 6.00");
    let mut second = spans("Leche | 6.00 \n Café | 9.00 \n TOTAL | 33.00");
    for span in &mut second {
        span.page_index = 1;
    }
    // The order of the slice does not matter.
    let given: Vec<_> = second.into_iter().chain(first).collect();
    let receipt = parse_receipt(&given);
    let names: Vec<&str> = items(&receipt).iter().map(|item| item.0).collect();
    // The repeated row is counted twice: it can be two purchases.
    assert_eq!(names, ["Pan", "Queso", "Leche", "Leche", "Café"]);
    assert!(is_silent(&receipt));
}

#[test]
fn a_name_and_its_price_line_are_not_joined_across_pages() {
    let mut given = spans("Coca Cola");
    let mut second = spans("2 x 15.50 | 31.00 \n TOTAL | 31.00");
    for span in &mut second {
        span.page_index = 1;
    }
    given.extend(second);
    assert_eq!(items(&parse_receipt(&given)), []);
}

//! Every character of a row with an amount is understood, or a person sees the row.

use crate::{assert_withheld, is_silent, items, parse, reasons};
use docula_domains::line_items::{Reconciliation, UnparsedReason};
use rstest::rstest;

/// A minus or a bracket beside a currency code belongs to the amount.
#[rstest]
#[case::minus("Pan | -EUR 5,00 \n TOTAL | -EUR 5,00")]
#[case::same_cell("Pan -MXN 5.00 \n TOTAL -MXN 5.00")]
#[case::unicode_minus("Pan | −CHF 5.00 \n TOTAL | −CHF 5.00")]
#[case::minus_behind("Pan | EUR- 5,00 \n TOTAL | EUR- 5,00")]
#[case::after_the_amount("Pan | 5,00 -EUR \n TOTAL | 5,00 -EUR")]
#[case::bracket("Pan | (MXN 5.00 \n TOTAL | (MXN 5.00")]
#[case::brackets("Pan | (MXN) 5.00 \n TOTAL | (MXN) 5.00")]
#[case::payment("Pan | 20,00 \n TOTAL | 20,00 \n Cambio | -EUR 5,00")]
#[case::tax("Pan | 100,00 \n TOTAL | 100,00 \n IVA 16% | -EUR 13,79")]
fn a_sign_beside_a_currency_code_is_not_dropped(#[case] text: &str) {
    let receipt = parse(text);
    assert!(reasons(&receipt).contains(&UnparsedReason::UnclearAmount));
    assert!(!is_silent(&receipt), "{receipt:?}");
}

#[rstest]
#[case::joined_digit("Laptop:1 34.50 \n TOTAL | 34.50")]
#[case::prefix("Laptop | Rs1 34.50 \n TOTAL | 34.50")]
#[case::letter("Laptop | l 34.50 \n TOTAL | 34.50")]
#[case::letters("Laptop | ll 234.50 \n TOTAL | 234.50")]
#[case::digit_and_letter("Laptop | 1l 234.50 \n TOTAL | 234.50")]
#[case::single_mark("Descuento _ | 5.00 \n TOTAL | 5.00")]
#[case::minus_and_digit("Refresco -1 | 18.00 \n TOTAL | 18.00")]
#[case::open_bracket("Descuento( | 5.00 \n TOTAL | 5.00")]
fn what_may_be_a_digit_or_a_sign_is_not_dropped(#[case] text: &str) {
    assert_eq!(reasons(&parse(text)), [UnparsedReason::UnclearAmount]);
}

/// Digits and dashes anywhere in the label of a total, not only beside the amount.
#[rstest]
#[case::inside("Pan | 5.00 \n TOTAL 1 EURO | 5.00")]
#[case::minus_in_front("Pan | 5.00 \n - TOTAL | 5.00")]
fn the_label_of_a_total_holds_nothing_unknown(#[case] text: &str) {
    assert_eq!(reasons(&parse(text)), [UnparsedReason::UnclearAmount]);
}

/// An amount below the total that cannot be read.
#[rstest]
#[case::brackets("Descuento | (5.00)")]
#[case::unicode_minus("Descuento | −5.00")]
#[case::minus_apart("Descuento | 5.00 -")]
#[case::letter_for_digit("Queso | 7.O0")]
#[case::whole("Queso | 7")]
#[case::whole_with_letter("Queso | 1O")]
#[case::one_decimal("Queso | 7.5")]
#[case::spaced("Queso | 1 234")]
#[case::star("Queso | 7.00*")]
#[case::word_behind("Queso | 7.00 IVA")]
#[case::word_behind_apart("Queso | 7.00 | pagado")]
#[case::price_first("7.00 Queso")]
#[case::apostrophe("Laptop | 1'234.50")]
#[case::thousand("Cable | 1,234")]
#[case::payment("Efectivo | 1O.00")]
#[case::whole_with_sign("Queso $7")]
#[case::whole_with_code("Queso 7 MXN")]
#[case::joined("Queso7.00")]
#[case::whole_minus("Descuento | -5")]
#[case::whole_in_brackets("Descuento | (5)")]
#[case::label_with_colon("Descuento: | 5")]
#[case::five_digits("Laptop | 12345")]
#[case::whole_in_one_cell("Queso 7")]
#[case::no_whole_part("Queso .50")]
#[case::split_at_the_point("Descuento | 5. 00")]
#[case::split_in_one_cell("Queso 7. 00")]
#[case::lost_point("Queso | 12 00")]
#[case::letters_for_cents("Queso | 7 OO")]
#[case::nothing_but_letters("Queso | S.OO")]
#[case::whole_of_letters("Queso | lO")]
#[case::letters_in_one_cell("Queso SOO")]
#[case::beside_a_house_number("Av. Juárez 120 7")]
#[case::behind_a_phone("Tel. 442 555 0100 5")]
#[case::code_beside_a_count("Artículos 3 | MXN")]
#[case::dash_for_point("Queso | 7-00")]
#[case::semicolon_for_point("Queso | 7;00")]
#[case::colon_for_point("Queso | 7:00")]
#[case::joined_to_a_rate("Descuento | 10%5.00")]
#[case::a_sign_alone("Queso | $")]
#[case::a_minus_alone("Descuento | -")]
#[case::a_code_alone("Queso | MXN")]
#[case::damaged_total("T0TAL | 6")]
#[case::total_in_two_parts("TOTAL | 7. 00")]
#[case::payment_in_two_parts("Efectivo | 7. 00")]
#[case::beside_a_folio("Folio: 123 | 7")]
#[case::folio_in_two_parts("Folio | 12 00")]
#[case::beside_a_phone("Tel. 442 555 0100 | 7. 00")]
#[case::beside_a_date("14/03/2026 | Queso | 7:00")]
#[case::beside_a_street("Av. Juárez | 120")]
#[case::no_such_date("Queso | 45.67.89")]
fn an_unread_amount_after_the_total_is_shown(#[case] row: &str) {
    let receipt = parse(&format!("Pan | 5.00 \n TOTAL | 5.00 \n {row}"));
    assert_eq!(reasons(&receipt), [UnparsedReason::UnclearAmount]);
    assert_eq!(receipt.reconcile(), Reconciliation::Incomplete);
}

#[rstest]
#[case::above_the_items("Queso | 7.O0 \n -------- \n Pan | 5.00 \n TOTAL | 5.00")]
#[case::stars_beside_cash("Pan | 5.00 \n TOTAL | 5.00 \n EFECTIVO ****1250 | 5.00")]
fn an_unread_amount_elsewhere_is_shown(#[case] text: &str) {
    assert_eq!(reasons(&parse(text)), [UnparsedReason::UnclearAmount]);
}

#[rstest]
#[case("EFECTIVO")]
#[case("Cambio | :")]
fn a_payment_without_an_amount_is_shown(#[case] row: &str) {
    let receipt = parse(&format!("Pan | 5.00 \n TOTAL | 5.00 \n {row}"));
    assert_eq!(reasons(&receipt), [UnparsedReason::NoAmount]);
}

/// Lines as they stand at the bottom of receipts.
#[rstest]
#[case::phone("Tel.: 442 555 0100")]
#[case::swiss_phone("Tel.: 033 853 67 16")]
#[case::dotted_phone("Tel. 442.555.0100")]
#[case::phone_cell("Llámenos | 442 555 0100")]
#[case::date("14/03/2026 | 18:42")]
#[case::date_and_time("30.07.2007/13:29:17")]
#[case::short_date("Fecha 14.03.26")]
#[case::folio("Folio: | A-004512")]
#[case::till("Caja: 03 | Turno: 2")]
#[case::till_cells("Caja | 3")]
#[case::articles("Artículos | 3")]
#[case::order("ticket | 4512")]
#[case::tax_id("RFC: XAXX010101000")]
#[case::postcode("Querétaro, Qro. C.P. 76000")]
#[case::web("www.tienda24.com.mx")]
#[case::card("VISA ************1234")]
#[case::approval("Autorización | 123456")]
#[case::tax_number("MwSt Nr.: 430 234")]
#[case::amount_in_words("(SON CINCO PESOS 00/100 M.N.)")]
#[case::terms("Payment is due within 15 days")]
#[case::word_of_look_alikes("Mercado Sol")]
#[case::thanks("¡Gracias por su compra!")]
#[case::waiter("Es bediente Sie: Ursula")]
#[case::tax_table("IVA% | BASE | IMPUESTO \n 16% | 4.31 | 0.69")]
#[case::tax_table_with_class("A 16% | 4.31 | 0.69")]
#[case::month_name("14 de marzo de 2026")]
#[case::time_with_label("Hora: 18:42 hrs")]
#[case::afternoon("Time: 12:37 pm")]
#[case::american_phone("(401) 789-8383")]
#[case::foreign_phone("+52 442 555 0100")]
#[case::joined_folio("Folio:A-004512")]
#[case::number_word("Ticket No. 4512")]
#[case::bar_code("7501055300075")]
#[case::european_tax_id("USt-IdNr. DE123456789")]
#[case::swiss_tax_id("UID: CHE-123.456.789")]
#[case::sold_in_spanish("ARTICULOS VENDIDOS 5")]
#[case::ticket_codes("TDA# 2344 OP# 00004512 TE# 012 TR# 04511")]
#[case::check("Check #4471 | Guests: 2")]
#[case::people("Personas: 2")]
#[case::pump("BOMBA: 04")]
#[case::card_payment("PAGO TARJETA ****1234")]
#[case::form_of_payment("Forma de pago: TARJETA BANCARIA ****1234")]
#[case::card_behind_its_number("****1234 VISA")]
#[case::quarter("EDISON 1235 NTE COL TALLERES")]
#[case::centre("Hidalgo No. 45 Centro")]
#[case::suburb("Zaragoza 315 Col. San Juan")]
#[case::quarter_and_town("Morelos 210 Sur, Centro")]
#[case::till_behind_the_receipt("Ticket: 004512 Caja: 05")]
#[case::till_behind_the_shop("Tda: 118 Caja: 2")]
#[case::rule_between_labels("Caja 1 - Turno 2")]
#[case::number_of_articles("NO. DE ARTICULOS: 3")]
#[case::table_of_the_bar("Bar | Tisch 7/01")]
#[case::label_of_a_second_column("BILL TO | INVOICE # | US-001")]
#[case::postcode_behind_a_quarter("COL. DEL VALLE CP 22400")]
#[case::german_tax_number("St.-Nr. 215/5043/1234")]
#[case::sold("ITEMS SOLD: 2")]
#[case::joined_receipt_number("Bon-Nr.:4512")]
#[case::masked_card("XXXX XXXX XXXX 1234")]
#[case::street("Av. Benito Juárez 120, Col. Centro")]
#[case::street_with_a_date("Calle 5 de Mayo 12")]
#[case::american_street("1912 Harvest Lane")]
#[case::american_street_joined("1912Harvest Lane")]
#[case::american_town("New York, NY 12210")]
#[case::german_street("Hauptstraße 12a")]
#[case::mail("ventas24@tienda.mx")]
#[case::count_in_front("3 artículos")]
#[case::total_count("TOTAL ARTICULOS 3")]
#[case::rate_in_words("IVA 16% incluido")]
#[case::currency_named("Moneda: MXN")]
#[case::rule("- - - - - - -")]
#[case::tax_and_its_table("IVA 16% | 0.69 \n 16% | 4.31 | 0.69")]
fn a_footer_is_no_lost_amount(#[case] footer: &str) {
    let receipt = parse(&format!("Pan | 5.00 \n TOTAL | 5.00 \n {footer}"));
    assert_eq!(reasons(&receipt), []);
    assert!(is_silent(&receipt), "{receipt:?}");
}

/// A word for money beside an identifying one: the number may be the amount.
#[rstest]
#[case::tip("Propina mesero | 50")]
#[case::order("Total orden | 45")]
#[case::american_order("Order total | 45")]
#[case::invoice("TOTAL FACTURA 450")]
#[case::discount("Descuento cliente | 2")]
#[case::voucher("Vale tienda | 100")]
#[case::balance("Saldo cliente | 450")]
#[case::payment("Pago cliente | 200")]
#[case::service("Servicio mesa | 45")]
#[case::cover("Cubierto mesa 45")]
#[case::rounding("Redondeo caja | 1")]
#[case::credit("Store credit | 5")]
#[case::gratuity("Gratuity server 5")]
#[case::goods("Total productos | 45")]
#[case::articles("Descuento productos | 45")]
#[case::ten_digits("Descuento | 0000001250")]
#[case::cash_with_stars("EFECTIVO | ****1250")]
#[case::cash_with_loose_stars("EFECTIVO **** 1250")]
#[case::discount_with_stars("Descuento | ***1250")]
#[case::stars_alone("Queso | ***1250")]
#[case::discount_on_a_card("Descuento tarjeta | ****1250")]
#[case::delivery("Envio local 50")]
#[case::floor("Piso laminado 450")]
#[case::deposit("Pfand Einweg 25")]
#[case::one_way("Einweg 25")]
#[case::date_with_points("Descuento | 1.2.50")]
#[case::date_with_dashes("Descuento | 10-5-00")]
#[case::at_sign("Queso 2@l5.50")]
#[case::other_currency("Descuento | ¢")]
#[case::tea("Té | 45")]
#[case::short_discount("Desc. cliente | 10")]
#[case::tips("Propinas mesero | 50")]
#[case::tax("IVA factura | 16")]
#[case::tax_behind_its_rate("IVA 16% factura | 45")]
#[case::consumption("Consumo mesa | 450")]
#[case::consumption_in_two_columns("Consumo | Mesa | 450")]
#[case::consumption_with_a_link("Consumo de mesa 450")]
#[case::sales("Venta mesa | 450")]
#[case::charge("Cargo tienda | 5")]
#[case::refund("Devolucion ticket | 45")]
#[case::german_tip("Trinkgeld Tisch | 5")]
#[case::american_refund("Refund order | 45")]
#[case::cash_till("Bar Kasse | 50")]
#[case::unknown_count("Promocion articulos | 45")]
#[case::unknown_ten_digits("Queso | 0000001250")]
#[case::total_behind_the_table("Mesa 45 | Total")]
#[case::service_behind_the_table("Mesa | 45 | Servicio")]
#[case::discount_like_an_address("Descuento 450 Centro")]
#[case::short_postcode("Queso CP 450")]
#[case::south("Taco 45 al sur")]
#[case::freight("Flete 50 Centro")]
#[case::long_freight("Flete 150 Centro")]
#[case::freight_to_a_street("Flete Morelos 150 Centro")]
#[case::delivery_to_a_quarter("Entrega 50 Col. Del Valle")]
#[case::delivery_to_a_street("Envio Calle Morelos 50")]
#[case::cheese("Queso 45 Centro")]
#[case::long_stars("Queso | ********1250")]
#[case::twelve_stars("Queso | ************1250")]
#[case::surcharge_on_a_card("Recargo tarjeta | ****1250")]
#[case::refund_on_a_card("Devolucion tarjeta | ****1250")]
fn a_number_that_may_be_money_is_not_cleared(#[case] row: &str) {
    let receipt = parse(&format!("Pan | 5.00 \n TOTAL | 5.00 \n {row}"));
    assert_eq!(reasons(&receipt), [UnparsedReason::UnclearAmount]);
}

/// An unknown footer sends the receipt to a person, with the items that the total proves.
#[test]
fn an_unknown_footer_leaves_the_proven_items() {
    let receipt = parse("Pan | 5.00 \n Refresco 600 | 18.00 \n TOTAL | 23.00 \n Unidad 4");
    assert_eq!(receipt.items.len(), 2);
    assert_eq!(receipt.reconcile(), Reconciliation::Incomplete);
    assert_eq!(reasons(&receipt), [UnparsedReason::UnclearAmount]);
}

/// A postcode before a town is only known at the top, where no item can stand.
#[rstest]
#[case::header(
    "3818 Grindelwald \n Fecha 14/03/2026 \n Pan | 5.00 \n TOTAL | 5.00",
    true
)]
#[case::footer("Pan | 5.00 \n TOTAL | 5.00 \n 1250 Laptop", false)]
#[case::unknown_header(
    "Laptop | 1250 \n Fecha 14/03/2026 \n Pan | 5.00 \n TOTAL | 5.00",
    false
)]
fn a_number_in_the_header_must_be_recognised(#[case] text: &str, #[case] silent: bool) {
    let receipt = parse(text);
    assert_eq!(is_silent(&receipt), silent, "{receipt:?}");
}

/// A dash or bracket at the edge of a label may be the minus of the amount.
#[rstest]
#[case::item("-Pan | 5.00 \n TOTAL | 5.00")]
#[case::item_apart("- Pan | 5.00 \n TOTAL | 5.00")]
#[case::item_in_brackets("Pan(-) | 5.00 \n TOTAL | 5.00")]
#[case::item_colon("Pan-: | 5.00 \n TOTAL | 5.00")]
#[case::total("Pan | 5.00 \n -TOTAL | 5.00")]
#[case::total_in_brackets("Pan | 5.00 \n TOTAL(-) | 5.00")]
#[case::total_colon("Pan | 5.00 \n TOTAL-: | 5.00")]
#[case::code_in_brackets("Pan | 5.00 \n TOTAL (MXN) | 5.00")]
#[case::payment("Pan | 5.00 \n TOTAL | 5.00 \n -Cambio | 5.00")]
fn a_sign_at_the_edge_of_a_label_is_not_dropped(#[case] text: &str) {
    assert_eq!(reasons(&parse(text)), [UnparsedReason::UnclearAmount]);
}

#[rstest]
#[case::minus_before_the_base("16% | - 4.31 | 0.69")]
#[case::minus_in_front("- 16% | 4.31 | 0.69")]
#[case::digit("16% 1 | 4.31 | 0.69")]
fn a_tax_table_row_holds_nothing_unknown(#[case] row: &str) {
    let receipt = parse(&format!("Pan | 5.00 \n TOTAL | 5.00 \n {row}"));
    assert!(!is_silent(&receipt), "{receipt:?}");
}

/// A name that ends in a number: only the sum with the total shows that the number is not a part of the price.
#[rstest]
#[case::number("Refresco 600 | 18.00 \n TOTAL | 18.00", "Refresco 600")]
#[case::three_digits("Refresco 600 | 118.00 \n TOTAL | 118.00", "Refresco 600")]
#[case::letter("Vitamina C | 100.00 \n TOTAL | 100.00", "Vitamina C")]
#[case::joined("Laptop M1 | 34.50 \n TOTAL | 34.50", "Laptop M1")]
#[case::size("Agua 1.5 | 20.00 \n Pan | 5.00 \n TOTAL | 25.00", "Agua 1.5")]
#[case::like_a_date("ACEITE 1-2-3 | 46.00 \n Pan | 5.00 \n TOTAL | 51.00", "ACEITE 1-2-3")]
fn the_total_proves_a_name_that_ends_in_a_number(#[case] text: &str, #[case] name: &str) {
    let receipt = parse(text);
    assert_eq!(items(&receipt)[0].0, name);
    assert!(is_silent(&receipt), "{receipt:?}");
}

#[rstest]
#[case::no_total("Refresco 600 | 18.00")]
#[case::other_total("Refresco 600 | 18.00 \n TOTAL | 618.00")]
#[case::unclear_total("Refresco 600 | 18.00 \n TOTAL 600 | 18.00")]
#[case::same_cell("Refresco 600 18.00 \n TOTAL | 18.00")]
#[case::own_cell("Refresco | 600 | 18.00 \n TOTAL | 18.00")]
fn without_that_proof_the_row_is_unclear(#[case] text: &str) {
    assert_withheld(&parse(text), UnparsedReason::UnclearAmount);
}

#[rstest]
#[case::quantity("3 x Pan 5.00 | 12.00")]
#[case::no_quantity("Pan 5.00 | 12.00")]
#[case::quantity_behind("Pan 3 x 5.00 | 12.00")]
#[case::small_price("3 x Pan 0.50 | 12.00")]
#[case::digits_before_the_quantity("Pan 1 234 x 1.00 | 234.00")]
#[case::unit_price_only("Pan 3 x 5.00 | 5.00")]
fn a_second_price_must_multiply_out(#[case] row: &str) {
    assert_eq!(reasons(&parse(row)), [UnparsedReason::AmountsDisagree]);
}

#[rstest]
#[case::same_cell("Pan 3 x 5.00 | 15.00")]
#[case::own_cell("Pan | 3 x 5.00 | 15.00")]
fn a_quantity_may_stand_behind_the_name(#[case] row: &str) {
    assert_eq!(items(&parse(row)), [("Pan", 30_000, 50_000, 150_000)]);
}

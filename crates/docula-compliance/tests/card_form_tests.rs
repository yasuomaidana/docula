//! Card numbers in every form that the regular expression alone does not see, and the numbers of a business that look
//! like them and must stay.

mod common;

use common::{Numbers, REDACTOR, article, card, grouped};
use docula_compliance::Judgement;
use docula_core::{BoundingBox, SpatialSpan};
use image::RgbaImage;
use rstest::rstest;

const LONG_CARDS: [&str; 4] = [
    "6304123456789012",
    "63041234567890123",
    "622202020011234567",
    "401288888888188123",
];

#[rstest]
fn long_numbers_without_separators_are_censored(
    #[values(0, 1, 2, 3)] at: usize,
    #[values(
        "{}",
        "Pago {} 37.00",
        "TARJETA {}",
        "7501055300075 COCA COLA 37.00 {}",
        "({})",
        "No.{}."
    )]
    line: &str,
) {
    let text = line.replace("{}", &card(LONG_CARDS[at]));
    assert!(REDACTOR.censors(&text), "{text}");
}

#[rstest]
#[case::visa("411111111111111", &["4-4-4-4", "8-8", "6-10"])]
#[case::amex("37828224631000", &["4-6-5"])]
#[case::diners("3056930902590", &["4-6-4"])]
#[case::maestro("630412345678901234", &["4-4-4-4-3"])]
#[case::old_visa("422222222222", &["4-3-3-3", "4-4-5"])]
fn cards_with_other_separators_are_censored(
    #[case] body: &str,
    #[case] groupings: &[&str],
    #[values(
        ".",
        "/",
        "_",
        "|",
        "·",
        "\t",
        "\u{a0}",
        "\u{2009}",
        "\u{202f}",
        "\u{3000}",
        "\u{200b}",
        "–",
        "—",
        "\u{2010}",
        "\u{2011}",
        "\u{2212}",
        "\u{ad}",
        " . ",
        " | ",
        "\u{a0}–\u{a0}"
    )]
    separator: &str,
    #[values(
        "{}",
        "VISA {}",
        "Pago {} 37.00",
        "{} 12/27",
        "7501055300075 COCA COLA {} 37.00",
        "({})"
    )]
    line: &str,
) {
    for sizes in groupings {
        let text = line.replace("{}", &grouped(&card(body), sizes, separator));
        assert!(REDACTOR.censors(&text), "{text}");
    }
}

#[rstest]
#[case::commas("4111,1111,1111,1111", false)]
#[case::mixed("4111.1111 1111-1111", false)]
#[case::name_before("VISA4111111111111111", false)]
#[case::name_before_groups("Tarjeta4111 1111 1111 1111", false)]
#[case::name_behind("4111111111111111VISA", false)]
#[case::name_behind_groups("4111 1111 1111 1111VISA", false)]
#[case::name_between("4111 1111 VISA 1111 1111", false)]
#[case::long_number_behind_a_name("MAESTRO6304123456789012340", true)]
#[case::other_letters("X4111111111111111", true)]
#[case::other_letters_before_groups("Nr4111 1111 1111 1111", true)]
#[case::name_and_misread_digit("VISA4111111111111112", true)]
#[case::groups_and_misread_digit("4111.1111.1111.1112", true)]
#[case::small_l("41l1 1111 1111 1111", true)]
#[case::small_l_first_in_its_group("4111 l111 1111 1111", true)]
#[case::small_l_last_in_its_group("4111 111l 1111 1111", true)]
#[case::large_i("4I1111II11111111", true)]
#[case::large_o("6O11 OOO9 9O13 9424", true)]
#[case::large_s_at_the_start("S555 5555 5555 4444", true)]
#[case::large_b("37B2 822463 10005", true)]
#[case::small_l_and_a_name("VISA41l1111111111111", true)]
#[case::small_l_and_a_misread_digit("41l1 1111 1111 1112", true)]
#[case::small_l_and_points("41l1.1111.1111.1111", true)]
#[case::long_and_misread_behind_a_name("Tarjeta 6304123456789012341", true)]
fn other_forms_are_censored_and_go_to_review_when_in_doubt(
    #[case] text: &str,
    #[case] is_doubtful: bool,
    #[values("{}", "Pago con {} 37.00", "7501055300075 COCA COLA 37.00 {}")] line: &str,
) {
    let line = line.replace("{}", text);
    assert!(REDACTOR.censors(&line), "{line}");
    let has_article = line.starts_with('7');
    assert_eq!(
        REDACTOR.is_doubtful(&line),
        is_doubtful || has_article,
        "{line}"
    );
}

/// Numbers that a business needs. Those marked with a number of one line below it are in a table.
#[rstest]
#[case::clabe("012180001234567899")]
#[case::named_clabe_that_begins_like_a_card("CLABE 646180111800000059")]
#[case::named_clabe_that_passes_both_checks("CLABE: 646180111800000017")]
#[case::iban("Pago a AT611904300234573201 BIC TESTATWW")]
#[case::iban_of_16_characters("Konto: BE68539007547034 Bank")]
#[case::certificate("No. certificado 00001000000504465028")]
#[case::uuid("Folio fiscal 5f0c1a2b-4111-4111-8111-111111111111")]
#[case::folio("Folio A-4500123456")]
#[case::order("Pedido PO4500123456781")]
#[case::parcel("Guia 1Z999AA10123456784")]
#[case::long_parcel("USPS 9400111899223197428490")]
#[case::long_number_that_fails_the_check("Guia 411111111111111112")]
#[case::long_number_with_a_check_digit("SSCC 134012345678901234")]
#[case::phones("Tel. 55 1234 5678 / 55 8765 4321")]
#[case::points_of_thousands("4.500.000,00 45.000.000,00 49.500.000,00")]
#[case::amounts("450.00 72.00 522.00 1,522.00")]
#[case::tax_id("CNPJ 45.997.418/0001-53")]
#[case::tax_id_and_postal_code("RFC XAXX010101000 C.P. 06600")]
#[case::date_and_time("2026-12-30 14:32:05 4500")]
#[case::serial_number("SN 4S01234567890Z")]
#[case::list_with_commas("4500123,4500124")]
#[case::address("Av. Insurgentes 1457 Int. 302 C.P. 03920")]
fn numbers_of_a_business_stay(#[case] line: &str) {
    assert!(!REDACTOR.censors(line));
    assert!(!REDACTOR.is_doubtful(line));
}

#[rstest]
#[case::clabe_without_its_name("646180111800000017")]
#[case::clabe_beside_the_name_of_a_card("Tarjeta o CLABE 646180111800000017")]
fn a_clabe_that_may_be_a_card_goes_to_review(#[case] line: &str) {
    assert!(REDACTOR.censors(line));
    assert!(REDACTOR.is_doubtful(line));
}

/// A span at the left edge `x` of row `y`, counted from the top.
fn cell(text: &str, x: f32, y: f32) -> SpatialSpan {
    let top = 0.1 + 0.04 * y;
    let bbox = BoundingBox::from_coords_clamped(x, top, x + 0.12, top + 0.02);
    SpatialSpan::new(text.to_string(), bbox, 0, 0.99).expect("span")
}

/// The rows of a page, with `|` between the cells.
fn page(rows: &str) -> Vec<SpatialSpan> {
    let rows = rows.split('\n').enumerate();
    let cells = rows.flat_map(|(y, row)| {
        let cells = row.split('|').enumerate();
        cells
            .filter(|(_, text)| !text.is_empty())
            .map(move |(x, text)| cell(text, 0.05 + 0.15 * x as f32, y as f32))
    });
    cells.collect()
}

/// What is left of the page, with `|` between the texts.
fn kept(spans: &[SpatialSpan]) -> String {
    let mut spans = spans.to_vec();
    REDACTOR.auto_censor(&mut RgbaImage::new(10, 10), &mut spans);
    let texts: Vec<_> = spans.iter().map(|span| span.text.as_str()).collect();
    texts.join("|")
}

#[rstest]
#[case::boxes("Total\n4111|1111|1111|1111\n37.00", "Total|37.00", false)]
#[case::boxes_and_a_label("Tarjeta|4111|1111|1111|1111|12/27", "Tarjeta|12/27", false)]
#[case::boxes_with_a_misread_digit("4111|1111|1111|1112", "", true)]
#[case::boxes_with_a_misread_letter("4111|1l11|1111|1111", "", true)]
#[case::two_parts("4111 1111|1111 1111", "", false)]
#[case::label_in_the_first_part("VISA 4111 1111|1111 1111 MARIA", "", false)]
#[case::long_number("622202020011|2345679", "", true)]
#[case::one_digit_first("4|111111111111111", "", true)]
#[case::two_rows(
    "Total|37.00\n4111 1111\n1111 1111\nGracias",
    "Total|37.00|Gracias",
    true
)]
#[case::two_rows_with_a_name("VISA\n4111 1111\n1111 1111", "VISA", false)]
#[case::four_rows("4111\n1111\n1111\n1111", "", true)]
#[case::two_rows_of_two("4111|1111\n1111|1111", "", true)]
#[case::wrapped_line(
    "Pago con|tarjeta|4111 1111\n1111 1111|aprobado",
    "Pago con|tarjeta|aprobado",
    false
)]
#[case::rows_with_a_date_below("4111 1111\n1111 1111\n12/27", "12/27", true)]
#[case::rows_with_a_code_below("Tarjeta\n4111 1111\n1111 1111\n123", "Tarjeta|123", false)]
#[case::one_digit_above_the_rest("3\n6100000000006 Banco 37.00", "", true)]
fn a_card_in_several_spans_is_censored(
    #[case] rows: &str,
    #[case] left: &str,
    #[case] is_doubtful: bool,
    #[values(false, true)] is_reversed: bool,
) {
    let mut spans = page(rows);
    if is_reversed {
        spans.reverse();
    }
    let judged = REDACTOR.judge_page(&spans);
    assert_eq!(judged.iter().any(|judged| judged.is_doubtful), is_doubtful);
    let mut texts: Vec<_> = kept(&spans).split('|').map(String::from).collect();
    if is_reversed {
        texts.reverse();
    }
    assert_eq!(texts.join("|"), left);
}

#[rstest]
#[case::codes_of_a_table(
    "4500|Tornillo|4.50\n4501|Tuerca|4.50\n4502|Clavo|4.50\n4503|Taquete|4.50"
)]
#[case::two_codes_that_pass("41111111|Tornillo|4.50\n11111111|Tuerca|4.50")]
#[case::many_codes("4111\n1111\n1111\n1111\n4111\n1111")]
#[case::phones("Tel. 5512345678\n5587654321\nC.P. 06600")]
#[case::integers("3|45012|600|12|37.00")]
#[case::quantity_beside_an_article("2|7501055300075 COCA COLA|37.00")]
#[case::five_columns_of_integers("4500|1200|3400|2100|1900")]
#[case::amounts("4,111.00|1,111.00\n1,111.00|1,111.00")]
#[case::far_apart("4111 1111\n\n\n\n1111 1111")]
#[case::order_and_date("4500123456|12/10/2026|37.00")]
#[case::clabe_that_passes_both_checks("CLABE|646180111800000017")]
#[case::integers_that_pass("3|45012|6001|1234|28|37.00")]
#[case::size_above("7501055300075 JABON 400 GR 37.00\n7501055300075 COCA COLA 37.00")]
#[case::clabe("CLABE|012180001234567899")]
fn numbers_side_by_side_stay(#[case] rows: &str) {
    let spans = page(rows);
    assert_eq!(
        REDACTOR.judge_page(&spans),
        vec![Judgement::default(); spans.len()]
    );
}

/// Another page is another text.
#[test]
fn a_number_does_not_go_on_over_the_page() {
    let mut spans = page("4111 1111\n1111 1111");
    spans[1].page_index = 1;
    assert_eq!(kept(&spans), "4111 1111|1111 1111");
}

/// The first part of a card above or left of its last 13 digits, which look like an article number.
#[rstest]
#[case::one_digit("{}")]
#[case::with_a_word_behind("{} Banco")]
#[case::with_words_around("Cuenta {} MARIA LOPEZ")]
#[case::with_a_date_behind("{} 12/27")]
#[case::with_an_amount_behind("{} 37.00")]
fn a_first_part_is_joined_with_an_article_number(#[case] above: &str) {
    let mut numbers = Numbers(3);
    let mut checked = 0;
    for _ in 0..20_000 {
        let (prefix, length) = numbers.pick(&[
            ("36", 14),
            ("37", 15),
            ("4", 16),
            ("51", 16),
            ("62", 16),
            ("4", 19),
        ]);
        let number = card(&numbers.digits(prefix, length - 1));
        let (part, rest) = number.split_at(length - 13);
        if rest != article(&rest[..12]) {
            continue;
        }
        let spans = page(&format!(
            "{}\n{rest} COCA COLA 37.00",
            above.replace("{}", part)
        ));
        assert!(REDACTOR.judge_page(&spans)[1].is_censored, "{part} {rest}");
        checked += 1;
    }
    assert!(checked > 500, "{checked}");
}

/// Real cards in real groups, one separator throughout, one character in three read as a letter that looks like it.
#[test]
fn no_card_in_its_own_groups_is_released() {
    let mut numbers = Numbers(5);
    for _ in 0..40_000 {
        let (prefix, length, sizes) = numbers.pick(&[
            ("4", 16, "4-4-4-4"),
            ("51", 16, "4-4-4-4"),
            ("2221", 16, "4-4-4-4"),
            ("37", 15, "4-6-5"),
            ("36", 14, "4-6-4"),
            ("62", 19, "4-4-4-4-3"),
            ("6304", 18, "4-4-4-4-2"),
            ("4", 16, "16"),
            ("62", 19, "19"),
            ("50", 17, "17"),
        ]);
        let mut number = card(&numbers.digits(prefix, length - 1));
        if numbers.below(3) == 0 {
            let at = numbers.below(number.len());
            let letter = match &number[at..=at] {
                "0" => "O",
                "1" => "l",
                "2" => "Z",
                "5" => "S",
                "6" => "G",
                "8" => "B",
                digit => digit,
            };
            let letter = letter.to_string();
            number.replace_range(at..=at, &letter);
        }
        let separator = numbers.pick(&[
            " ", "-", ".", "/", "_", "|", "\t", "\u{a0}", "\u{2009}", "–", "\u{2212}",
        ]);
        let text = grouped(&number, sizes, separator);
        let line = numbers.pick(&[
            "{}",
            "Pago {}",
            "VISA {} 37.00",
            "MARIA {} 12/27",
            "7501055300075 PAN {} 37.00",
            "VISA{}",
        ]);
        let line = line.replace("{}", &text);
        assert!(REDACTOR.censors(&line), "{line}");
    }
}

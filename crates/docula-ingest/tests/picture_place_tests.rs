//! A picture on a digital page that may hold text is named, so that somebody can read it.

#[path = "common/pdf_fixture.rs"]
mod pdf_fixture;

use docula_core::BoundingBox;
use docula_ingest::{DocumentRouter, PageRoute, PicturePlace, RouterConfig};
use pdf_fixture::{HELVETICA, pdf, picture_of};
use rstest::{fixture, rstest};

const LETTER: &str =
    "BT /F1 10 Tf 60 800 Td (Dear customer, please find the receipt of the taxi below.) Tj ET";
/// 80 mm by 100 mm, an eighth of the page, with its lower left corner at (180, 300).
const RECEIPT: &str = "q 227 0 0 284 180 300 cm /X Do Q";

/// The places on a page with a letter and this content; `/X` is a picture of 40 by 50 pixels.
fn places(content: &str, config: RouterConfig) -> Vec<PicturePlace> {
    let resources = format!(
        "/Font << /F1 {HELVETICA} >> /XObject << /X 5 0 R /Dot 6 0 R >> /ExtGState << /Pale << /ca 0.3 >> >>"
    );
    let pictures = [picture_of(40, 50, ""), picture_of(1, 1, "")];
    let bytes = pdf(&resources, &format!("{LETTER} {content}"), &pictures);
    let report = DocumentRouter::with_config(config).route_pdf_bytes(&bytes);
    match report.expect("route").routes.remove(0) {
        PageRoute::BornDigital { pictures, .. } => pictures,
        route => panic!("the page is digital: {route:?}"),
    }
}

/// Small pages of text are not taken for a scan here.
#[fixture]
fn config() -> RouterConfig {
    RouterConfig::default().with_min_chars_on_picture(20)
}

/// `place` holds the rectangle, in points from the lower left corner of an A4 page, and little more.
fn assert_holds(place: &BoundingBox, [left, low, right, high]: [f32; 4]) {
    let (from, to) = (place.top_left, place.bottom_right);
    let more = [
        left / 595.0 - from.x,
        1.0 - high / 842.0 - from.y,
        to.x - right / 595.0,
        to.y - 1.0 + low / 842.0,
    ];
    assert!(more.iter().all(|m| (-1e-4..0.021).contains(m)), "{more:?}");
}

#[rstest]
#[case::one_picture(RECEIPT)]
#[case::strips(
    "q 227 0 0 71 180 300 cm /X Do 1 0 0 1 0 1 cm /X Do 1 0 0 1 0 1 cm /X Do 1 0 0 1 0 1 cm /X Do Q"
)]
#[case::inline("q 227 0 0 284 180 300 cm BI /CS /G /BPC 8 /W 16 /H 16 /F /AHx ID 00> EI Q")]
#[case::with_a_coloured_dot_beside_it(
    "q 227 0 0 284 180 300 cm /X Do Q q 60 0 0 60 20 20 cm /Dot Do Q"
)]
#[case::with_hidden_text_elsewhere(
    "q 227 0 0 284 180 300 cm /X Do Q BT 3 Tr /F1 10 Tf 60 100 Td (hidden words far away) Tj ET"
)]
fn a_receipt_beside_a_letter_is_one_place(config: RouterConfig, #[case] content: &str) {
    let places = places(content, config);
    assert_eq!(places.len(), 1, "{places:?}");
    assert_holds(&places[0].bbox, [180.0, 300.0, 407.0, 584.0]);
    assert!((places[0].share - 0.128).abs() < 0.01, "{places:?}");
    assert_eq!(places[0].text_on_it, []);
}

#[rstest]
#[case::small_logo("q 40 0 0 40 500 780 cm /X Do Q")]
#[case::area_of_one_colour("q 227 0 0 284 180 300 cm /Dot Do Q")]
#[case::watermark("/Pale gs q 227 0 0 284 180 300 cm /X Do Q")]
#[case::beside_the_page("q 227 0 0 284 700 300 cm /X Do Q")]
#[case::invisible_text_layer(
    "q 227 0 0 284 180 300 cm /X Do Q BT 3 Tr /F1 10 Tf 200 400 Td (Taxi 12.50 Total 12.50) Tj ET"
)]
#[case::text_layer_below(
    "BT /F1 10 Tf 200 400 Td (Taxi 12.50 Total 12.50) Tj ET q 227 0 0 284 180 300 cm /X Do Q"
)]
fn nothing_is_to_be_read(config: RouterConfig, #[case] content: &str) {
    assert_eq!(places(content, config), []);
}

#[rstest]
fn pictures_apart_are_two_places_from_the_top_down(config: RouterConfig) {
    let places = places(
        &format!("{RECEIPT} q 100 0 0 50 440 700 cm /X Do Q"),
        config,
    );
    assert_eq!(places.len(), 2);
    assert_holds(&places[0].bbox, [440.0, 700.0, 540.0, 750.0]);
    assert_holds(&places[1].bbox, [180.0, 300.0, 407.0, 584.0]);
}

#[rstest]
fn the_smallest_share_can_be_set(config: RouterConfig) {
    let logo = "q 40 0 0 40 500 780 cm /X Do Q";
    let config = config.with_min_read_picture_share(0.002);
    assert_eq!(places(logo, config).len(), 1);
}

/// Only text that is on top of the picture is painted over before the picture is read.
#[rstest]
#[case::on_the_picture(
    "q 100 0 0 100 180 300 cm /X Do Q BT /F1 10 Tf 200 350 Td (PAID) Tj ET",
    1
)]
#[case::below_the_picture(
    "BT /F1 10 Tf 200 350 Td (PAID) Tj ET q 100 0 0 100 180 300 cm /X Do Q",
    0
)]
#[case::far_from_it(
    "q 100 0 0 100 180 300 cm /X Do Q BT /F1 10 Tf 400 350 Td (PAID) Tj ET",
    0
)]
fn text_on_the_picture_is_named(
    config: RouterConfig,
    #[case] content: &str,
    #[case] expected: usize,
) {
    let places = places(content, config);
    assert_eq!(places.len(), 1);
    assert_eq!(places[0].text_on_it.len(), expected, "{places:?}");
}

/// The number of places does not grow with the number of pictures.
#[rstest]
fn many_pictures_are_few_places(config: RouterConfig) {
    let many = |i: usize| format!("q 6 0 0 6 {} {} cm /X Do Q ", (i * 7) % 590, (i * 13) % 760);
    let content: String = (0..20_000).map(many).collect();
    assert!(places(&content, config).len() <= 200);
}

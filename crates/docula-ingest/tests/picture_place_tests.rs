//! A picture on a digital page that may hold text is named, so that somebody can read it.

#[path = "common/pdf_fixture.rs"]
mod pdf_fixture;

use docula_core::BoundingBox;
use docula_ingest::{DocumentRouter, PageRoute, PicturePlace, RouterConfig};
use pdf_fixture::{HELVETICA, pdf, picture_of, stream};
use rstest::{fixture, rstest};

const LETTER: &str =
    "BT /F1 10 Tf 60 800 Td (Dear customer, please find the receipt of the taxi below.) Tj ET";
/// 80 mm by 100 mm, an eighth of the page, with its lower left corner at (180, 300).
const RECEIPT: &str = "q 227 0 0 284 180 300 cm /X Do Q";

/// The places on a page with a letter and this content; `/X` is a picture of 40 by 50 pixels.
fn places(content: &str, config: RouterConfig) -> Vec<PicturePlace> {
    let resources = format!(
        "/Font << /F1 {HELVETICA} >> /XObject << /X 5 0 R /Dot 6 0 R >> /ExtGState << /Pale << /ca 0.3 >> >> /Pattern << /P1 7 0 R /P2 8 0 R >>"
    );
    let tile = "/Type /Pattern /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 227 284] /XStep 227 /YStep 284";
    let tile = format!("{tile} /Matrix [1 0 0 1 180 300] /Resources << /XObject << /X 5 0 R >> >>");
    let pictures = [
        picture_of(40, 50, ""),
        picture_of(1, 1, ""),
        stream(&tile, "q 227 0 0 284 0 0 cm /X Do Q"),
        stream(&tile, "0 0 10 10 re f"),
    ];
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
#[case::fill_pattern("/Pattern cs /P1 scn 180 300 227 284 re f")]
#[case::fill_pattern_of_another_colour_space(
    "/Pattern cs /P1 scn 180 300 m 407 300 l 407 584 l 180 584 l h B*"
)]
#[case::cut_out_with_a_clip("q 180 300 227 284 re W n 400 0 0 500 100 200 cm /X Do Q")]
#[case::cut_out_with_two_clips(
    "q 180 300 400 284 re W* n 100 200 307 500 re W n 500 0 0 700 50 100 cm /X Do Q"
)]
fn a_receipt_beside_a_letter_is_one_place(config: RouterConfig, #[case] content: &str) {
    let places = places(content, config);
    assert_eq!(places.len(), 1, "{places:?}");
    assert_holds(&places[0].bbox, [180.0, 300.0, 407.0, 584.0]);
    assert!((places[0].share - 0.128).abs() < 0.01, "{places:?}");
    assert!(!places[0].has_slanted_text);
}

#[rstest]
#[case::dot_of_a_list("q 6 0 0 6 500 780 cm /X Do Q")]
#[case::outside_the_clip("q 20 20 50 50 re W n 227 0 0 284 180 300 cm /X Do Q")]
#[case::pattern_without_a_picture("/Pattern cs /P2 scn 180 300 227 284 re f")]
#[case::pattern_that_is_no_longer_used("/Pattern cs /P1 scn 0 g 180 300 227 284 re f")]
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
#[case::of_the_default(None, 1)]
#[case::larger(Some(0.005), 0)]
fn the_smallest_share_can_be_set(
    config: RouterConfig,
    #[case] share: Option<f32>,
    #[case] expected: usize,
) {
    let price_of_8_points = "q 15.5 0 0 10 258 288 cm /X Do Q";
    let config = match share {
        Some(share) => config.with_min_read_picture_share(share),
        None => config,
    };
    assert_eq!(places(price_of_8_points, config).len(), expected);
}

/// Whether a box to paint over holds this point, in points from the lower left corner.
fn is_painted(place: &PicturePlace, (x, y): (f32, f32)) -> bool {
    let (x, y) = (x / 595.0, 1.0 - y / 842.0);
    let mut boxes = place.text_on_it.iter().chain(&place.beside);
    boxes.any(|area| {
        let (from, to) = (area.top_left, area.bottom_right);
        (from.x..=to.x).contains(&x) && (from.y..=to.y).contains(&y)
    })
}

/// Text on top of the picture is painted over before the picture is read, and nothing else of the picture.
#[rstest]
#[case::on_the_picture("BT /F1 10 Tf 200 350 Td (PAID) Tj ET", (205.0, 353.0), true)]
#[case::far_from_it("BT /F1 10 Tf 450 350 Td (PAID) Tj ET", (205.0, 353.0), false)]
#[case::between_two_words("BT /F1 10 Tf 200 350 Td (ok                    May) Tj ET", (235.0, 353.0), false)]
#[case::behind_the_blanks("BT /F1 10 Tf 200 350 Td (ok                    May) Tj ET", (272.0, 353.0), true)]
#[case::upwards("BT /F1 10 Tf 0 1 -1 0 250 350 Tm (PAID) Tj ET", (247.0, 360.0), true)]
fn words_on_the_picture_are_painted_over(
    config: RouterConfig,
    #[case] text: &str,
    #[case] point: (f32, f32),
    #[case] expected: bool,
) {
    let places = places(&format!("{RECEIPT} {text}"), config);
    assert_eq!(places.len(), 1);
    assert_eq!(is_painted(&places[0], point), expected, "{places:?}");
    assert!(!places[0].has_slanted_text);
}

#[rstest]
#[case::below_the_picture(RECEIPT, false)]
#[case::beside_a_picture_that_is_cut_off(
    "q 180 380 227 204 re W n 227 0 0 284 180 300 cm /X Do Q",
    true
)]
fn text_that_a_picture_covers_is_not_painted_over(
    config: RouterConfig,
    #[case] picture: &str,
    #[case] expected: bool,
) {
    let content = format!("BT /F1 10 Tf 200 366 Td (PAID) Tj ET {picture}");
    let places = places(&content, config);
    assert_eq!(
        is_painted(&places[0], (205.0, 370.0)),
        expected,
        "{places:?}"
    );
}

/// The upright box of slanted letters is much larger than they are.
#[rstest]
#[case::on_the_picture("0.7 0.7 -0.7 0.7 250 400", true)]
#[case::past_its_corner("0.7 0.7 -0.7 0.7 130 560", false)]
#[case::leaning_letters("1 0 0.3 1 250 400", false)]
fn a_place_with_slanted_text_on_it_is_marked(
    config: RouterConfig,
    #[case] matrix: &str,
    #[case] expected: bool,
) {
    let content = format!("{RECEIPT} BT /F1 24 Tf {matrix} Tm (COPY) Tj ET");
    let places = places(&content, config);
    assert_eq!(places[0].has_slanted_text, expected, "{places:?}");
}

/// The box of a frame holds the receipt in it, which is a place of its own.
#[rstest]
fn what_is_of_another_picture_is_painted_over(config: RouterConfig) {
    let strips = [
        "571 0 0 12 12 12",
        "571 0 0 12 12 818",
        "12 0 0 818 12 12",
        "12 0 0 818 571 12",
    ];
    let frame: String = strips
        .map(|strip| format!("q {strip} cm /X Do Q "))
        .concat();
    let places = places(&format!("{frame} {RECEIPT}"), config);
    assert_eq!(places.len(), 2, "{places:?}");
    let centre = (293.0, 442.0);
    assert!(is_painted(&places[0], centre), "the frame: {places:?}");
    assert!(!is_painted(&places[1], centre), "the receipt: {places:?}");
    for corner in [(18.0, 18.0), (577.0, 824.0), (18.0, 400.0)] {
        assert!(!is_painted(&places[0], corner), "the frame: {places:?}");
    }
}

/// The number of places does not grow with the number of pictures.
#[rstest]
fn many_pictures_are_few_places(config: RouterConfig) {
    let many = |i: usize| format!("q 6 0 0 6 {} {} cm /X Do Q ", (i * 7) % 590, (i * 13) % 760);
    let content: String = (0..20_000).map(many).collect();
    assert!(places(&content, config).len() <= 2_500);
}

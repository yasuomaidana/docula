//! Letters that are drawn as shapes on a digital page are named, so that they do not get lost.

#[path = "common/outlines.rs"]
mod outlines;
#[path = "common/pdf_fixture.rs"]
mod pdf_fixture;

use docula_ingest::{DocumentRouter, PageRoute, PicturePlace};
use outlines::outlined;
use pdf_fixture::{HELVETICA, form, pdf, picture_of};
use rstest::{fixture, rstest};

const LETTER: &str =
    "BT /F1 10 Tf 60 800 Td (Dear customer, please find what you owe us below.) Tj ET";

/// The places on a page with a letter and this content. `/X` is a picture, and `/Fm` a form that draws "72.50".
fn route(content: &str) -> (Vec<PicturePlace>, bool) {
    let resources = format!(
        "/Font << /F1 {HELVETICA} >> /XObject << /X 5 0 R /Fm 6 0 R >> /ExtGState << /Pale << /ca 0.3 >> >>"
    );
    let extra = [
        picture_of(40, 50, ""),
        form("", &outlined("72.50", (200.0, 400.0), 12.0, "f")),
    ];
    let bytes = pdf(&resources, &format!("{LETTER} {content}"), &extra);
    let report = DocumentRouter::new().route_pdf_bytes(&bytes);
    match report.expect("route").routes.remove(0) {
        PageRoute::BornDigital {
            pictures,
            is_searchable_scan,
            ..
        } => (pictures, is_searchable_scan),
        route => panic!("the page is digital: {route:?}"),
    }
}

const OUTER_THEN_HOLE: &str = "3 0 m 5 0 6 2 6 5 c 6 8 5 10 3 10 c 1 10 0 8 0 5 c 0 2 1 0 3 0 c h 3 1.5 m 2 1.5 1.5 3 1.5 5 c 1.5 7 2 8.5 3 8.5 c 4 8.5 4.5 7 4.5 5 c 4.5 3 4 1.5 3 1.5 c h";
const HOLE_THEN_OUTER: &str = "3 1.5 m 2 1.5 1.5 3 1.5 5 c 1.5 7 2 8.5 3 8.5 c 4 8.5 4.5 7 4.5 5 c 4.5 3 4 1.5 3 1.5 c h 3 0 m 5 0 6 2 6 5 c 6 8 5 10 3 10 c 1 10 0 8 0 5 c 0 2 1 0 3 0 c h";

/// "72.50" as shapes, with its lower left corner at (200, 400).
#[fixture]
fn amount(
    #[default("72.50")] text: &str,
    #[default(12.0)] size: f32,
    #[default("f")] paint: &str,
) -> String {
    outlined(text, (200.0, 400.0), size, paint)
}

#[rstest]
#[case::filled(amount("72.50", 12.0, "f"))]
#[case::small(amount("72.50", 5.0, "f*"))]
#[case::large(amount("72.50", 60.0, "f"))]
#[case::stroked(amount("72.50", 12.0, "S"))]
#[case::one_path(amount("72.50", 12.0, "") + "f")]
#[case::filled_with_a_gradient(amount("72.50", 12.0, "W n"))]
#[case::word(amount("T0.1", 12.0, "f"))]
#[case::two_digits_and_a_point(amount("7.5", 12.0, "f"))]
#[case::in_a_form("/Fm Do".to_string())]
#[case::runs_up("q 0 1 -1 0 600 200 cm ".to_string() + &amount("72.50", 12.0, "f") + "Q")]
#[case::runs_down("q 0 -1 1 0 -200 600 cm ".to_string() + &amount("72.50", 12.0, "f") + "Q")]
#[case::in_a_table_cell("180 390 80 30 re S ".to_string() + &amount("72.50", 12.0, "f") + "180 360 80 30 re S")]
#[case::in_a_badge("0 g 190 395 60 24 re f 1 g ".to_string() + &amount("72.50", 12.0, "f"))]
#[case::in_a_round_badge("0 g 190 400 m 190 420 l 220 424 250 420 250 420 c 250 395 l 220 390 190 395 190 395 c f 1 g ".to_string() + &amount("72.50", 12.0, "f"))]
#[case::with_a_frame_painted_later(amount("72.50", 12.0, "f") + "190 395 60 24 re S")]
#[case::painted_twice(amount("72.50", 12.0, "f") + &amount("72.50", 12.0, "S"))]
#[case::holes_first(amount("70.00", 12.0, "f").replace(OUTER_THEN_HOLE, HOLE_THEN_OUTER))]
#[case::on_a_dark_field("0 g 180 390 80 30 re f 1 g ".to_string() + &amount("72.50", 12.0, "f"))]
fn an_outlined_amount_is_named(#[case] content: String) {
    let (places, _) = route(&content);
    let [place] = &places[..] else {
        panic!("one place: {places:?}");
    };
    assert!(!place.outlined.is_empty());
    let (from, to) = (place.bbox.top_left, place.bbox.bottom_right);
    assert!(from.x < to.x && from.y < to.y, "{place:?}");
}

#[rstest]
fn the_place_holds_the_text_and_little_more(amount: String) {
    let (places, _) = route(&amount);
    let (from, to) = (places[0].bbox.top_left, places[0].bbox.bottom_right);
    // From 200 to 236.8 across, and from 400 to 412 up.
    let more = [
        200.0 / 595.0 - from.x,
        1.0 - 412.0 / 842.0 - from.y,
        to.x - 236.8 / 595.0,
        to.y - 1.0 + 400.0 / 842.0,
    ];
    assert!(more.iter().all(|m| (0.0..0.03).contains(m)), "{more:?}");
}

/// In a font with wide blanks "75" stands so far from "72.50" that they are two parts.
#[rstest]
#[case::behind_it(260.0, 2)]
#[case::in_front_of_it(170.0, 2)]
#[case::in_another_column(300.0, 1)]
fn a_short_part_is_named_beside_a_text(amount: String, #[case] x: f32, #[case] lines: usize) {
    let part = outlined("75", (x, 400.0), 12.0, "f");
    let content = if x < 200.0 {
        part + &amount
    } else {
        amount + &part
    };
    let (places, _) = route(&content);
    let named: usize = places.iter().map(|place| place.outlined.len()).sum();
    assert_eq!(named, lines, "{places:?}");
}

#[rstest]
#[case::one_letter(amount("7", 12.0, "f"))]
#[case::the_same_shape_again(amount("77777", 12.0, "f"))]
#[case::bar_code("100 400 2 30 re f 104 400 1 30 re f 107 400 3 30 re f 112 400 1 30 re f 115 400 2 30 re f".to_string())]
#[case::table("100 400 80 20 re S 180 400 80 20 re S 100 380 80 20 re S 180 380 80 20 re S".to_string())]
#[case::far_apart(amount("7", 12.0, "f") + &outlined("2", (300.0, 400.0), 12.0, "f") + &outlined("5", (400.0, 400.0), 12.0, "f"))]
#[case::pale("/Pale gs ".to_string() + &amount("72.50", 12.0, "f"))]
#[case::not_painted(amount("72.50", 12.0, "n"))]
#[case::too_small_to_read(amount("72.50", 1.5, "f"))]
fn other_shapes_are_not_named(#[case] content: String) {
    assert_eq!(route(&content).0, []);
}

/// Some programs write the same text invisibly, for searching. A person compares it with what is drawn.
#[rstest]
fn outlined_text_with_invisible_text_on_it_is_a_searchable_page(amount: String) {
    let hidden = "BT 3 Tr /F1 12 Tf 200 400 Td (72.50) Tj ET";
    let (places, is_searchable_scan) = route(&(amount + hidden));
    assert_eq!(places, []);
    assert!(is_searchable_scan);
}

/// The picture is read together with the letters on it, and not twice.
#[rstest]
fn outlined_text_on_a_picture_is_one_place(amount: String) {
    let (places, _) = route(&("q 100 0 0 100 180 350 cm /X Do Q ".to_string() + &amount));
    assert_eq!(places.len(), 1);
    assert!(!places[0].outlined.is_empty());
}

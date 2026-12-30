//! Letters that are drawn as shapes on a digital page are named, so that they do not get lost.

#[path = "common/outlines.rs"]
mod outlines;
#[path = "common/pdf_fixture.rs"]
mod pdf_fixture;

use docula_ingest::{DocumentRouter, PageRoute, PicturePlace};
use outlines::outlined;
use pdf_fixture::{HELVETICA, form, pdf, picture_of};
use rstest::rstest;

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

fn at(text: &str, size: f32, paint: &str) -> String {
    outlined(text, (200.0, 400.0), size, paint)
}

#[rstest]
#[case::filled(at("72.50", 12.0, "f"))]
#[case::small(at("72.50", 5.0, "f*"))]
#[case::large(at("72.50", 60.0, "f"))]
#[case::stroked(at("72.50", 12.0, "S"))]
#[case::one_path(at("72.50", 12.0, "") + "f")]
#[case::filled_with_a_gradient(at("72.50", 12.0, "W n"))]
#[case::word(at("T0.1", 12.0, "f"))]
#[case::two_digits_and_a_point(at("7.5", 12.0, "f"))]
#[case::in_a_form("/Fm Do".to_string())]
#[case::runs_up("q 0 1 -1 0 600 200 cm ".to_string() + &at("72.50", 12.0, "f") + "Q")]
#[case::runs_down("q 0 -1 1 0 -200 600 cm ".to_string() + &at("72.50", 12.0, "f") + "Q")]
#[case::in_a_table_cell("180 390 80 30 re S ".to_string() + &at("72.50", 12.0, "f") + "180 360 80 30 re S")]
#[case::on_a_dark_field("0 g 180 390 80 30 re f 1 g ".to_string() + &at("72.50", 12.0, "f"))]
fn an_outlined_amount_is_named(#[case] content: String) {
    let (places, _) = route(&content);
    let [place] = &places[..] else {
        panic!("one place: {places:?}");
    };
    assert!(place.is_outlined);
    let (from, to) = (place.bbox.top_left, place.bbox.bottom_right);
    assert!(from.x < to.x && from.y < to.y, "{place:?}");
}

#[test]
fn the_place_holds_the_text_and_little_more() {
    let (places, _) = route(&at("72.50", 12.0, "f"));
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

#[rstest]
#[case::one_letter(at("7", 12.0, "f"))]
#[case::the_same_shape_again(at("77777", 12.0, "f"))]
#[case::bar_code("100 400 2 30 re f 104 400 1 30 re f 107 400 3 30 re f 112 400 1 30 re f 115 400 2 30 re f".to_string())]
#[case::table("100 400 80 20 re S 180 400 80 20 re S 100 380 80 20 re S 180 380 80 20 re S".to_string())]
#[case::far_apart(at("7", 12.0, "f") + &outlined("2", (300.0, 400.0), 12.0, "f") + &outlined("5", (400.0, 400.0), 12.0, "f"))]
#[case::pale("/Pale gs ".to_string() + &at("72.50", 12.0, "f"))]
#[case::not_painted(at("72.50", 12.0, "n"))]
#[case::too_small_to_read(at("72.50", 1.5, "f"))]
fn other_shapes_are_not_named(#[case] content: String) {
    assert_eq!(route(&content).0, []);
}

/// Some programs write the same text invisibly, for searching. A person compares it with what is drawn.
#[test]
fn outlined_text_with_invisible_text_on_it_is_a_searchable_page() {
    let hidden = "BT 3 Tr /F1 12 Tf 200 400 Td (72.50) Tj ET";
    let (places, is_searchable_scan) = route(&(at("72.50", 12.0, "f") + hidden));
    assert_eq!(places, []);
    assert!(is_searchable_scan);
}

/// The picture is read together with the letters on it, and not twice.
#[test]
fn outlined_text_on_a_picture_is_one_place() {
    let (places, _) =
        route(&("q 100 0 0 100 180 350 cm /X Do Q ".to_string() + &at("72.50", 12.0, "f")));
    assert_eq!(places.len(), 1);
    assert!(places[0].is_outlined);
}

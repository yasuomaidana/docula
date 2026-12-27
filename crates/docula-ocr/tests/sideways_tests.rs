//! Sideways text does not disturb the upright rows beside it.

#[path = "../../docula-core/tests/common/print.rs"]
mod print;

use docula_core::{BoundingBox, SpatialSpan};
use docula_ocr::SpatialLayoutMap;
use print::{SIZE, right, sideways, text};
use rstest::{fixture, rstest};

const ROWS: [(&str, &str); 4] = [
    ("Coffee", "3.50"),
    ("Bread", "2.20"),
    ("Butter", "4.10"),
    ("Total", "9.80"),
];
const READ: [&str; 4] = [
    "Coffee    3.50",
    "Bread    2.20",
    "Butter    4.10",
    "Total    9.80",
];

#[fixture]
fn rows() -> Vec<SpatialSpan> {
    let row = |((name, price), y)| [text(name, 100.0, y, SIZE), right(price, 400.0, y)];
    let heights = [120.0, 140.0, 160.0, 180.0];
    ROWS.into_iter().zip(heights).flat_map(row).collect()
}

fn read(spans: Vec<SpatialSpan>) -> Vec<String> {
    let layout = SpatialLayoutMap::from_spans(spans, (600, 800));
    layout.lines.into_iter().map(|line| line.text).collect()
}

#[rstest]
#[case::left(50.0, 100.0, 0)]
#[case::right(430.0, 100.0, 0)]
#[case::from_the_second_row_on(430.0, 130.0, 2)]
#[case::from_the_last_row_on(430.0, 172.0, 4)]
fn it_is_a_line_of_its_own(
    rows: Vec<SpatialSpan>,
    #[case] x: f32,
    #[case] y: f32,
    #[case] place: usize,
) {
    let mut spans = rows;
    spans.push(sideways("Original 77.10", x, y));
    let mut expected = READ.to_vec();
    expected.insert(place, "Original 77.10");
    assert_eq!(read(spans), expected);
}

#[rstest]
fn a_short_amount_is_found_too(rows: Vec<SpatialSpan>) {
    let mut spans = rows;
    spans.push(sideways("1.75", 430.0, 126.0));
    assert!(
        READ.iter()
            .all(|row| read(spans.clone()).iter().any(|line| line == row))
    );
}

#[rstest]
fn several_lines_keep_their_order(rows: Vec<SpatialSpan>) {
    let mut spans = rows;
    spans.push(sideways("second line, short", 450.0, 104.0));
    spans.push(sideways("first line, longer than that", 430.0, 105.0));
    let lines = read(spans);
    let sideways: Vec<_> = lines.iter().filter(|line| line.contains("line")).collect();
    assert_eq!(
        sideways,
        ["first line, longer than that", "second line, short"]
    );
    assert_eq!(lines.len(), 6);
}

/// Narrow letters, one tall character and a headline look a little like it.
#[rstest]
#[case::narrow("till")]
#[case::one("1")]
#[case::two("11")]
fn upright_text_stays_in_its_row(rows: Vec<SpatialSpan>, #[case] note: &str) {
    let mut spans = rows;
    spans.push(text(note, 430.0, 140.0, SIZE));
    let mut expected = READ.map(str::to_string);
    expected[1] += &format!(" {note}");
    assert_eq!(read(spans), expected);
}

/// Small raised cents make an amount as narrow as if it stood on its side.
#[rstest]
#[case::small(0.45)]
#[case::half(0.5)]
fn an_amount_with_small_cents_stays_in_its_row(rows: Vec<SpatialSpan>, #[case] size: f32) {
    let mut spans = rows;
    spans.push(text("Milk", 100.0, 200.0, SIZE));
    let amount = [
        ("1", 1.0, 0.0),
        ("99", size, 0.7 * (1.0 - size)),
        (" €", 1.0, 0.0),
    ];
    spans.extend(print::parts(380.0, 200.0, &amount));
    assert_eq!(read(spans)[4], "Milk    1.99 €");
}

/// The boxes of words that touch a rule of a table are too high.
#[test]
fn a_word_with_a_part_of_a_rule_stays_in_its_row() {
    let words = [
        ("Front", [140.0, 386.0, 169.0, 396.0]),
        ("and", [172.0, 386.0, 192.0, 396.0]),
        ("rear", [197.0, 388.0, 219.0, 396.0]),
        ("brake", [223.0, 386.0, 254.0, 396.0]),
        ("100.00", [659.0, 386.0, 696.0, 396.0]),
        ("New", [136.0, 408.0, 162.0, 439.0]),
        ("pedal", [202.0, 418.0, 232.0, 431.0]),
        ("15.00", [502.0, 408.0, 533.0, 439.0]),
        ("30.00", [665.0, 418.0, 696.0, 429.0]),
    ];
    let span = |(text, [left, top, right, bottom]): (&str, [f32; 4])| {
        let bbox = BoundingBox::from_coords_clamped(
            left / 760.0,
            top / 980.0,
            right / 760.0,
            bottom / 980.0,
        );
        SpatialSpan::new(text, bbox, 0, 1.0).expect("span")
    };
    let lines = read(words.map(span).to_vec());
    assert_eq!(
        lines,
        [
            "Front and rear brake    100.00",
            "New    pedal    15.00    30.00"
        ]
    );
}

/// The boxes of a page that lies on its side say nothing about a single line.
#[rstest]
fn a_page_turned_as_a_whole_reads_as_before(rows: Vec<SpatialSpan>) {
    let turn = |span: &SpatialSpan| {
        let (a, b) = (span.bbox.top_left, span.bbox.bottom_right);
        // Same scale in both directions: the turned page is 800 x 600.
        let bbox = BoundingBox::from_coords_clamped(1.0 - b.y, a.x, 1.0 - a.y, b.x);
        SpatialSpan::new(span.text.as_str(), bbox, 0, 1.0).expect("span")
    };
    let turned: Vec<_> = rows.iter().map(turn).collect();
    let layout = SpatialLayoutMap::from_spans(turned, (800, 600));
    let lines: Vec<_> = layout.lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(lines, ["Total Butter Bread Coffee", "9.80 4.10 2.20 3.50"]);
}

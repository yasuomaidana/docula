use docula_core::{BoundingBox, SpatialSpan};
use docula_ocr::SpatialLayoutMap;
use rstest::rstest;

#[test]
fn test_multiline_invoice_header() {
    let bbox1 = BoundingBox::from_coords_clamped(0.05, 0.10, 0.40, 0.13);
    let span1 = SpatialSpan::new("INVOICE #INV-2026-9941".to_string(), bbox1, 0, 1.0).unwrap();

    let bbox2 = BoundingBox::from_coords_clamped(0.05, 0.16, 0.50, 0.19);
    let span2 = SpatialSpan::new(
        "Vendor: Acme Industrial Solutions".to_string(),
        bbox2,
        0,
        1.0,
    )
    .unwrap();

    let bbox3 = BoundingBox::from_coords_clamped(0.05, 0.22, 0.30, 0.25);
    let span3 = SpatialSpan::new("Date: 2026-10-12".to_string(), bbox3, 0, 1.0).unwrap();

    // Pass spans in reverse order
    let spans = vec![span3, span1, span2];
    let layout = SpatialLayoutMap::from_spans(spans, (1000, 1000));

    assert_eq!(layout.line_count(), 3);
    assert_eq!(layout.lines[0].text, "INVOICE #INV-2026-9941");
    assert_eq!(layout.lines[1].text, "Vendor: Acme Industrial Solutions");
    assert_eq!(layout.lines[2].text, "Date: 2026-10-12");

    let text = layout.to_plain_text();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "INVOICE #INV-2026-9941");
    assert_eq!(lines[1], "Vendor: Acme Industrial Solutions");
    assert_eq!(lines[2], "Date: 2026-10-12");
}

#[test]
fn test_table_reading_order() {
    // 3 rows x 3 columns table
    // Row 0: y in [0.40, 0.43]
    let r0_c0 = SpatialSpan::new(
        "Servo Motor".to_string(),
        BoundingBox::from_coords_clamped(0.1, 0.40, 0.3, 0.43),
        0,
        1.0,
    )
    .unwrap();
    let r0_c1 = SpatialSpan::new(
        "Qty 2".to_string(),
        BoundingBox::from_coords_clamped(0.4, 0.40, 0.5, 0.43),
        0,
        1.0,
    )
    .unwrap();
    let r0_c2 = SpatialSpan::new(
        "$900.00".to_string(),
        BoundingBox::from_coords_clamped(0.6, 0.40, 0.8, 0.43),
        0,
        1.0,
    )
    .unwrap();

    // Row 1: y in [0.46, 0.49]
    let r1_c0 = SpatialSpan::new(
        "Power Supply".to_string(),
        BoundingBox::from_coords_clamped(0.1, 0.46, 0.3, 0.49),
        0,
        1.0,
    )
    .unwrap();
    let r1_c1 = SpatialSpan::new(
        "Qty 1".to_string(),
        BoundingBox::from_coords_clamped(0.4, 0.46, 0.5, 0.49),
        0,
        1.0,
    )
    .unwrap();
    let r1_c2 = SpatialSpan::new(
        "$150.00".to_string(),
        BoundingBox::from_coords_clamped(0.6, 0.46, 0.8, 0.49),
        0,
        1.0,
    )
    .unwrap();

    // Row 2: y in [0.52, 0.55]
    let r2_c0 = SpatialSpan::new(
        "Cable Harness".to_string(),
        BoundingBox::from_coords_clamped(0.1, 0.52, 0.3, 0.55),
        0,
        1.0,
    )
    .unwrap();
    let r2_c1 = SpatialSpan::new(
        "Qty 4".to_string(),
        BoundingBox::from_coords_clamped(0.4, 0.52, 0.5, 0.55),
        0,
        1.0,
    )
    .unwrap();
    let r2_c2 = SpatialSpan::new(
        "$240.00".to_string(),
        BoundingBox::from_coords_clamped(0.6, 0.52, 0.8, 0.55),
        0,
        1.0,
    )
    .unwrap();

    // Scramble input: pass column-by-column (column 0, then column 2, then column 1)
    let scrambled_spans = vec![
        r0_c0, r1_c0, r2_c0, r0_c2, r1_c2, r2_c2, r0_c1, r1_c1, r2_c1,
    ];

    let layout = SpatialLayoutMap::from_spans(scrambled_spans, (1000, 1000));
    assert_eq!(
        layout.line_count(),
        3,
        "should cluster into 3 distinct table rows"
    );

    // Verify row-by-row horizontal reading order
    assert!(layout.lines[0].text.contains("Servo Motor"));
    assert!(layout.lines[0].text.contains("Qty 2"));
    assert!(layout.lines[0].text.contains("$900.00"));

    assert!(layout.lines[1].text.contains("Power Supply"));
    assert!(layout.lines[1].text.contains("Qty 1"));
    assert!(layout.lines[1].text.contains("$150.00"));

    assert!(layout.lines[2].text.contains("Cable Harness"));
    assert!(layout.lines[2].text.contains("Qty 4"));
    assert!(layout.lines[2].text.contains("$240.00"));
}

#[test]
fn test_coordinate_formatted_text() {
    let bbox = BoundingBox::from_coords_clamped(0.05, 0.10, 0.30, 0.13);
    let span = SpatialSpan::new("Total Due: $1,250.00".to_string(), bbox, 0, 1.0).unwrap();

    let layout = SpatialLayoutMap::from_spans(vec![span], (1000, 1000));
    let formatted = layout.to_coordinate_formatted_text();

    assert!(formatted.contains("[0100, 0050] Total Due: $1,250.00"));
}

#[test]
fn test_empty_spans_handled_gracefully() {
    let layout = SpatialLayoutMap::from_spans(Vec::new(), (800, 600));
    assert_eq!(layout.line_count(), 0);
    assert!(layout.is_empty());
    assert_eq!(layout.to_plain_text(), "");
}

/// Three rows of a table, and a word beside them that is as high as `height`.
fn table_beside(height: f32) -> Vec<SpatialSpan> {
    let span = |text: &str, x: f32, y: f32, height: f32| {
        let bbox = BoundingBox::from_coords_clamped(x, y, x + 0.2, y + height);
        SpatialSpan::with_clamped_confidence(text, bbox, 0, 1.0)
    };
    let row = |i: usize| {
        let y = 0.40 + 0.02 * i as f32;
        [span("Rent", 0.1, y, 0.014), span("890.00", 0.4, y, 0.014)]
    };
    let mut spans: Vec<_> = (0..3).flat_map(row).collect();
    spans.push(span("SALE", 0.7, 0.427 - height / 2.0, height));
    spans
}

#[rstest]
#[case::high(0.12, 4)]
#[case::as_high_as_a_row(0.014, 3)]
#[case::a_little_higher(0.025, 3)]
fn a_word_that_reaches_several_rows_of_a_digital_page_stands_alone(
    #[case] height: f32,
    #[case] expected: usize,
) {
    let layout = SpatialLayoutMap::from_digital_page(table_beside(height), (1000, 1000));
    assert_eq!(layout.line_count(), expected, "{}", layout.to_plain_text());
}

/// A scan has no text layer that says where its rows are.
#[test]
fn the_rows_of_a_scan_are_found_as_before() {
    let layout = SpatialLayoutMap::from_spans(table_beside(0.12), (1000, 1000));
    assert_eq!(layout.line_count(), 1, "{}", layout.to_plain_text());
}

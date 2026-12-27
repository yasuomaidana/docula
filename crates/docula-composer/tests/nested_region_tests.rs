//! What lies within a bright region: a box printed on a document, or a document that lies on something bright.

use docula_composer::{DroppedRegions, MultiDocumentSegmenter, SegmentationConfig};
use image::{Rgba, RgbaImage};
use rstest::rstest;

const DARK: Rgba<u8> = Rgba([30, 30, 35, 255]);
const PAPER: Rgba<u8> = Rgba([235, 235, 235, 255]);

/// Fills `(x, y, width, height)`.
fn fill(canvas: &mut RgbaImage, (x, y, width, height): (u32, u32, u32, u32), colour: Rgba<u8>) {
    let part = RgbaImage::from_pixel(width, height, colour);
    image::imageops::replace(canvas, &part, i64::from(x), i64::from(y));
}

/// The outline of a box, 3 pixels wide.
fn rule(canvas: &mut RgbaImage, (x, y, width, height): (u32, u32, u32, u32)) {
    fill(canvas, (x, y, width, 3), DARK);
    fill(canvas, (x, y + height - 3, width, 3), DARK);
    fill(canvas, (x, y, 3, height), DARK);
    fill(canvas, (x + width - 3, y, 3, height), DARK);
}

/// Boxes of the documents in a picture, sorted, and what was dropped.
fn boxes(canvas: &RgbaImage) -> (Vec<(u32, u32, u32, u32)>, DroppedRegions) {
    let config = SegmentationConfig {
        scan_optical_codes: false,
        preprocess_subdocs: false,
        ..Default::default()
    };
    let segmentation = MultiDocumentSegmenter::new(config)
        .segment_from_rgba(canvas, 300)
        .expect("segmentation");
    let documents = segmentation.documents.iter();
    let mut boxes: Vec<_> = documents
        .map(|document| {
            let (x, y) = document.quadrilateral_corners[0];
            (x as u32, y as u32, document.width, document.height)
        })
        .collect();
    boxes.sort_unstable();
    assert!(segmentation.joined.is_empty(), "{:?}", segmentation.joined);
    (boxes, segmentation.dropped)
}

/// Eight rows of a table with these columns `(x, width)`.
fn rule_table(canvas: &mut RgbaImage, columns: &[(u32, u32)]) {
    for row in 0..8 {
        for &(x, width) in columns {
            rule(canvas, (x, 250 + 70 * row, width, 73));
        }
    }
}

type Box = (u32, u32, u32, u32);

#[rstest]
#[case::ruled_rows(&[(150, 700)], (100, 100, 800, 800))]
#[case::ruled_cells(&[(150, 303), (450, 203), (650, 203)], (100, 100, 800, 800))]
#[case::nearly_all_of_the_picture(&[(150, 700)], (5, 5, 990, 990))]
fn the_boxes_of_a_table_are_no_documents(#[case] columns: &[(u32, u32)], #[case] paper: Box) {
    let mut canvas = RgbaImage::from_pixel(1000, 1000, DARK);
    fill(&mut canvas, paper, PAPER);
    rule_table(&mut canvas, columns);
    let (documents, dropped) = boxes(&canvas);
    // Paper that fills the picture gives the whole picture.
    let whole = (0, 0, 1000, 1000);
    let expected = if paper.2 > 950 { whole } else { paper };
    assert_eq!(documents, [expected]);
    assert_eq!(dropped, DroppedRegions::default());
}

#[test]
fn a_boxed_total_is_a_part_of_its_receipt() {
    let mut canvas = RgbaImage::from_pixel(1000, 1000, DARK);
    let receipts = [(50, 50, 400, 900), (550, 50, 400, 900)];
    for receipt in receipts {
        fill(&mut canvas, receipt, PAPER);
    }
    rule(&mut canvas, (70, 700, 360, 60));
    assert_eq!(
        boxes(&canvas),
        (receipts.to_vec(), DroppedRegions::default())
    );
}

/// Without a dark line between them they are one bright region. Their text is read once, in one document.
#[rstest]
#[case::without_a_line(0, &[(100, 100, 600, 700)])]
#[case::with_a_shadow(4, &[(100, 100, 300, 700), (404, 100, 296, 700)])]
fn receipts_that_touch(#[case] shadow: u32, #[case] expected: &[Box]) {
    let mut canvas = RgbaImage::from_pixel(1000, 1000, DARK);
    fill(&mut canvas, (100, 100, 600, 700), PAPER);
    if shadow > 0 {
        fill(&mut canvas, (400, 100, shadow, 700), DARK);
    }
    assert_eq!(
        boxes(&canvas),
        (expected.to_vec(), DroppedRegions::default())
    );
}

/// The outlines of the receipts look like boxes printed on the sheet. As documents of their own they would be read
/// twice, and so would the boxes of every form.
#[test]
fn receipts_on_a_bright_sheet_are_read_with_the_sheet() {
    let mut canvas = RgbaImage::from_pixel(1000, 1000, DARK);
    let sheet = (100, 100, 800, 800);
    fill(&mut canvas, sheet, PAPER);
    rule(&mut canvas, (150, 200, 300, 600));
    rule(&mut canvas, (550, 200, 300, 600));
    assert_eq!(boxes(&canvas), (vec![sheet], DroppedRegions::default()));
}

/// A scanner or an image editor can leave such a frame.
#[test]
fn receipts_in_a_bright_frame_are_documents() {
    let mut canvas = RgbaImage::from_pixel(1000, 1000, PAPER);
    fill(&mut canvas, (8, 8, 984, 984), DARK);
    let receipts = [(100, 100, 300, 700), (600, 100, 300, 700)];
    for receipt in receipts {
        fill(&mut canvas, receipt, PAPER);
    }
    assert_eq!(boxes(&canvas).0, receipts);
}

/// The box of the tilted sheet holds the small receipt, but the sheet is not around it.
#[test]
fn a_receipt_in_the_corner_beside_a_tilted_one_is_kept() {
    let mut canvas = RgbaImage::from_pixel(1000, 1000, DARK);
    for y in 50..950 {
        let x = 50 + (y - 50) * 2 / 3;
        fill(&mut canvas, (x, y, 250, 1), PAPER);
    }
    let small = (700, 80, 120, 200);
    fill(&mut canvas, small, PAPER);
    let (documents, dropped) = boxes(&canvas);
    assert_eq!(documents.len(), 2, "{documents:?}");
    assert!(documents.contains(&small));
    assert_eq!(dropped, DroppedRegions::default());
}

/// Fills the rectangle `(x, y, width, height)`, turned by `slope` around its middle.
fn fill_tilted(canvas: &mut RgbaImage, (x, y, width, height): Box, slope: f64, colour: Rgba<u8>) {
    let centre = (
        f64::from(2 * x + width) / 2.0,
        f64::from(2 * y + height) / 2.0,
    );
    let length = slope.hypot(1.0);
    for (px, py, pixel) in canvas.enumerate_pixels_mut() {
        let (dx, dy) = (f64::from(px) - centre.0, f64::from(py) - centre.1);
        let along = (dx + slope * dy) / length;
        let across = (dy - slope * dx) / length;
        if along.abs() <= f64::from(width) / 2.0 && across.abs() <= f64::from(height) / 2.0 {
            *pixel = colour;
        }
    }
}

const RECEIPTS: [Box; 2] = [(300, 300, 180, 400), (520, 300, 180, 400)];

/// A bright table lies around the mat, but the receipts are not printed on the table.
#[rstest]
#[case::large((60, 60, 880, 880), 0.0)]
#[case::tilted((100, 100, 800, 800), 0.05)]
#[case::tilted_more((150, 150, 700, 700), -0.2)]
#[case::folder((230, 200, 540, 600), 0.0)]
#[case::small((280, 280, 440, 440), 0.0)]
#[case::up_to_the_edge((100, 100, 900, 800), 0.0)]
fn receipts_on_a_dark_mat_are_documents(#[case] mat: Box, #[case] slope: f64) {
    let mut canvas = RgbaImage::from_pixel(1000, 1000, PAPER);
    fill_tilted(&mut canvas, mat, slope, DARK);
    for receipt in RECEIPTS {
        fill(&mut canvas, receipt, PAPER);
    }
    let (documents, dropped) = boxes(&canvas);
    assert_eq!(documents, RECEIPTS);
    // The table is not a document, and somebody has to know that it was not read.
    assert_eq!(dropped.too_large, 1);
}

/// They hide each other from the mat on some sides. The one in the middle has narrow shadows all around.
#[test]
fn receipts_side_by_side_on_a_mat_are_documents() {
    let mut canvas = RgbaImage::from_pixel(1000, 1000, PAPER);
    fill(&mut canvas, (100, 100, 800, 800), DARK);
    let places = [
        (0, 0),
        (1, 0),
        (2, 0),
        (0, 1),
        (1, 1),
        (2, 1),
        (0, 2),
        (1, 2),
        (2, 2),
    ];
    let mut receipts = places.map(|(column, row)| (200 + 204 * column, 200 + 204 * row, 200, 200));
    for receipt in receipts {
        fill(&mut canvas, receipt, PAPER);
    }
    receipts.sort_unstable();
    assert_eq!(boxes(&canvas).0, receipts);
}

/// The cells below the head have a wide dark stretch above them, and letters in other cells are in the way.
#[test]
fn the_cells_below_a_dark_head_are_no_documents() {
    let mut canvas = RgbaImage::from_pixel(1000, 1000, PAPER);
    rule_table(&mut canvas, &[(100, 403), (500, 403)]);
    fill(&mut canvas, (100, 190, 803, 60), DARK);
    for row in 0..8 {
        for letter in 0..12 {
            fill(
                &mut canvas,
                (130 + 20 * letter, 275 + 70 * row, 6, 24),
                DARK,
            );
        }
    }
    assert_eq!(boxes(&canvas).0, [(0, 0, 1000, 1000)]);
}

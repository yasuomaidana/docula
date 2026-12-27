use docula_composer::{DroppedRegions, MultiDocumentSegmenter, Segmentation, SegmentationConfig};
use docula_core::DocumentSource;
use docula_preprocess::PageRasterBuffer;
use image::{ImageFormat, Rgba, RgbaImage};
use rstest::{fixture, rstest};

/// Generates a test canvas on a dark gray surface (mimicking a table or desk)
/// with multiple bright rectangular document cards (mimicking receipts or invoices).
#[fixture]
fn make_multi_document_scene(
    #[default(300)] canvas_w: u32,
    #[default(300)] canvas_h: u32,
) -> RgbaImage {
    // Dark background (desk/scanner background)
    let mut canvas = RgbaImage::from_pixel(canvas_w, canvas_h, Rgba([30, 30, 35, 255]));

    // Document 1: Top-Left receipt (e.g. at (20, 20), size 100x140)
    draw_document_card(&mut canvas, 20, 20, 100, 140, 240);

    // Document 2: Top-Right receipt (e.g. at (160, 25), size 90x130)
    draw_document_card(&mut canvas, 160, 25, 90, 130, 230);

    // Document 3: Bottom invoice (e.g. at (80, 180), size 120x90)
    draw_document_card(&mut canvas, 80, 180, 120, 90, 250);

    canvas
}

fn draw_document_card(canvas: &mut RgbaImage, x0: u32, y0: u32, w: u32, h: u32, base_luma: u8) {
    for y in y0..(y0 + h).min(canvas.height()) {
        for x in x0..(x0 + w).min(canvas.width()) {
            let p = canvas.get_pixel_mut(x, y);
            // Simulate document paper texture and printed text lines
            let is_text_line = (y % 14 < 3) && (x > x0 + 10 && x < x0 + w - 10);
            if is_text_line {
                p[0] = 40;
                p[1] = 40;
                p[2] = 40;
            } else {
                p[0] = base_luma;
                p[1] = base_luma;
                p[2] = base_luma;
            }
            p[3] = 255;
        }
    }
}

#[rstest]
fn test_segment_multi_documents_spatial_order_and_identity(
    #[from(make_multi_document_scene)]
    #[with(300, 300)]
    canvas: RgbaImage,
) {
    let buffer = PageRasterBuffer::new(0, canvas, 300).unwrap();

    let config = SegmentationConfig {
        min_area_ratio: 0.04,
        max_area_ratio: 0.80,
        target_dpi: 300,
        scan_optical_codes: false,
        preprocess_subdocs: false,
        luminance_threshold: 100,
        ..Default::default()
    };

    let segmenter = MultiDocumentSegmenter::new(config);
    let Segmentation {
        documents: subdocs,
        dropped,
        joined,
    } = segmenter
        .segment_from_buffer(&buffer)
        .expect("Multi-document segmentation must succeed");

    assert_eq!(dropped, DroppedRegions::default());
    assert!(joined.is_empty(), "{joined:?}");
    assert_eq!(
        subdocs.len(),
        3,
        "Should extract exactly 3 sub-documents from the scene"
    );

    // Verify spatial reading order: row 0 (top receipts) followed by row 1 (bottom receipt)
    for (expected_idx, subdoc) in subdocs.iter().enumerate() {
        assert_eq!(subdoc.identity.reading_order_index, expected_idx);
        assert!(
            subdoc
                .identity
                .instance_id
                .starts_with(&format!("subdoc-{expected_idx}-"))
        );
        assert_eq!(subdoc.identity.content_digest.len(), 64);
        assert!(subdoc.width > 50);
        assert!(subdoc.height > 50);
        assert!(subdoc.detection_confidence > 0.0);
    }

    // Verify DocumentSource conversion
    let src = subdocs[0]
        .to_source(ImageFormat::Png)
        .expect("to_source must succeed");
    assert!(src.is_image());
}

#[test]
fn test_segment_single_isolated_document() {
    let mut canvas = RgbaImage::from_pixel(200, 200, Rgba([20, 20, 20, 255]));
    draw_document_card(&mut canvas, 40, 40, 120, 120, 245);

    let segmenter = MultiDocumentSegmenter::new(SegmentationConfig {
        min_area_ratio: 0.05,
        luminance_threshold: 100,
        preprocess_subdocs: true,
        ..Default::default()
    });

    let Segmentation {
        documents: subdocs,
        dropped,
        joined,
    } = segmenter
        .segment_from_rgba(&canvas, 300)
        .expect("Single isolated document segmentation must succeed");

    assert_eq!(dropped, DroppedRegions::default());
    assert!(joined.is_empty(), "{joined:?}");
    assert_eq!(subdocs.len(), 1);
    let doc = &subdocs[0];
    assert_eq!(doc.identity.reading_order_index, 0);
    assert!(doc.width >= 100 && doc.width <= 130);
    assert!(doc.height >= 100 && doc.height <= 130);
}

#[test]
fn test_segment_fallback_to_canvas_when_no_subdocs_detected() {
    // Pure white canvas with no dark background
    let canvas = RgbaImage::from_pixel(150, 150, Rgba([255, 255, 255, 255]));

    let segmenter = MultiDocumentSegmenter::new(SegmentationConfig {
        min_area_ratio: 0.05,
        max_area_ratio: 0.90, // Canvas itself exceeds 0.90
        luminance_threshold: 128,
        ..Default::default()
    });

    let Segmentation {
        documents: subdocs,
        dropped,
        joined,
    } = segmenter
        .segment_from_rgba(&canvas, 300)
        .expect("Fallback segmentation must succeed");

    // Falls back gracefully to treating the full canvas as a single document instance
    // and nothing is lost with it
    assert_eq!(dropped, DroppedRegions::default());
    assert!(joined.is_empty(), "{joined:?}");
    assert_eq!(subdocs.len(), 1);
    assert_eq!(subdocs[0].width, 150);
    assert_eq!(subdocs[0].height, 150);
    assert_eq!(subdocs[0].identity.reading_order_index, 0);
}

#[rstest]
fn test_segment_from_document_source(
    #[from(make_multi_document_scene)]
    #[with(300, 300)]
    canvas: RgbaImage,
) {
    let mut png_bytes = Vec::new();
    canvas
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .unwrap();

    let source = DocumentSource::from_image_bytes(png_bytes, Some("png"));
    let segmenter = MultiDocumentSegmenter::new(SegmentationConfig {
        min_area_ratio: 0.04,
        luminance_threshold: 100,
        ..Default::default()
    });

    let Segmentation {
        documents: subdocs,
        dropped,
        joined,
    } = segmenter
        .segment_from_source(&source)
        .expect("Segment from DocumentSource must succeed");

    assert_eq!((subdocs.len(), dropped.total()), (3, 0));
    assert!(joined.is_empty(), "{joined:?}");
}

/// Cuts a dark photo of 1000 x 1000 pixels with these bright cards `(x, y, width, height)` on it.
fn segment_cards(cards: &[(u32, u32, u32, u32)], config: SegmentationConfig) -> Segmentation {
    let mut canvas = RgbaImage::from_pixel(1000, 1000, Rgba([30, 30, 35, 255]));
    for &(x, y, width, height) in cards {
        draw_document_card(&mut canvas, x, y, width, height, 240);
    }
    MultiDocumentSegmenter::new(SegmentationConfig {
        scan_optical_codes: false,
        preprocess_subdocs: false,
        ..config
    })
    .segment_from_rgba(&canvas, 300)
    .expect("segmentation")
}

#[rstest]
#[case::one_to_eight((600, 50, 110, 880))]
#[case::one_to_fifteen((600, 50, 60, 900))]
#[case::one_to_twenty_four((600, 10, 40, 960))]
#[case::lying_on_its_side((50, 800, 900, 60))]
fn a_long_receipt_is_kept_beside_a_normal_one(#[case] long: (u32, u32, u32, u32)) {
    let normal = (100, 100, 300, 500);
    let segmentation = segment_cards(&[normal, long], SegmentationConfig::default());
    let sizes: Vec<_> = segmentation
        .documents
        .iter()
        .map(|document| (document.width, document.height))
        .collect();
    assert_eq!(sizes.len(), 2, "{sizes:?}");
    assert!(sizes.contains(&(300, 500)) && sizes.contains(&(long.2, long.3)));
    assert_eq!(segmentation.dropped, DroppedRegions::default());
}

#[rstest]
#[case::small(
    &[(100, 100, 300, 500), (600, 100, 60, 60), (800, 100, 50, 80)],
    SegmentationConfig::default(),
    DroppedRegions { too_small: 2, largest: Some((50, 80)), ..Default::default() },
    ["2 regions were left out: they are too small", "the largest has 50 x 80 pixels"]
)]
#[case::narrow(
    &[(100, 100, 300, 500), (600, 10, 30, 980)],
    SegmentationConfig::default(),
    DroppedRegions { wrong_shape: 1, largest: Some((30, 980)), ..Default::default() },
    ["1 region was left out: it is too narrow or too flat for a document, or a long strip without text", "the largest has 30 x 980 pixels"]
)]
fn dropped_regions_are_counted_with_the_reason(
    #[case] cards: &[(u32, u32, u32, u32)],
    #[case] config: SegmentationConfig,
    #[case] dropped: DroppedRegions,
    #[case] reasons: [&str; 2],
) {
    let segmentation = segment_cards(cards, config);
    assert_eq!(segmentation.documents.len(), 1);
    assert_eq!(segmentation.dropped, dropped);
    assert_eq!(segmentation.dropped.reasons(), reasons);
}

/// A bright table is no document. A page is one, however large it is.
#[rstest]
#[case::blank(false, 1)]
#[case::printed(true, 2)]
fn a_large_region_is_kept_if_it_is_printed(#[case] is_printed: bool, #[case] documents: usize) {
    let mut canvas = RgbaImage::from_pixel(1000, 1000, Rgba([30, 30, 35, 255]));
    draw_document_card(&mut canvas, 100, 800, 300, 150, 240);
    if is_printed {
        draw_document_card(&mut canvas, 0, 0, 1000, 700, 240);
    } else {
        let table = RgbaImage::from_pixel(1000, 700, Rgba([240; 4]));
        image::imageops::replace(&mut canvas, &table, 0, 0);
    }
    let config = SegmentationConfig {
        max_area_ratio: 0.5,
        ..Default::default()
    };
    let segmentation = MultiDocumentSegmenter::new(config)
        .segment_from_rgba(&canvas, 300)
        .expect("segmentation");
    assert_eq!(segmentation.documents.len(), documents);
    let reasons = segmentation.dropped.reasons();
    let expected = [
        "1 region was left out: it covers almost the whole picture",
        "the largest has 1000 x 700 pixels",
    ];
    assert_eq!(
        reasons,
        if is_printed {
            &expected[..0]
        } else {
            &expected
        }
    );
}

#[test]
fn more_documents_than_the_limit_are_counted() {
    let cards: Vec<_> = (0..35)
        .map(|i| (10 + 140 * (i % 7), 10 + 190 * (i / 7), 120, 170))
        .collect();
    let segmentation = segment_cards(&cards, SegmentationConfig::default());
    assert_eq!(segmentation.documents.len(), 32);
    assert_eq!(segmentation.dropped.over_limit, 3);
    assert_eq!(segmentation.dropped.total(), 3);
    assert_eq!(
        segmentation.dropped.reasons(),
        [
            "3 regions were left out: only the 32 largest are kept",
            "the largest has 120 x 170 pixels"
        ]
    );
}

/// Dust, and what lies within a document that was kept, is no loss.
#[test]
fn specks_and_parts_of_a_kept_document_are_not_counted() {
    let mut canvas = RgbaImage::from_pixel(1000, 1000, Rgba([30, 30, 35, 255]));
    draw_document_card(&mut canvas, 100, 100, 300, 500, 240);
    // A white field in a dark frame, printed on the document.
    draw_document_card(&mut canvas, 150, 200, 100, 100, 20);
    draw_document_card(&mut canvas, 160, 210, 80, 80, 240);
    canvas.put_pixel(700, 700, Rgba([255; 4]));
    let segmentation = MultiDocumentSegmenter::default()
        .segment_from_rgba(&canvas, 300)
        .expect("segmentation");
    assert_eq!(segmentation.documents.len(), 1);
    assert_eq!(segmentation.dropped, DroppedRegions::default());
}

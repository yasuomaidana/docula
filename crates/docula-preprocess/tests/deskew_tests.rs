//! The skew estimate on drawn pages with a known tilt and on the real fixtures.

use docula_preprocess::{AdaptiveBinarizeFilter, HoughDeskewFilter, ImageFilter};
use image::{Rgba, RgbaImage};
use oxipix::imgproc::warp::warp_affine;
use rstest::rstest;
use std::path::Path;

const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);

/// Turns a page clockwise around its centre, on white.
fn turned(page: &RgbaImage, degrees: f32) -> RgbaImage {
    let (width, height) = page.dimensions();
    let (sin, cos) = (-degrees).to_radians().sin_cos();
    let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
    let source = [
        cos,
        -sin,
        cx - cos * cx + sin * cy,
        sin,
        cos,
        cy - sin * cx - cos * cy,
    ];
    let mut page = warp_affine(page, &source, (width, height));
    for pixel in page.pixels_mut().filter(|p| p[3] == 0) {
        *pixel = WHITE;
    }
    page
}

/// Rulings two pixels high, 40 apart.
fn ruled_page(size: u32) -> RgbaImage {
    RgbaImage::from_fn(size, size, |x, y| {
        let inside = (40..size - 40).contains(&x) && (50..size - 50).contains(&y);
        if inside && y % 40 < 2 {
            Rgba([0, 0, 0, 255])
        } else {
            WHITE
        }
    })
}

/// A page full of small print: rows of blocks in the size of letters, with gaps between words and holes in the letters.
/// It has as much ink along its diagonals as along its rows.
fn printed_page() -> RgbaImage {
    let mut state = 7u32;
    let mut random = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    let mut page = RgbaImage::from_pixel(620, 877, WHITE);
    for top in (30..840).step_by(11) {
        for left in (30..585).step_by(6) {
            if random() % 6 == 0 {
                continue;
            }
            for (x, y) in (0..35).map(|i| (left + i % 5, top + i / 5)) {
                if random() % 10 < 6 {
                    page.put_pixel(x, y, Rgba([20, 20, 20, 255]));
                }
            }
        }
    }
    page
}

fn fixture(name: &str) -> RgbaImage {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    image::open(dir.join(name)).expect("fixture").to_rgba8()
}

fn skew(page: &RgbaImage) -> Option<f32> {
    HoughDeskewFilter::new()
        .detect_skew_angle(page)
        .expect("detection")
}

/// The estimate, for a page that has one.
fn found_skew(page: &RgbaImage) -> f32 {
    skew(page).expect("a page of text has a direction")
}

#[rstest]
#[case::level(0.0)]
#[case::slight(3.0)]
#[case::right(15.0)]
#[case::left(-30.0)]
#[case::steep(40.0)]
fn finds_the_tilt_of_a_drawn_page(
    #[values(ruled_page(600), printed_page())] page: RgbaImage,
    #[case] degrees: f32,
) {
    let mut page = turned(&page, degrees);
    let found = found_skew(&page);
    assert!((found - degrees).abs() <= 0.5, "found {found}");

    HoughDeskewFilter::new().apply(&mut page).expect("deskew");
    let residual = found_skew(&page);
    assert!(
        residual.abs() <= 0.5,
        "{residual} left after the correction"
    );
}

/// Digital pages and a level scan. Solid blocks in them used to be taken for lines at 12 to 45 degrees.
#[rstest]
fn an_upright_document_stays_upright(
    #[values(
        "invoice_example.png",
        "sample_qr_bill.png",
        "sample_document.jpg",
        "sample_receipt.png",
        "ocr/recibo-sintetico.png"
    )]
    name: &str,
) {
    let found = found_skew(&fixture(name));
    assert!(found.abs() <= 0.5, "found {found}");
}

#[rstest]
fn a_tilted_document_is_levelled(
    #[values(
        "invoice_example.png",
        "receipt.png",
        "sample_document.jpg",
        "ocr/recibo-sintetico.png"
    )]
    name: &str,
    #[values(-20.0, 7.0)] degrees: f32,
) {
    let mut page = turned(&fixture(name), degrees);
    let found = found_skew(&page);
    assert!((found - degrees).abs() <= 1.0, "found {found}");

    HoughDeskewFilter::new().apply(&mut page).expect("deskew");
    let residual = found_skew(&page);
    assert!(
        residual.abs() <= 1.0,
        "{residual} left after the correction"
    );
}

/// Otsu's level of a black and white page is 0, and no pixel is darker than that.
#[test]
fn a_black_and_white_page_has_a_tilt_too() {
    let mut page = turned(&printed_page(), 6.0);
    AdaptiveBinarizeFilter::otsu()
        .apply(&mut page)
        .expect("binarize");
    let found = found_skew(&page);
    assert!((found - 6.0).abs() <= 0.5, "found {found}");
}

/// Between two whole degrees the rows of very dense print win fewer votes than its diagonals, because the Hough
/// transform counts whole degrees. Such a page may stay tilted, but it must not be turned by 45 degrees.
#[rstest]
fn dense_print_is_never_turned_to_its_diagonal(
    #[values(-25.5, -2.5, 0.5, 2.5, 6.5, 41.5)] degrees: f32,
) {
    let found = skew(&turned(&printed_page(), degrees));
    assert!(
        found.is_none_or(|found| (found - degrees).abs() <= 0.5),
        "found {found:?}"
    );
}

/// The lines of these photographs do not agree on a direction, and a wrong guess would make them unreadable.
#[rstest]
#[case::photograph(fixture("receipt-v2.png"))]
#[case::crumpled_photograph(fixture("receipt-v3.png"))]
#[case::blank(RgbaImage::from_pixel(200, 200, WHITE))]
#[case::lines_and_columns_look_alike(turned(&ruled_page(600), 45.0))]
fn a_doubtful_page_is_left_alone(#[case] page: RgbaImage) {
    assert_eq!(skew(&page), None);
    let mut same = page.clone();
    HoughDeskewFilter::new().apply(&mut same).expect("deskew");
    assert!(same == page, "the page was changed");
}

#[test]
fn a_tilt_beyond_the_limit_is_not_corrected() {
    let page = turned(&ruled_page(600), 15.0);
    let filter = HoughDeskewFilter::new().with_max_angle(10.0);
    assert_eq!(filter.detect_skew_angle(&page).expect("detection"), None);
}

/// A skew below the threshold changes no pixel.
#[test]
fn a_level_page_is_not_resampled() {
    let page = ruled_page(200);
    let mut same = page.clone();
    HoughDeskewFilter::new().apply(&mut same).expect("deskew");
    assert!(same == page, "the page was changed");
}

#[test]
fn an_empty_picture_is_an_error() {
    let error = HoughDeskewFilter::new()
        .detect_skew_angle(&RgbaImage::new(0, 0))
        .unwrap_err();
    assert!(error.to_string().contains("empty"));
}

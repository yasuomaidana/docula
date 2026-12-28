//! The skew estimate on drawn pages with a known tilt and on the real fixtures.

use docula_preprocess::{AdaptiveBinarizeFilter, HoughDeskewFilter, ImageFilter};
use image::{Rgba, RgbaImage};
use oxipix::imgproc::blur::gaussian_blur;
use oxipix::imgproc::warp::warp_affine;
use rstest::rstest;
use std::path::Path;

const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);
const BLACK: Rgba<u8> = Rgba([0, 0, 0, 255]);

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

/// Black where `ink` says so, on white.
fn drawn(width: u32, height: u32, ink: impl Fn(u32, u32) -> bool) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| if ink(x, y) { BLACK } else { WHITE })
}

/// Rulings two pixels high, 40 apart.
fn ruled_page(size: u32) -> RgbaImage {
    drawn(size, size, |x, y| {
        (40..size - 40).contains(&x) && (50..size - 50).contains(&y) && y % 40 < 2
    })
}

/// The same numbers in every run.
fn random_numbers() -> impl FnMut() -> u32 {
    let mut state = 7u32;
    move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    }
}

/// Small letters in cells of 5 by 7, one number per row with the leftmost cell in the highest of five bits.
const LETTERS: [[u8; 7]; 8] = [
    [0, 0, 14, 1, 15, 17, 15],    // a
    [16, 16, 30, 17, 17, 17, 30], // b
    [0, 0, 14, 17, 31, 16, 14],   // e
    [4, 0, 12, 4, 4, 4, 14],      // i
    [12, 4, 4, 4, 4, 4, 14],      // l
    [0, 0, 30, 17, 17, 17, 17],   // n
    [0, 0, 14, 17, 17, 17, 14],   // o
    [8, 8, 28, 8, 8, 9, 6],       // t
];

/// Lines of words in 11 pt, 14 pt apart, with a ragged right edge. `left` and `top` are in points, `letters` is the length
/// of the shortest line.
fn write_lines(
    page: &mut RgbaImage,
    dpi: u32,
    (left, top): (f32, f32),
    lines: u32,
    letters: u32,
    random: &mut impl FnMut() -> u32,
) {
    let points = |pt: f32| pt * dpi as f32 / 72.0;
    // The seven rows of a letter are the 8 pt from its foot to its top; the next letter starts 5.5 pt further on.
    let cell = points(8.0 / 7.0);
    for line in 0..lines {
        for place in 0..letters + random() % 10 {
            let letter = LETTERS[random() as usize % LETTERS.len()];
            if random() % 6 == 0 {
                continue;
            }
            let (left, top) = (
                points(left + 5.5 * place as f32),
                points(top + 14.0 * line as f32),
            );
            let (width, height) = ((4.0 * cell) as u32, (7.0 * cell) as u32);
            for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
                let row = letter[(y as f32 / cell) as usize];
                if row & (16 >> (x as f32 * 1.25 / cell) as u32) != 0 {
                    page.put_pixel(left as u32 + x, top as u32 + y, BLACK);
                }
            }
        }
    }
}

/// An empty letter page.
fn sheet(dpi: u32) -> RgbaImage {
    RgbaImage::from_pixel(dpi * 17 / 2, dpi * 11, WHITE)
}

/// A letter page full of words, with margins of an inch.
fn text_page(dpi: u32) -> RgbaImage {
    let mut page = sheet(dpi);
    write_lines(&mut page, dpi, (72.0, 72.0), 46, 75, &mut random_numbers());
    page
}

/// Columns of words at 150 dpi, each `lower` points lower than the one before it.
fn columns_page(columns: u32, lower: f32) -> RgbaImage {
    let mut page = sheet(150);
    let mut random = random_numbers();
    let width = 540.0 / columns as f32;
    for column in 0..columns {
        let place = (36.0 + width * column as f32, 72.0 + lower * column as f32);
        let letters = (width / 5.5) as u32 - 12;
        write_lines(&mut page, 150, place, 44, letters, &mut random);
    }
    page
}

/// A few lines of words at the foot of a page, and a stamp with a frame and two lines that leans by `degrees`.
fn stamped_page(lines: u32, degrees: f32) -> RgbaImage {
    let mut random = random_numbers();
    let mut stamp = sheet(150);
    for (left, top, right, bottom) in [(500, 400, 1000, 406), (500, 550, 1000, 556)]
        .into_iter()
        .chain([(500, 400, 506, 556), (994, 400, 1000, 556)])
    {
        for (x, y) in (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y))) {
            stamp.put_pixel(x, y, BLACK);
        }
    }
    write_lines(&mut stamp, 150, (250.0, 208.0), 3, 28, &mut random);
    let mut page = turned(&stamp, degrees);
    write_lines(&mut page, 150, (60.0, 470.0), lines, 30, &mut random);
    page
}

/// A table with 26 columns and three rules, at 150 dpi.
fn table_page() -> RgbaImage {
    drawn(1275, 1650, |x, y| {
        let column = (104..=1146).contains(&x) && (x - 104) % 41 < 2 && (110..1525).contains(&y);
        let rule = (104..1146).contains(&x)
            && [110, 190, 1523]
                .iter()
                .any(|top| (*top..top + 2).contains(&y));
        column || rule
    })
}

/// Two axes and eight parallel lines that rise by 17 degrees, at 150 dpi.
fn chart_page() -> RgbaImage {
    drawn(1275, 1650, |x, y| {
        let axis = (x.abs_diff(125) < 2 && (190..1440).contains(&y))
            || (y.abs_diff(1440) < 2 && (125..1146).contains(&x));
        let height = 1440.0 - y as f32 - (x as f32 - 125.0) * 0.306;
        let curve =
            (125..1146).contains(&x) && (0.0..664.0).contains(&height) && height % 83.0 < 2.0;
        axis || curve
    })
}

/// The page as a scanner or a phone gives it: soft edges, light that falls off to one side, and noise.
fn captured(page: &RgbaImage, noise: i32) -> RgbaImage {
    let mut page = gaussian_blur(page, 0.8);
    let width = page.width() as f32;
    let mut random = random_numbers();
    for (x, _, pixel) in page.enumerate_pixels_mut() {
        let light = 0.95 - 0.4 * x as f32 / width;
        // The sum of two numbers: small deviations are more common than large ones.
        let deviation = (random() % 1000 + random() % 1000) as i32 * noise / 1000 - noise;
        for value in &mut pixel.0[..3] {
            *value = ((f32::from(*value) * light) as i32 + deviation).clamp(0, 255) as u8;
        }
    }
    page
}

/// The page in faded print, `level` grey levels darker than grey paper, as a phone sees it. The print fades to half of that
/// towards the foot of the page.
fn faded(page: &RgbaImage, level: f32) -> RgbaImage {
    let height = page.height() as f32;
    let faded = RgbaImage::from_fn(page.width(), page.height(), |x, y| {
        let ink = 1.0 - f32::from(page.get_pixel(x, y).0[0]) / 255.0;
        let grey = 215.0 - level * (1.0 - 0.5 * y as f32 / height) * ink;
        Rgba([grey as u8, grey as u8, grey as u8, 255])
    });
    captured(&faded, 6)
}

/// A till receipt at 150 dpi.
fn till_receipt(lines: u32) -> RgbaImage {
    let mut page = RgbaImage::from_pixel(420, 860, WHITE);
    write_lines(
        &mut page,
        150,
        (24.0, 30.0),
        lines,
        18,
        &mut random_numbers(),
    );
    page
}

/// The sheet leaning by `degrees` on a table that has the grey level `table(x, y)`.
fn on_a_table(sheet: &RgbaImage, degrees: f32, table: impl Fn(u32, u32) -> u8) -> RgbaImage {
    let (width, height) = (sheet.width() + 300, sheet.height() + 200);
    let mut on_clear = RgbaImage::from_pixel(width, height, WHITE);
    let mut place = on_clear.clone();
    image::imageops::replace(&mut on_clear, sheet, 150, 100);
    let black = RgbaImage::from_pixel(sheet.width(), sheet.height(), BLACK);
    image::imageops::replace(&mut place, &black, 150, 100);
    let mut page = turned(&on_clear, degrees);
    let place = turned(&place, degrees);
    for ((x, y, pixel), place) in page.enumerate_pixels_mut().zip(place.pixels()) {
        if place.0[0] > 127 {
            let grey = table(x, y);
            *pixel = Rgba([grey, grey, grey, 255]);
        }
    }
    page
}

/// Stripes of the grey levels `dark` and `light`, 12 pixels from one to the next, that lean by `degrees`.
fn stripes(degrees: f32, dark: u8, light: u8) -> impl Fn(u32, u32) -> u8 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    move |x, y| {
        let across = y as f32 * cos - x as f32 * sin;
        if across.rem_euclid(12.0) < 6.0 {
            dark
        } else {
            light
        }
    }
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

/// Nothing to correct: the page is level or has no clear direction. A page that was turned the wrong way has one.
fn assert_level(page: &RgbaImage) {
    let left = skew(page);
    assert!(left.is_none_or(|tilt| tilt.abs() < 0.11), "{left:?} left");
}

/// The bar for ordinary pages: a tenth of a degree, and nothing left to correct afterwards.
fn assert_levelled(page: &RgbaImage, degrees: f32) {
    let mut page = turned(page, degrees);
    let found = found_skew(&page);
    assert!((found - degrees).abs() < 0.11, "found {found}");

    HoughDeskewFilter::new().apply(&mut page).expect("deskew");
    assert_level(&page);
}

#[rstest]
fn a_full_page_of_text_is_levelled(
    #[values(150, 300)] dpi: u32,
    #[values(0.0, 0.7, 2.5, -7.3)] degrees: f32,
) {
    assert_levelled(&text_page(dpi), degrees);
}

#[rstest]
fn a_steep_page_is_levelled(
    #[values(ruled_page(600), text_page(75))] page: RgbaImage,
    #[values(15.0, -25.5, 43.5)] degrees: f32,
) {
    assert_levelled(&page, degrees);
}

#[rstest]
#[case::scan(8)]
#[case::noisy_scan(30)]
fn a_page_with_noise_and_uneven_light_is_levelled(
    #[case] noise: i32,
    #[values(0.0, 0.7, -7.3)] degrees: f32,
) {
    let page = captured(&turned(&text_page(150), degrees), noise);
    let found = found_skew(&page);
    assert!((found - degrees).abs() < 0.11, "found {found}");
}

#[rstest]
fn faint_print_is_levelled(
    #[values(40.0, 60.0, 80.0)] level: f32,
    #[values(0.7, 2.5, -7.3)] degrees: f32,
) {
    let found = found_skew(&faded(&turned(&text_page(150), degrees), level));
    assert!((found - degrees).abs() < 0.11, "found {found}");
}

/// The range of grey levels in the whole picture is that of the table, not that of the print.
#[rstest]
fn a_faded_receipt_on_a_table_is_levelled(
    #[values(25, 250)] table: u8,
    #[values(1.5, -4.0, 12.0)] degrees: f32,
) {
    let receipt = faded(&till_receipt(24), 60.0);
    let found = found_skew(&on_a_table(&receipt, degrees, |_, _| table));
    assert!((found - degrees).abs() < 0.16, "found {found}");
}

#[rstest]
#[case::text(text_page(150))]
#[case::columns(columns_page(3, 3.0))]
#[case::table_with_many_columns(table_page())]
#[case::chart(chart_page())]
#[case::receipt(till_receipt(24))]
#[case::receipt_on_a_dark_table(on_a_table(&till_receipt(24), 0.0, |_, _| 25))]
#[case::stamp(stamped_page(8, 25.0))]
fn a_level_page_in_faint_print_stays_level(
    #[case] page: RgbaImage,
    #[values(30.0, 50.0, 80.0)] level: f32,
) {
    assert_level(&faded(&page, level));
}

/// The stripes are fainter than the print. Lower thresholds would show them, and there is more of them than of the print.
#[rstest]
#[case::level(0.0, 8.0)]
#[case::level_with_slightly_slanted_stripes(0.0, 1.5)]
#[case::tilted(-6.0, 1.5)]
#[case::tilted_steeply(14.0, -20.0)]
fn dark_print_on_a_striped_table_is_not_taken_for_the_stripes(
    #[case] degrees: f32,
    #[case] lean: f32,
) {
    let page = captured(
        &on_a_table(&till_receipt(8), degrees, stripes(lean, 100, 160)),
        6,
    );
    let found = found_skew(&page);
    assert!((found - degrees).abs() < 0.16, "found {found}");
}

/// Stripes line up in one direction only, print in its rows and in its columns. The second search, which finds these
/// stripes, asks for both.
#[rstest]
fn faint_print_on_a_striped_table_is_not_turned_to_the_stripes(
    #[values(0.0, -6.0)] degrees: f32,
    #[values(1.5, 8.0, -20.0)] lean: f32,
) {
    let receipt = faded(&till_receipt(24), 50.0);
    let found = skew(&on_a_table(&receipt, degrees, stripes(lean, 115, 145)));
    assert!(
        found.is_none_or(|found| (found - degrees).abs() < 0.16),
        "found {found:?}"
    );
}

/// A known limit (DOCULA-82), not a wish: stripes with edges as strong as those of dark print are found by the first
/// search. It cannot tell them from ruled lines, which also show in one direction only. A filter that can may change
/// this test.
#[rstest]
#[case::level(0.0, 1.5)]
#[case::tilted(-6.0, 1.5)]
#[case::steeper_stripes(-6.0, 8.0)]
#[case::stripes_to_the_left(-6.0, -20.0)]
fn strong_stripes_are_taken_for_the_print_when_it_is_faint(
    #[case] degrees: f32,
    #[case] lean: f32,
) {
    let receipt = faded(&till_receipt(24), 50.0);
    let found = found_skew(&on_a_table(&receipt, degrees, stripes(lean, 100, 160)));
    assert!((found - lean).abs() < 0.25, "found {found}");
}

/// The grain of the paper gives a few edges here and there, and by chance some of them lie on one line.
#[rstest]
fn paper_without_print_has_no_direction(
    #[values(200, 400, 900)] size: u32,
    #[values(6, 12, 24)] noise: i32,
) {
    let sheet = RgbaImage::from_pixel(size, size, Rgba([215, 215, 215, 255]));
    assert_eq!(skew(&captured(&sheet, noise)), None);
}

/// Few lines or many, a level page keeps every pixel.
#[rstest]
#[case::text(text_page(150))]
#[case::table_with_many_columns(table_page())]
#[case::chart(chart_page())]
#[case::chart_with_noise(captured(&chart_page(), 8))]
#[case::rulings(ruled_page(200))]
fn a_level_page_is_not_changed(#[case] page: RgbaImage) {
    let mut same = page.clone();
    HoughDeskewFilter::new().apply(&mut same).expect("deskew");
    assert!(same == page, "turned by {:?}", skew(&page));
}

/// A slightly slanted line can join a row of one column with the next row of another. It is longer than both, but it is no
/// row.
#[rstest]
fn columns_with_rows_at_different_heights_stay_level(
    #[values(2, 3)] columns: u32,
    #[values(2.0, 3.0, 5.0)] lower: f32,
) {
    assert_level(&columns_page(columns, lower));
}

#[rstest]
fn tilted_columns_are_levelled(
    #[values(2, 3)] columns: u32,
    #[values(0.7, -1.6, 6.0)] degrees: f32,
) {
    assert_levelled(&columns_page(columns, 3.0), degrees);
}

/// A till receipt is too narrow for columns, and a part of it holds only a few letters of each row.
#[rstest]
fn a_short_receipt_is_levelled(
    #[values(4, 6, 10)] lines: u32,
    #[values(1.5, -4.0, 12.0)] degrees: f32,
) {
    let mut page = RgbaImage::from_pixel(400, 150 + 30 * lines, WHITE);
    write_lines(
        &mut page,
        150,
        (24.0, 30.0),
        lines,
        16,
        &mut random_numbers(),
    );
    assert_levelled(&page, degrees);
}

/// Two short lines are little to go by. They are levelled when they show their tilt, and never turned to another one.
#[rstest]
#[case::clear(12.0, true)]
#[case::doubtful(1.5, false)]
#[case::doubtful_to_the_left(-4.0, false)]
fn a_cutting_with_two_lines_is_not_turned_wrongly(#[case] degrees: f32, #[case] clear: bool) {
    let mut page = RgbaImage::from_pixel(400, 210, WHITE);
    let place = (24.0, 30.0);
    write_lines(&mut page, 150, place, 2, 16, &mut random_numbers());
    let found = skew(&turned(&page, degrees));
    assert!(
        found.map_or(!clear, |found| (found - degrees).abs() < 0.16),
        "found {found:?}"
    );
}

/// The stamp holds more print than the page and has a direction of its own.
#[rstest]
fn a_slanted_stamp_does_not_turn_a_level_page(
    #[values(1, 2, 4, 8)] lines: u32,
    #[values(-12.0, 25.0)] degrees: f32,
) {
    let page = stamped_page(lines, degrees);
    let mut same = page.clone();
    HoughDeskewFilter::new().apply(&mut same).expect("deskew");
    assert!(same == page, "turned by {:?}", skew(&page));
}

/// The edges of the sheet are longer than any line of print on it.
#[rstest]
fn a_sheet_on_a_dark_table_is_levelled(#[values(0.7, -7.3)] degrees: f32) {
    let sheet = fixture("invoice_example.png");
    let (width, height) = (sheet.width() + 300, sheet.height() + 300);
    let mut table = RgbaImage::from_pixel(width, height, Rgba([60, 55, 50, 255]));
    image::imageops::replace(&mut table, &sheet, 150, 150);
    assert_levelled(&table, degrees);
}

#[rstest]
fn a_tilted_table_is_levelled(#[values(0.5, 3.0)] degrees: f32) {
    assert_levelled(&table_page(), degrees);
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
    assert_level(&fixture(name));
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
    // `receipt.png` leans by 0.3 degrees already.
    assert!((found - degrees).abs() < 0.41, "found {found}");

    HoughDeskewFilter::new().apply(&mut page).expect("deskew");
    assert_level(&page);
}

/// Otsu's level of a black and white page is 0, and no pixel is darker than that.
#[rstest]
fn a_black_and_white_page_is_levelled(#[values(0.0, 0.7, 6.0)] degrees: f32) {
    let mut page = turned(&text_page(150), degrees);
    AdaptiveBinarizeFilter::otsu()
        .apply(&mut page)
        .expect("binarize");
    let found = found_skew(&page);
    assert!((found - degrees).abs() < 0.11, "found {found}");
}

/// It is shrunk to look for the tilt.
#[test]
fn a_very_large_picture_is_levelled() {
    let page = drawn(5000, 700, |x, y| {
        (300..4700).contains(&x) && (200..500).contains(&y) && y % 40 < 6
    });
    assert_levelled(&page, 2.5);
}

/// The lines of these photographs do not agree on a direction, and a wrong guess would make them unreadable. One slanted
/// edge is no page.
#[rstest]
#[case::photograph(fixture("receipt-v2.png"))]
#[case::crumpled_photograph(fixture("receipt-v3.png"))]
#[case::one_slanted_edge(turned(&drawn(600, 600, |x, _| x < 300), 10.5))]
#[case::one_pixel(RgbaImage::from_pixel(1, 1, BLACK))]
#[case::thin_strip(drawn(20_000, 3, |x, _| x % 7 < 3))]
#[case::blank(RgbaImage::from_pixel(200, 200, WHITE))]
#[case::lines_and_columns_look_alike(turned(&ruled_page(600), 45.0))]
fn a_doubtful_page_is_left_alone(#[case] page: RgbaImage) {
    assert_eq!(skew(&page), None);
    let mut same = page.clone();
    HoughDeskewFilter::new().apply(&mut same).expect("deskew");
    assert!(same == page, "the page was changed");
}

/// It is 387 pixels wide and leans by 0.3 degrees, which is 2 pixels from one side to the other. Turning it would only
/// soften the letters.
#[test]
fn a_tilt_that_moves_no_row_is_not_corrected() {
    let page = fixture("receipt.png");
    assert!(found_skew(&page) > 0.0);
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

#[test]
fn an_empty_picture_is_an_error() {
    let error = HoughDeskewFilter::new()
        .detect_skew_angle(&RgbaImage::new(0, 0))
        .unwrap_err();
    assert!(error.to_string().contains("empty"));
}

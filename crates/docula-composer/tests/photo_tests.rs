//! Photos of one long receipt as messenger apps send them: 2 to 5 megapixels, partly overexposed, noisy and
//! compressed as JPEG. The receipt is drawn here, so what the joined picture has to show is known.

use docula_composer::{ComposerError, DocumentReconstructor, ReconstructionConfig, StitchMode};
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, Rgba, RgbaImage};
use oxipix::imgproc::blur::box_blur;
use oxipix::imgproc::warp::warp_perspective;
use rstest::rstest;

const PAPER: u8 = 235;
const INK: u8 = 45;
/// A character has this many cells across and down, and one is left free behind it.
const CELLS: (u32, u32) = (5, 7);

type Size = (u32, u32);
/// Maps a pixel of a photo to the paper.
type View = [f64; 9];

/// A number that looks random and is the same for the same input in every run.
fn scramble(a: u32, b: u32) -> u32 {
    let mut bits = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    for factor in [0xC2B2_AE3D, 0x27D4_EB2F] {
        bits = (bits ^ (bits >> 15)).wrapping_mul(factor);
    }
    bits ^ (bits >> 16)
}

/// Prints characters of an invented alphabet of 36: each has a pattern of its own, and equal ones look equal.
fn print(paper: &mut RgbaImage, (left, top): (u32, u32), cell: u32, characters: &[u32]) {
    let ink = Rgba([INK, INK, INK, 255]);
    for (i, character) in characters.iter().enumerate() {
        let left = left + i as u32 * (CELLS.0 + 1) * cell;
        let pattern = u64::from(scramble(*character, 1)) << 32 | u64::from(scramble(*character, 2));
        for at in (0..CELLS.0 * CELLS.1).filter(|at| pattern >> at & 1 == 1) {
            let corner = (left + at % CELLS.0 * cell, top + at / CELLS.0 * cell);
            for (x, y) in (0..cell * cell).map(|i| (corner.0 + i % cell, corner.1 + i / cell)) {
                paper.put_pixel(x, y, ink);
            }
        }
    }
}

/// A receipt for photos of width `width`: a header, and rows with goods on the left and an amount on the right. The
/// rows follow from `shop_day`; the header is always the same.
fn receipt(width: u32, height: u32, shop_day: u32) -> RgbaImage {
    let mut paper = RgbaImage::from_pixel(width, height, Rgba([PAPER, PAPER, PAPER, 255]));
    let cell = width / 400;
    let pitch = 13 * cell;
    let margin = width / 10;
    for (row, top) in (pitch..height - pitch).step_by(pitch as usize).enumerate() {
        let row = row as u32;
        let source = if row < 5 { 0 } else { shop_day };
        let of_row = |i: u32| scramble(source * 1000 + row, i);
        let goods: Vec<u32> = (0..8 + of_row(0) % 9).map(|i| of_row(i + 1) % 36).collect();
        let amount: Vec<u32> = (0..5).map(|i| of_row(i + 40) % 10).collect();
        print(&mut paper, (margin, top), cell, &goods);
        let right = width - margin - 5 * (CELLS.0 + 1) * cell;
        print(&mut paper, (right, top), cell, &amount);
    }
    box_blur(&paper, 1)
}

/// A photo of the paper. The light grows to the right until the paper there is overexposed and loses its noise.
fn photo(paper: &RgbaImage, view: &View, (width, height): Size, seed: u32) -> RgbaImage {
    let mut photo = warp_perspective(paper, &view.map(|v| v as f32), (width, height));
    for (x, y, pixel) in photo.enumerate_pixels_mut() {
        let light = 0.75 + 0.6 * f64::from(x) / f64::from(width);
        let four = scramble(x + seed * width, y).to_le_bytes();
        let noise = four.iter().map(|b| f64::from(*b) - 127.5).sum::<f64>() / 147.0 * 4.0;
        let value = (f64::from(pixel[0]) * light + noise)
            .round()
            .clamp(0.0, 255.0) as u8;
        *pixel = Rgba([value, value, value, 255]);
    }
    let mut jpeg = Vec::new();
    let rgb = DynamicImage::ImageRgba8(photo).into_rgb8();
    let encoder = JpegEncoder::new_with_quality(&mut jpeg, 85);
    rgb.write_with_encoder(encoder).expect("JPEG");
    image::load_from_memory(&jpeg).expect("JPEG").into_rgba8()
}

/// The upper part straight from above, and the next one a little turned and leaning, with a third in common.
fn views((width, height): Size) -> [View; 2] {
    let (w, h) = (f64::from(width), f64::from(height));
    let (left, slope) = (0.05 * w, 0.03);
    let below = 0.67 * h;
    [
        [1.0, 0.0, left, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        [
            1.0,
            -slope,
            left + slope * h / 2.0,
            slope,
            1.0,
            below,
            0.01 / w,
            0.01 / h,
            1.0,
        ],
    ]
}

fn join(photos: &[RgbaImage]) -> Result<RgbaImage, ComposerError> {
    let config = ReconstructionConfig {
        stitch_mode: StitchMode::PlanarHomography,
        ..Default::default()
    };
    let joined = DocumentReconstructor::new(config).reconstruct_from_rgba(photos, 300)?;
    assert!(joined.alignments.is_empty(), "joined as strips");
    Ok(joined.buffer.image)
}

/// How alike two pictures are over the rows `rows` of the paper, from -1 to 1, whatever their light.
fn likeness(
    paper: &RgbaImage,
    joined: &RgbaImage,
    rows: std::ops::Range<u32>,
    moved: (i64, i64),
) -> f64 {
    let margin = paper.width() / 10;
    let points = rows.step_by(4).flat_map(|y| {
        (margin..paper.width() - margin)
            .step_by(4)
            .map(move |x| (x, y))
    });
    let mut sums = [0.0; 6];
    for (x, y) in points {
        let at = (
            (i64::from(x) + moved.0) as u32,
            (i64::from(y) + moved.1) as u32,
        );
        let (a, b) = (
            f64::from(paper.get_pixel(x, y)[0]),
            f64::from(joined.get_pixel(at.0, at.1)[0]),
        );
        for (sum, value) in sums.iter_mut().zip([1.0, a, b, a * a, b * b, a * b]) {
            *sum += value;
        }
    }
    let [n, a, b, aa, bb, ab] = sums;
    (n * ab - a * b) / ((n * aa - a * a) * (n * bb - b * b)).sqrt()
}

#[rstest]
#[case::two_megapixels((1200, 1600))]
#[case::three_megapixels((1500, 2000))]
#[case::five_megapixels((1944, 2592))]
fn photos_from_a_messenger_are_joined(#[case] size: Size) {
    let (width, height) = size;
    let paper = receipt(width * 11 / 10, height * 19 / 10, 1);
    let views = views(size);
    let photos = [
        photo(&paper, &views[0], size, 1),
        photo(&paper, &views[1], size, 2),
    ];
    let joined = join(&photos).expect("one receipt");

    // The first photo gives the plane. The second one sticks out on the left where its lower left corner is.
    let place = |x: f64, y: f64| {
        let v = &views[1];
        let scale = v[6] * x + v[7] * y + v[8];
        let on_paper = (v[0] * x + v[1] * y + v[2], v[3] * x + v[4] * y + v[5]);
        (on_paper.0 / scale - views[0][2], on_paper.1 / scale)
    };
    let (w, h) = (f64::from(width - 1), f64::from(height - 1));
    let corners = [place(0.0, 0.0), place(w, 0.0), place(0.0, h), place(w, h)];
    let left = corners
        .iter()
        .fold(0.0, |least: f64, corner| least.min(corner.0))
        .round();
    let bottom = corners
        .iter()
        .fold(h, |most: f64, corner| most.max(corner.1));
    assert!(
        (f64::from(joined.height()) - bottom).abs() < 6.0,
        "{:?}, not {bottom}",
        joined.dimensions()
    );

    let shift = -(views[0][2] + left) as i64;
    let both = height * 7 / 10..height * 9 / 10;
    let second_only = height * 11 / 10..height * 15 / 10;
    // The rows lie where they are on the paper, and are as clear as in a single photo.
    let alone = likeness(&paper, &photos[0], both.clone(), (-(views[0][2] as i64), 0));
    for rows in [both, second_only] {
        let at = |(x, y)| likeness(&paper, &joined, rows.clone(), (shift + x, y));
        let moves = (-2..=2).flat_map(|x| (-2..=2).map(move |y| (x, y)));
        let best = moves.max_by(|a, b| at(*a).total_cmp(&at(*b)));
        let (x, y) = best.expect("moves");
        assert!(
            x.abs() <= 1 && y.abs() <= 1,
            "rows {rows:?} are off by {x}, {y}"
        );
        let in_place = at((0, 0));
        assert!(
            in_place > alone - 0.05,
            "rows {rows:?}: {in_place}, alone {alone}"
        );
    }
}

/// Receipts of one shop have the same header, and other rows below it.
#[rstest]
#[case::another_day(2, 0)]
#[case::rows_that_do_not_follow(1, 1)]
fn photos_that_do_not_belong_together_are_refused(#[case] shop_day: u32, #[case] skipped: u32) {
    let size = (1200, 1600);
    let papers = [1, shop_day].map(|day| receipt(1320, 4800, day));
    let [first, mut second] = views(size);
    // Far enough down that the photos have no row in common.
    second[5] += f64::from(skipped * 1200);
    let photos = [
        photo(&papers[0], &first, size, 1),
        photo(&papers[1], &second, size, 2),
    ];
    let result = join(&photos);
    assert!(
        matches!(result, Err(ComposerError::AlignmentFailed(_))),
        "{:?}",
        result.map(|p| p.dimensions())
    );
}

/// The header is the same in both, and nothing else.
#[test]
fn two_receipts_of_one_shop_are_refused() {
    let size = (1200, 1600);
    let first = views(size)[0];
    let photos = [1, 2].map(|day| photo(&receipt(1320, 2400, day), &first, size, day));
    let result = join(&photos);
    assert!(
        matches!(result, Err(ComposerError::AlignmentFailed(_))),
        "{:?}",
        result.map(|p| p.dimensions())
    );
}

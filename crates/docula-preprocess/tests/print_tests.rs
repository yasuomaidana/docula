//! Lines of print are found without reading them.

use docula_preprocess::{is_one_colour, lines_of_large_print, lines_of_print};
use image::{GrayImage, Luma, imageops::rotate90};
use rstest::rstest;

/// Light paper with `rows` rows of strokes, 40 pixels apart. Each row has `strokes` of 3 by 12 pixels, 8 pixels apart.
fn print(rows: u32, strokes: u32) -> GrayImage {
    GrayImage::from_fn(400, 240, |x, y| {
        let is_row = y % 40 >= 20 && y % 40 < 32 && y / 40 < rows;
        let is_stroke = x >= 20 && (x - 20) / 8 < strokes && (x - 20) % 8 < 3;
        Luma([if is_row && is_stroke { 20 } else { 240 }])
    })
}

#[rstest]
#[case::nothing(0, 0, 0)]
#[case::one_line(1, 40, 1)]
#[case::five_lines(5, 40, 5)]
#[case::a_short_word(1, 3, 0)]
fn each_line_is_found_once(
    #[case] rows: u32,
    #[case] strokes: u32,
    #[case] expected: usize,
    #[values(true, false)] is_upright: bool,
) {
    let picture = print(rows, strokes);
    let picture = if is_upright {
        picture
    } else {
        rotate90(&picture)
    };
    let lines = lines_of_print(&picture, 150);
    assert_eq!(lines.len(), expected, "{lines:?}");
    for line in lines {
        assert_eq!(line.height, 12);
        assert!((25.0..28.0).contains(&line.aspect()), "{line:?}");
    }
}

/// The edges of dark paper and the rules of a table stand close to the ends of the lines, and do not join them.
#[rstest]
fn upright_edges_do_not_join_the_lines(#[values(true, false)] is_upright: bool) {
    let mut picture = print(5, 40);
    for (x, y) in (0..240).flat_map(|y| [(10, y), (176, y), (345, y)]) {
        picture.put_pixel(x, y, Luma([20]));
    }
    let picture = if is_upright {
        picture
    } else {
        rotate90(&picture)
    };
    let lines = lines_of_print(&picture, 150);
    assert_eq!(lines.len(), 5, "{lines:?}");
}

/// The gaps are wider than a blank between words.
#[test]
fn columns_are_lines_of_their_own() {
    let picture = GrayImage::from_fn(400, 60, |x, y| {
        let is_print = (20..32).contains(&y) && x % 200 >= 20 && x % 200 < 150 && x % 8 < 3;
        Luma([if is_print { 20 } else { 240 }])
    });
    assert_eq!(lines_of_print(&picture, 150).len(), 2);
}

#[rstest]
#[case::white(|_, _| 255, true)]
#[case::nearly(|x, _| 250 + (x % 5) as u8, true)]
#[case::a_dot(|x, y| if (x, y) == (3, 4) { 200 } else { 255 }, false)]
fn one_colour_has_nothing_to_see(#[case] level: fn(u32, u32) -> u8, #[case] expected: bool) {
    let picture = GrayImage::from_fn(20, 20, |x, y| Luma([level(x, y)]));
    assert_eq!(is_one_colour(&picture), expected);
}

#[rstest]
#[case::black_on_white(20, 240)]
#[case::dark_photo(30, 90)]
#[case::faded(215, 250)]
fn print_is_found_whatever_its_contrast(#[case] dark: u8, #[case] light: u8) {
    let mut picture = print(5, 40);
    for pixel in picture.pixels_mut() {
        pixel[0] = if pixel[0] < 100 { dark } else { light };
    }
    let lines = lines_of_print(&picture, 150);
    assert_eq!(lines.len(), 5, "{lines:?}");
    assert_eq!((lines[1].area.x, lines[1].area.y), (19, 60));
}

/// Dashes across a receipt that is tilted by three degrees. OCR reads nothing there.
#[test]
fn a_tilted_row_of_dashes_is_no_print() {
    let mut picture = GrayImage::from_pixel(500, 120, Luma([240]));
    for x in (40..460).filter(|x| x % 12 < 8) {
        for y in 0..3 {
            picture.put_pixel(x, 40 + x / 20 + y, Luma([30]));
        }
    }
    assert_eq!(lines_of_print(&picture, 150), []);
}

/// Strokes as high and as far apart as those of "UUU" in 32 points.
#[test]
fn letters_of_a_headline_are_found_when_they_are_asked_for() {
    let mut picture = GrayImage::from_pixel(500, 160, Luma([240]));
    for (x, y) in (40..400).flat_map(|x| (50..100).map(move |y| (x, y))) {
        if x % 35 < 6 {
            picture.put_pixel(x, y, Luma([30]));
        }
    }
    assert_eq!(lines_of_print(&picture, 150), []);
    assert_eq!(lines_of_large_print(&picture, 150).len(), 1);
}

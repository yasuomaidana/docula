//! Letters that are drawn as shapes, ten units high.
#![allow(dead_code)]

/// The shapes of a digit, a point, or the "T" of "Total".
fn shape(letter: char) -> &'static str {
    match letter {
        '0' => {
            "3 0 m 5 0 6 2 6 5 c 6 8 5 10 3 10 c 1 10 0 8 0 5 c 0 2 1 0 3 0 c h 3 1.5 m 2 1.5 1.5 3 1.5 5 c 1.5 7 2 8.5 3 8.5 c 4 8.5 4.5 7 4.5 5 c 4.5 3 4 1.5 3 1.5 c h"
        }
        '1' => {
            "2.5 0 m 4 0 l 4 10 l 3 10 l 2.5 8.5 1.5 7.8 0.5 7.5 c 0.5 6 l 1.3 6.2 2 6.6 2.5 7.2 c h"
        }
        '2' => {
            "0 0 m 6 0 l 6 1.5 l 2 1.5 l 6 4 6 10 3 10 c 1 10 0 9 0 7 c 1.5 7 l 1.5 9 4 9 4 7 c 4 5 0 3 0 0 c h"
        }
        '5' => {
            "0 2 m 0 1 1 0 3 0 c 7 0 7 6 3 6 c 2 6 l 2 8.5 l 5.5 8.5 l 5.5 10 l 0.5 10 l 0.5 4.5 l 2.5 4.5 l 5 4.5 5 1.5 3 1.5 c 2 1.5 1.5 2 1.5 2 c h"
        }
        '7' => "0 10 m 6 10 l 6 8.8 l 2.5 0 l 1 0 l 4.4 8.5 l 0 8.5 l h",
        'T' => "3 0 m 4 0 l 4 9 l 7 9 l 7 10 l 0 10 l 0 9 l 3 9 l h",
        '.' => "0 0 m 1.5 0 l 1.5 1.5 l 0 1.5 l h",
        other => panic!("no shape for {other:?}"),
    }
}

/// `text` with its lower left corner at `(x, y)`, in letters of `size` points. Each is painted by `paint`.
pub fn outlined(text: &str, (x, y): (f32, f32), size: f32, paint: &str) -> String {
    let scale = size / 10.0;
    let mut content = format!("q {scale} 0 0 {scale} {x} {y} cm ");
    for letter in text.chars() {
        let width = if letter == '.' { 3 } else { 7 };
        content += &format!("{} {paint} 1 0 0 1 {width} 0 cm ", shape(letter));
    }
    content + "Q "
}

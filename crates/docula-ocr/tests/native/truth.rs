//! Hand-checked transcripts (`tests/fixtures/ocr`) and the comparison of a page with one.

use docula_ocr::native::{OcrLine, OcrPage};
use image::{Rgb, RgbImage};
use std::path::PathBuf;

pub fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

pub fn picture(name: &str) -> RgbImage {
    let path = fixtures().join(name);
    image::open(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .to_rgb8()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Text,
    Field,
    Unreadable,
}

#[derive(Clone)]
pub struct Row {
    pub kind: Kind,
    ends: [(f32, f32); 2],
    pub text: String,
}

/// Reads the transcript `tests/fixtures/ocr/<name>.tsv`.
pub fn transcript(name: &str) -> Vec<Row> {
    let path = fixtures().join("ocr").join(format!("{name}.tsv"));
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let cells: Vec<&str> = line.split('\t').collect();
            let number = |i: usize| cells[i].parse::<f32>().expect("coordinate");
            Row {
                kind: match cells[0] {
                    "=" => Kind::Text,
                    "*" => Kind::Field,
                    "?" => Kind::Unreadable,
                    other => panic!("unknown kind {other}"),
                },
                ends: [(number(1), number(2)), (number(3), number(4))],
                text: cells[5].to_string(),
            }
        })
        .collect()
}

/// Turns a picture and its transcript clockwise around the centre, on a larger dark canvas.
pub fn turn(image: &RgbImage, rows: &[Row], degrees: f32) -> (RgbImage, Vec<Row>) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (w, h) = (image.width() as f32, image.height() as f32);
    let (tw, th) = (
        (w * cos.abs() + h * sin.abs()).ceil(),
        (w * sin.abs() + h * cos.abs()).ceil(),
    );
    let turned = RgbImage::from_fn(tw as u32, th as u32, |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - tw / 2.0, y as f32 + 0.5 - th / 2.0);
        let (sx, sy) = (
            dx * cos + dy * sin + w / 2.0 - 0.5,
            dy * cos - dx * sin + h / 2.0 - 0.5,
        );
        let inside = (0.0..=w - 1.0).contains(&sx) && (0.0..=h - 1.0).contains(&sy);
        inside
            .then(|| image::imageops::interpolate_bilinear(image, sx, sy))
            .flatten()
            .unwrap_or(Rgb([60, 55, 50]))
    });
    let place = |(x, y): (f32, f32)| {
        let (dx, dy) = (x - w / 2.0, y - h / 2.0);
        (
            dx * cos - dy * sin + tw / 2.0,
            dx * sin + dy * cos + th / 2.0,
        )
    };
    let rows = rows
        .iter()
        .map(|row| Row {
            ends: row.ends.map(place),
            ..row.clone()
        })
        .collect();
    (turned, rows)
}

/// What the transcript says about one line that was read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Right,
    Wrong,
    /// The line lies on a row that a person cannot read.
    Unjudged,
}

/// Agreement of a page with its transcript.
#[derive(Default)]
pub struct Score {
    pub errors: usize,
    pub characters: usize,
    pub fields_read: usize,
    pub fields: usize,
    /// Every line that was read, with what a person says about it.
    pub lines: Vec<(Verdict, OcrLine)>,
    /// Characters read on rows that a person cannot read. No error rate covers them.
    pub unjudged: usize,
    pub mistakes: Vec<String>,
}

impl Score {
    /// Assigns each line to the nearest transcript row, joins them from left to right, and counts edits.
    pub fn of(page: &OcrPage, rows: &[Row]) -> Self {
        let mut found: Vec<Vec<&OcrLine>> = vec![Vec::new(); rows.len()];
        for line in &page.lines {
            let nearest = (0..rows.len())
                .min_by(|a, b| rows[*a].distance(line).total_cmp(&rows[*b].distance(line)))
                .expect("transcript");
            found[nearest].push(line);
        }
        let mut score = Self::default();
        for (row, mut lines) in rows.iter().zip(found) {
            lines.sort_by(|a, b| a.quad.center().0.total_cmp(&b.quad.center().0));
            score.add(row, &lines);
        }
        score
    }

    fn add(&mut self, row: &Row, lines: &[&OcrLine]) {
        let expected = compact(&row.text);
        if row.kind == Kind::Unreadable {
            for line in lines {
                self.unjudged += compact(&line.text).chars().count();
                self.lines.push((Verdict::Unjudged, (*line).clone()));
            }
            return;
        }
        let texts: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
        for (right, line) in whole_words(&row.text, &texts).into_iter().zip(lines) {
            let verdict = if right {
                Verdict::Right
            } else {
                Verdict::Wrong
            };
            self.lines.push((verdict, (*line).clone()));
        }
        let read = texts.join(" ");
        let errors = edit_distance(&read, &row.text);
        self.errors += errors;
        self.characters += row.text.chars().count();
        if row.kind == Kind::Field {
            self.fields += 1;
            self.fields_read += usize::from(compact(&read) == expected);
        }
        if errors > 0 {
            self.mistakes
                .push(format!("{:?} read as {read:?}", row.text));
        }
    }

    /// Character error rate in percent.
    pub fn error_rate(&self) -> f32 {
        100.0 * self.errors as f32 / self.characters as f32
    }
}

impl Row {
    /// Distance to the centre of a line; height counts more, because rows are long and close together.
    fn distance(&self, line: &OcrLine) -> f32 {
        let (x, y) = line.quad.center();
        let [(x0, y0), (x1, y1)] = self.ends;
        let (dx, dy) = (x1 - x0, y1 - y0);
        let along = ((x - x0) * dx + (y - y0) * dy) / (dx * dx + dy * dy).max(1.0);
        let along = along.clamp(0.0, 1.0);
        (x - x0 - along * dx).abs() * 0.5 + (y - y0 - along * dy).abs() * 3.0
    }
}

/// For each of the `lines` read on a row, from left to right, whether it is right: it holds whole words of the
/// row, and no word next to it is missing. "2,50" is not right for "12,50", nor "234,50" for "1 234,50".
/// Spaces are not compared.
pub fn whole_words(row: &str, lines: &[&str]) -> Vec<bool> {
    let words: Vec<&str> = row.split_whitespace().collect();
    let mut next = 0;
    let places: Vec<Option<(usize, usize)>> = lines
        .iter()
        .map(|line| {
            let line = compact(line);
            let place = (next..words.len())
                .flat_map(|from| (from + 1..=words.len()).map(move |to| (from, to)))
                .find(|(from, to)| words[*from..*to].concat() == line)?;
            next = place.1;
            Some(place)
        })
        .collect();
    // A misread neighbour accounts for the words beside a line; without a neighbour they are missing.
    let ends_at = |i: usize| places[i].map(|(_, to)| to);
    let starts_at = |i: usize| places[i].map(|(from, _)| from);
    (0..lines.len())
        .map(|i| {
            let Some((from, to)) = places[i] else {
                return false;
            };
            let before = if i == 0 { Some(0) } else { ends_at(i - 1) };
            let after = if i + 1 == lines.len() {
                Some(words.len())
            } else {
                starts_at(i + 1)
            };
            before.is_none_or(|end| end == from) && after.is_none_or(|start| start == to)
        })
        .collect()
}

fn compact(text: &str) -> String {
    text.split_whitespace().collect()
}

pub fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut costs: Vec<usize> = (0..=b.len()).collect();
    for (i, from) in a.chars().enumerate() {
        let mut diagonal = costs[0];
        costs[0] = i + 1;
        for (j, to) in b.iter().enumerate() {
            let substituted = diagonal + usize::from(from != *to);
            diagonal = costs[j + 1];
            costs[j + 1] = substituted.min(costs[j] + 1).min(diagonal + 1);
        }
    }
    costs[b.len()]
}

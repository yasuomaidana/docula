//! Tells the printed text of a page from the grain of a table: letters stand in lines.

/// `(x, y, width, height)`.
pub(crate) type Bounds = (u32, u32, u32, u32);

/// A page has this many lines of text, and at least a quarter of all its print is in them. In noise some spots stand in a
/// line by chance.
const MIN_LINES: usize = 5;
const MIN_SHARE: usize = 4;
const MIN_LETTERS: usize = 6;
/// Lower spots are noise.
const MIN_HEIGHT: u32 = 4;
/// Of the height of a letter: how wide a gap to the next one can be, and how much higher or lower that can stand.
const MAX_GAP: f64 = 0.7;
const MAX_STEP: f64 = 0.35;
/// The widths of letters differ by at least this share of their mean. The dots of a cloth are all the same.
const MIN_VARIATION: f64 = 0.15;

/// Whether these spots are mostly lines of text. Only lines for which `is_counted` is true for the first letter count.
pub(crate) fn are_text(
    spots: impl Iterator<Item = Bounds>,
    is_counted: impl Fn(Bounds) -> bool,
) -> bool {
    let mut spots: Vec<_> = spots.filter(|spot| spot.3 >= MIN_HEIGHT).collect();
    spots.sort_unstable();
    let lines: Vec<_> = lines(&spots)
        .into_iter()
        .filter(|line| is_counted(line[0]) && is_text(line))
        .collect();
    lines.len() >= MIN_LINES && MIN_SHARE * lines.iter().map(Vec::len).sum::<usize>() >= spots.len()
}

/// Joins spots of about the same height beside each other. They come from left to right.
fn lines(spots: &[Bounds]) -> Vec<Vec<Bounds>> {
    let bottom = spots.iter().map(|spot| spot.1 + spot.3).max().unwrap_or(0);
    // The line that ends last at each height of the picture.
    let mut last_at = vec![None; bottom as usize + 1];
    let mut lines: Vec<Vec<Bounds>> = Vec::new();
    for spot in spots {
        let middle = spot.1 + spot.3 / 2;
        let step = (MAX_STEP * f64::from(spot.3)) as u32;
        let near = middle.saturating_sub(step)..=(middle + step).min(bottom);
        let follows = |number: &usize| {
            let end = lines[*number][lines[*number].len() - 1];
            let gap = f64::from(spot.0) - f64::from(end.0 + end.2);
            let is_as_high = 2 * end.3 > spot.3 && 2 * spot.3 > end.3;
            is_as_high && gap > -1.0 && gap < MAX_GAP * f64::from(end.3.max(spot.3))
        };
        let number = near.filter_map(|at| last_at[at as usize]).find(follows);
        let number = number.unwrap_or_else(|| {
            lines.push(Vec::new());
            lines.len() - 1
        });
        lines[number].push(*spot);
        last_at[middle as usize] = Some(number);
    }
    lines
}

fn is_text(line: &[Bounds]) -> bool {
    let count = line.len() as f64;
    let mean = line.iter().map(|spot| f64::from(spot.2)).sum::<f64>() / count;
    let squares = line.iter().map(|spot| (f64::from(spot.2) - mean).powi(2));
    line.len() >= MIN_LETTERS && (squares.sum::<f64>() / count).sqrt() >= MIN_VARIATION * mean
}

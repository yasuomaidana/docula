//! Whether the page has text where an annotation has some. A form that was filled in and then flattened holds its
//! values on the page, and sometimes still in its fields.

use super::super::geometry::Rect;
use super::super::text::Run;

/// What is already known at the place of a run.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Held {
    Nothing,
    /// The same text.
    Same,
    /// Other text; what a reader sees there is not known.
    Other,
}

/// Looks for the text of `run` among those at its place, and for a text that is just the same in the area `around` it.
/// If it is there and `is_disputed`, so is the text found.
pub(super) fn find<'k>(
    run: &Run,
    around: Rect,
    known: impl Iterator<Item = &'k mut Run>,
    is_disputed: bool,
) -> Held {
    let overlaps =
        |area: Rect, other: &Run| other.area.has_centre_of(area) || area.has_centre_of(other.area);
    let mut known: Vec<_> = known
        .filter(|other| overlaps(around, other) || overlaps(run.area, other))
        .collect();
    let own = words([run]);
    let is_near = |other: &&&mut Run| overlaps(run.area, other);
    let near = words(known.iter().filter(is_near).map(|other| &**other));
    let is_same = |words: &[&str]| words.concat() == own.concat();
    let is_known = is_same(&near)
        || near.windows(own.len().max(1)).any(|part| part == own)
        || is_same(&words(known.iter().map(|other| &**other)))
        || known.iter().any(|other| words([&**other]) == own);
    if is_known && !own.is_empty() && run.unread == 0 {
        for other in &mut known {
            other.is_doubtful |= is_disputed;
        }
        return Held::Same;
    }
    // A line of dots or underscores is there to write on, and a check box may stand in the text beside it.
    let is_line = |text: &str| text.contains("__") || text.contains("...");
    let is_text = |text: &str| text.contains(char::is_alphanumeric) && !is_line(text);
    let mut near = known.iter().filter(is_near);
    if is_text(&run.text) && near.any(|other| is_text(&other.text)) {
        Held::Other
    } else {
        Held::Nothing
    }
}

fn words<'r>(runs: impl IntoIterator<Item = &'r Run>) -> Vec<&'r str> {
    let texts = runs.into_iter().map(|run| run.text.as_str());
    texts.flat_map(str::split_whitespace).collect()
}

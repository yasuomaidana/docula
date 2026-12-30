//! Whether the page has text where an annotation has some. A form that was filled in and then flattened holds its
//! values on the page, and sometimes still in its fields.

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

/// Looks for the text of `run` among those at its place. If it is there and `is_disputed`, so is the text found.
pub(super) fn find<'k>(
    run: &Run,
    known: impl Iterator<Item = &'k mut Run>,
    is_disputed: bool,
) -> Held {
    let is_here =
        |other: &&mut Run| other.area.has_centre_of(run.area) || run.area.has_centre_of(other.area);
    let here: Vec<_> = known.filter(is_here).collect();
    if here.is_empty() {
        return Held::Nothing;
    }
    let words: Vec<&str> = here
        .iter()
        .flat_map(|run| run.text.split_whitespace())
        .collect();
    let own: Vec<&str> = run.text.split_whitespace().collect();
    let is_same = !own.is_empty()
        && run.unread == 0
        && (words.windows(own.len()).any(|part| part == own) || words.concat() == own.concat());
    if is_same {
        for other in here {
            other.is_doubtful |= is_disputed;
        }
        return Held::Same;
    }
    // A line of dots or underscores is there to write on, and a check box may stand in the text beside it.
    let is_line = |text: &str| text.contains("__") || text.contains("...");
    let is_text = |text: &str| text.contains(char::is_alphanumeric) && !is_line(text);
    if run.text.contains(char::is_alphanumeric) && here.iter().any(|other| is_text(&other.text)) {
        Held::Other
    } else {
        Held::Nothing
    }
}

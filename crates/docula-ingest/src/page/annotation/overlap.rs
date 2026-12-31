//! Whether the page has text where an annotation has some. A form that was filled in and then flattened holds its
//! values on the page, and sometimes still in its fields.
//!
//! Equal text alone says nothing: a printed line can have the word "No" beside the field that says "No". Only words that
//! stand in the place of the annotation count.

use super::super::budget::Budget;
use super::super::geometry::Rect;
use super::super::text::Run;
use super::evidence::letters;
use docula_core::Doubt;

/// What it costs to compare a run with another one at its place, and what each byte of that one costs.
const RUN_COST: usize = 16;
const CHARACTER_COST: usize = 4;

/// What is already known at the place of a run.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Held {
    Nothing,
    /// The same text.
    Same,
    /// Other text; what a reader sees there is not known.
    Other,
}

/// Where the text of a run is looked for.
pub(super) struct Place<'v> {
    /// The run was painted, so its own place is known. Else it can stand anywhere in the annotation, which has this area
    /// and all of these letters.
    pub estimate: Option<(Rect, &'v str)>,
    /// The file states something else than what the run shows. If the page holds the run, that text is in doubt too.
    pub is_disputed: bool,
}

/// A word that is known, with its run.
struct Word<'k> {
    run: usize,
    text: &'k str,
    area: Rect,
}

/// Looks for the text of `run` among the words at its place. `None` if that asks for too much work.
pub(super) fn find<'k>(
    run: &Run,
    place: &Place,
    known: impl Iterator<Item = &'k mut Run>,
    budget: &mut Budget,
) -> Option<Held> {
    let around = place.estimate.map_or(run.area, |(area, _)| area);
    let mut known: Vec<_> = known
        .filter(|other| other.area.touches(around) || other.area.touches(run.area))
        .collect();
    let costs = known
        .iter()
        .map(|other| RUN_COST + CHARACTER_COST * other.text.len());
    if !budget.spend(costs.sum()) {
        return None;
    }
    let near = words_in(&known, run.area);
    // Nobody reads hidden text on the page, so it does not stand for the run.
    let seen = |words: &[Word<'_>]| -> Vec<String> {
        let words = words.iter().filter(|word| known[word.run].is_visible);
        let words = words.filter(|word| !is_line(word.text));
        words.map(|word| letters([word.text])).collect()
    };
    let own: Vec<_> = run.text.split_whitespace().map(|w| letters([w])).collect();
    let near_seen = seen(&near);
    let has_all = near_seen.concat() == own.concat();
    let (is_held, is_similar) = match place.estimate {
        None => (
            has_all || near_seen.windows(own.len().max(1)).any(|part| part == own),
            false,
        ),
        Some((area, value)) => {
            let is_whole_run = |other: &&mut Run| {
                other.is_visible && letters([other.text.as_str()]) == own.concat()
            };
            let is_whole_value = seen(&words_in(&known, area)).concat() == value;
            (has_all || is_whole_value, known.iter().any(is_whole_run))
        }
    };
    if is_held && !own.is_empty() && run.unread == 0 {
        let holders: Vec<_> = near.iter().map(|word| word.run).collect();
        // Print beside the line to write on is not what somebody filled in, even if it is the same word.
        let is_print = place
            .estimate
            .is_some_and(|(area, _)| has_word_beside_line(&words_in(&known, area)));
        if is_print {
            return Some(Held::Other);
        }
        for holder in holders {
            if place.is_disputed {
                known[holder].distrust(Doubt::DisputedValue);
            }
        }
        return Some(Held::Same);
    }
    let is_text = |text: &str| text.contains(char::is_alphanumeric) && !is_line(text);
    let is_beside_text = near.iter().any(|word| is_text(word.text));
    let is_other = is_text(&run.text) && (is_beside_text || is_similar);
    Some(if is_other { Held::Other } else { Held::Nothing })
}

fn words_in<'k>(known: &'k [&mut Run], area: Rect) -> Vec<Word<'k>> {
    let is_in = |word: Rect| word.has_centre_of(area) || area.has_centre_of(word);
    let words = known.iter().enumerate().flat_map(|(run, known)| {
        let words = known.words();
        words.map(move |(text, area)| Word { run, text, area })
    });
    words.filter(|word| is_in(word.area)).collect()
}

/// Whether there is a line to write on, and a word that does not stand on one.
fn has_word_beside_line(words: &[Word<'_>]) -> bool {
    let (lines, words): (Vec<_>, Vec<_>) = words.iter().partition(|word| is_line(word.text));
    let is_on_line = |word: &&Word| lines.iter().any(|line| line.area.is_under(word.area));
    !lines.is_empty() && !words.iter().all(is_on_line)
}

/// Whether this is a line of dots or underscores to write on.
fn is_line(text: &str) -> bool {
    text.contains("__") || text.contains("...")
}

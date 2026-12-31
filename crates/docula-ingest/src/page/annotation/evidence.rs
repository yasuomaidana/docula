//! Compares what an annotation shows with what the file states about it.
//!
//! The page shows the appearance, so that is what is read. When the value says something else, one of them is out of
//! date, and only a person can tell which: the text is in doubt.

use super::super::geometry::Rect;
use super::super::text::{Run, is_blank};
use super::amount::is_same_number;
use super::place::Place;
use docula_core::Doubt;
use unicode_normalization::UnicodeNormalization;

/// Stands for text that cannot be read.
pub(super) const UNREAD: &str = "\u{FFFD}";

/// What an appearance shows.
pub(in crate::page) struct Drawing {
    pub runs: Vec<Run>,
    pub has_picture: bool,
    pub is_complete: bool,
}

impl Drawing {
    /// Shows nothing.
    pub const fn blank() -> Self {
        Self {
            runs: Vec::new(),
            has_picture: false,
            is_complete: true,
        }
    }

    /// Cannot be drawn.
    pub fn unread() -> Self {
        Self {
            is_complete: false,
            ..Self::blank()
        }
    }
}

/// Whether text is in the picture of the page, which is made from the appearances.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum InPicture {
    Yes,
    /// It is, but the file states something else.
    Disputed,
    No,
}

/// A piece of text from an annotation.
pub(super) struct Note {
    pub run: Run,
    pub in_picture: InPicture,
}

impl Note {
    pub const fn shown(run: Run) -> Self {
        let in_picture = InPicture::Yes;
        Self { run, in_picture }
    }

    /// Stands for something at `place` that cannot be read.
    pub fn unread(place: Place) -> Self {
        Self::shown(Run::unread(place.middle()))
    }

    /// Stands for text at `place` that is on the page and that somebody wants removed.
    pub fn marked_for_removal(place: Place) -> Self {
        Self::shown(Run::mark(place.middle(), Doubt::MarkedForRemoval))
    }

    fn disputed(run: Run) -> Self {
        let in_picture = InPicture::Disputed;
        Self { run, in_picture }.in_doubt(true, Doubt::DisputedValue)
    }

    /// The picture of the page does not show it.
    pub fn undrawn(self) -> Self {
        let in_picture = InPicture::No;
        Self { in_picture, ..self }
    }

    pub fn in_doubt(mut self, is_doubtful: bool, cause: Doubt) -> Self {
        if is_doubtful {
            self.run.distrust(cause);
        }
        self
    }
}

/// What the file states about an annotation.
pub(super) struct Evidence {
    /// `None` if it states nothing, not even that there is no text.
    pub stated: Option<String>,
    pub is_single_line: bool,
    /// A viewer does not show the appearance, but the value.
    pub is_redrawn: bool,
    pub place: Place,
}

impl Evidence {
    /// The text of the annotation. `drawing` is `None` if the file leaves the appearance to the viewer.
    pub fn compare(self, drawing: Option<Drawing>) -> Vec<Note> {
        let is_drawn = drawing.is_some();
        let Drawing {
            runs, is_complete, ..
        } = drawing.unwrap_or(Drawing::blank());
        let shown = letters(runs.iter().map(|run| run.text.as_str()));
        let mut notes = match &self.stated {
            Some(text) if has_text(text) => {
                if letters([text.as_str()]) == shown {
                    return self.agreed(text, runs);
                }
                let is_number = |run: &Run| is_same_number(text, &run.text);
                if is_complete && matches!(runs.as_slice(), [run] if is_number(run)) {
                    return runs.into_iter().map(Note::shown).collect();
                }
                if self.is_redrawn || shown.is_empty() || shown.contains(UNREAD) {
                    // The value is certain where a viewer has only the value to go by.
                    let is_certain = shown.is_empty() && (self.is_redrawn || !is_drawn);
                    return lines(text, self.place, self.is_single_line)
                        .map(|run| {
                            Note::shown(run)
                                .undrawn()
                                .in_doubt(!is_certain, Doubt::DisputedValue)
                        })
                        .collect();
                }
                runs.into_iter().map(Note::disputed).collect()
            }
            // The value was cleared, and the appearance was not; or a viewer shows no value where there is none.
            stated if stated.is_some() || self.is_redrawn => {
                runs.into_iter().map(Note::disputed).collect()
            }
            _ => runs.into_iter().map(Note::shown).collect::<Vec<_>>(),
        };
        notes.extend((!is_complete).then(|| Note::unread(self.place)));
        notes
    }

    /// Both hold the same letters. The value also tells where a word or number ends: the digits in the cells of a
    /// form stand as far apart as numbers do.
    fn agreed(&self, text: &str, runs: Vec<Run>) -> Vec<Note> {
        let words =
            |text: &str| -> Vec<String> { text.split_whitespace().map(Into::into).collect() };
        let is_visible = runs.iter().all(|run| run.is_visible);
        if self.is_single_line {
            let areas = runs.iter().map(|run| run.area);
            let area = areas.reduce(Rect::union).unwrap_or(self.place.middle());
            let run = Run::of_text(&words(text).join(" "), area);
            return vec![Note::shown(run).in_doubt(!is_visible, Doubt::HiddenText)];
        }
        let shown: Vec<_> = runs.iter().flat_map(|run| words(&run.text)).collect();
        let is_same = shown == words(text);
        let notes = runs.into_iter().map(Note::shown);
        notes
            .map(|note| note.in_doubt(!is_same, Doubt::DisputedValue))
            .collect()
    }
}

/// What somebody wrote about the page. The page does not show it, so it is always in doubt.
pub(super) fn comment(text: &str, place: Place) -> impl Iterator<Item = Note> {
    lines(text, place, false).map(|run| Note::shown(run).undrawn().in_doubt(true, Doubt::Comment))
}

/// The lines of a text that has no appearance, each with the height of a line.
fn lines(text: &str, place: Place, is_in_middle: bool) -> impl Iterator<Item = Run> {
    let rows: Vec<&str> = text.trim_end().split('\n').collect();
    let count = rows.len();
    let runs = rows
        .into_iter()
        .enumerate()
        .filter(|(_, row)| has_text(row));
    runs.map(move |(i, row)| Run::of_text(row, place.line(i, count, is_in_middle)))
        .collect::<Vec<_>>()
        .into_iter()
}

pub(super) fn has_text(text: &str) -> bool {
    !text.chars().all(is_blank)
}

/// All characters that show something, without the blanks between them. A letter and its accent are one character.
pub(super) fn letters<'t>(texts: impl IntoIterator<Item = &'t str>) -> String {
    let characters = texts.into_iter().flat_map(str::chars);
    let letters: String = characters.filter(|c| !is_blank(*c)).collect();
    if letters.is_ascii() {
        return letters;
    }
    letters.nfc().collect()
}

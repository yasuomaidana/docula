//! A run is a piece of text in one line without a jump.

use super::super::geometry::Rect;
use super::spacing::{End, Joint, Spacing, Start};

const UNREAD: &str = "\u{FFFD}";
/// Runs whose baselines are at most this far apart, in parts of the page, are looked at as one line.
const LINE_STEP: f32 = 0.0005;

/// Text in one line without a jump.
#[derive(Clone, Debug)]
pub(crate) struct Run {
    /// Holds U+FFFD for each code that has no known character.
    pub text: String,
    pub(in crate::page) area: Rect,
    /// Where the words start in `text`, and where each stands on the page.
    words: Vec<(usize, Rect)>,
    /// Whether a reader of the page can see it.
    pub is_visible: bool,
    /// Characters that are not blank, known or not.
    pub characters: usize,
    /// How many of them are not known.
    pub unread: usize,
    /// Two digits are placed so that they can be of one number or of two.
    pub is_doubtful: bool,
    /// The first character, and the last one. A run without them stands for text that was not read.
    pub(super) ends: Option<(Start, End)>,
}

impl Run {
    pub(super) fn new(area: Rect, is_visible: bool) -> Self {
        Self {
            text: String::new(),
            area,
            words: Vec::new(),
            is_visible,
            characters: 0,
            unread: 0,
            is_doubtful: false,
            ends: None,
        }
    }

    /// Stands for what was not read of a page.
    pub(in crate::page) fn of_unread_rest() -> Self {
        Self::unread(Rect::FOOT)
    }

    /// Stands for something in `area` that was not read.
    pub(in crate::page) fn unread(area: Rect) -> Self {
        Self::of_text(UNREAD, area)
    }

    /// Text that is not painted, but stated in the file; U+FFFD stands for a character that is not known.
    pub(in crate::page) fn of_text(text: &str, area: Rect) -> Self {
        let mut run = Self::new(area, true);
        for part in text.trim().split_inclusive(|_| true) {
            run.push(Some(part).filter(|part| *part != UNREAD), area);
        }
        run
    }

    pub(super) fn push(&mut self, text: Option<&str>, area: Rect) {
        self.area = self.area.union(area);
        let start = self.text.len();
        let text_before = self.text.chars().next_back();
        self.text.push_str(text.unwrap_or(UNREAD));
        let visible = text.map_or(1, |text| text.chars().filter(|c| !is_blank(*c)).count());
        self.characters += visible;
        self.unread += usize::from(text.is_none());
        match self.words.last_mut() {
            _ if visible == 0 => {}
            Some((_, word)) if !text_before.is_none_or(char::is_whitespace) => {
                *word = word.union(area);
            }
            _ => self.words.push((start, area)),
        }
    }

    /// The words, each with its place on the page.
    pub(in crate::page) fn words(&self) -> impl Iterator<Item = (&str, Rect)> {
        let ends = self.words.iter().skip(1).map(|(start, _)| *start);
        let ends = ends.chain(std::iter::once(self.text.len()));
        let words = self.words.iter().zip(ends);
        words.flat_map(|((start, area), end)| {
            let texts = self.text[*start..end].split_whitespace();
            texts.map(|text| (text, *area))
        })
    }

    pub fn bounding_box(&self) -> docula_core::BoundingBox {
        self.area.bounding_box()
    }

    fn origin(&self) -> Option<(f32, f32)> {
        self.ends.map(|(start, _)| start.place.origin())
    }

    /// Takes in `next` if nothing is between them, else gives it back.
    fn join(&mut self, mut next: Self) -> Option<Self> {
        let (Some((_, end)), Some((start, next_end))) = (&mut self.ends, next.ends) else {
            return Some(next);
        };
        let spacing = Spacing::between(end, &start);
        if spacing.is_doubtful {
            self.is_doubtful = true;
            next.is_doubtful = true;
        }
        if spacing.joint != Joint::Joined || self.is_visible != next.is_visible {
            return Some(next);
        }
        *end = next_end;
        let mut words = next.words.into_iter();
        if let (Some((_, last)), Some((_, first))) = (self.words.last_mut(), words.next()) {
            *last = last.union(first);
        }
        let length = self.text.len();
        self.words
            .extend(words.map(|(start, area)| (length + start, area)));
        self.text += &next.text;
        self.area = self.area.union(next.area);
        self.characters += next.characters;
        self.unread += next.unread;
        self.is_doubtful |= next.is_doubtful;
        None
    }
}

/// Whether a character shows nothing.
pub(in crate::page) fn is_blank(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(
            c,
            '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}'
        )
}

/// Joins runs that touch although they were not painted one after the other. The others keep their order.
pub(in crate::page) fn join_touching(runs: Vec<Run>) -> Vec<Run> {
    let mut runs: Vec<_> = runs.into_iter().enumerate().collect();
    // Runs without an origin come last.
    let origin = |(_, run): &(usize, Run)| run.origin().unwrap_or((f32::INFINITY, f32::INFINITY));
    runs.sort_by(|a, b| origin(a).1.total_cmp(&origin(b).1));
    for line in runs.chunk_by_mut(|a, b| origin(b).1 - origin(a).1 <= LINE_STEP) {
        line.sort_by(|a, b| origin(a).0.total_cmp(&origin(b).0));
    }

    let mut joined: Vec<(usize, Run)> = Vec::with_capacity(runs.len());
    for (place, run) in runs {
        let rest = match joined.last_mut() {
            Some((first, last)) => {
                let rest = last.join(run);
                if rest.is_none() {
                    *first = place.min(*first);
                }
                rest
            }
            None => Some(run),
        };
        joined.extend(rest.map(|run| (place, run)));
    }
    joined.sort_by_key(|(place, _)| *place);
    joined.into_iter().map(|(_, run)| run).collect()
}

//! A run is a piece of text in one line without a jump.

use super::super::geometry::Rect;
use super::spacing::{BASELINE, End, Joint, Spacing, Start, made_gap};
use super::torn::may_go_on;
use super::{ASCENT, DESCENT};
use docula_core::Doubt;

const UNREAD: &str = "\u{FFFD}";
/// Runs whose baselines are at most this far apart, in parts of the page, are looked at as one line. With larger
/// characters it is as far as the characters of a word may differ in height.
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
    /// Whether an opaque picture was painted over it. One that is clipped to another shape than a rectangle can still leave
    /// it visible.
    pub is_covered: bool,
    /// Characters that are not blank, known or not.
    pub characters: usize,
    /// How many of them are not known.
    pub unread: usize,
    /// Why a person has to look at it. A character that is not known goes before all other causes.
    pub doubt: Option<Doubt>,
    /// Where a blank between digits stands in `text` for a gap on the page, and how wide the gap is.
    pub(super) made_blanks: Vec<(usize, f32)>,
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
            is_covered: false,
            characters: 0,
            unread: 0,
            doubt: None,
            made_blanks: Vec::new(),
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

    /// Stands for something in `area` that a person has to look at because of `doubt`.
    pub(in crate::page) fn mark(area: Rect, doubt: Doubt) -> Self {
        Self {
            doubt: Some(doubt),
            ..Self::unread(area)
        }
    }

    /// Text that is not painted, but stated in the file; U+FFFD stands for a character that is not known.
    pub(in crate::page) fn of_text(text: &str, area: Rect) -> Self {
        let mut run = Self::new(area, true);
        for part in text.trim().split_inclusive(|_| true) {
            run.push(Some(part).filter(|part| *part != UNREAD), area);
        }
        run
    }

    /// A person has to look at it. An earlier cause stays.
    pub(in crate::page) fn distrust(&mut self, doubt: Doubt) {
        self.doubt.get_or_insert(doubt);
    }

    pub(super) fn push(&mut self, text: Option<&str>, area: Rect) {
        self.area = self.area.union(area);
        let start = self.text.len();
        let text_before = self.text.chars().next_back();
        self.text.push_str(text.unwrap_or(UNREAD));
        let visible = text.map_or(1, |text| text.chars().filter(|c| !is_blank(*c)).count());
        self.characters += visible;
        if text.is_none() {
            self.unread += 1;
            self.doubt = Some(Doubt::UnreadableText);
        }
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

    /// Whether it goes neither along nor up or down the page.
    pub(in crate::page) fn is_slanted(&self) -> bool {
        self.ends.is_some_and(|(start, _)| start.place.is_slanted())
    }

    /// Boxes of about one letter each that hold a slanted run together. Its own upright box is much larger than it.
    pub(in crate::page) fn boxes_along(&self) -> Vec<Rect> {
        /// Enough for a line that goes from corner to corner in small letters.
        const MOST: usize = 200;
        let along = self.ends.and_then(|(start, end)| {
            let (length, _) = end.ink.then(start.place.inverse()?).origin();
            Some((start.place, length.max(0.0).ceil() as usize))
        });
        let Some((place, letters @ ..=MOST)) = along else {
            return vec![self.area];
        };
        let letter =
            |i: usize| Rect::enclosing(place, (i as f32, -DESCENT), (i as f32 + 1.0, ASCENT));
        (0..letters.max(1)).map(letter).collect()
    }

    pub fn bounding_box(&self) -> docula_core::BoundingBox {
        self.area.bounding_box()
    }

    fn origin(&self) -> Option<(f32, f32)> {
        self.ends.map(|(start, _)| start.place.origin())
    }

    /// How far the baseline of `next` may be from the one of this run in a line.
    fn line_step(&self, next: &Self) -> f32 {
        let height = |run: &Self| {
            run.ends
                .map_or(0.0, |(start, _)| start.place.height_of_point())
        };
        LINE_STEP.max(BASELINE * height(self).min(height(next)))
    }

    /// Whether a number that is broken by a gap within this run may be one.
    fn has_torn_number(&self) -> bool {
        self.made_blanks.iter().any(|(place, gap)| {
            let (before, after) = self.text.split_at(*place);
            may_go_on(before, after.trim_start(), *gap)
        })
    }

    /// Whether a number at the end of this run may go on in `next`. `behind` stands further to the right.
    fn is_torn_from(&self, next: &Self, behind: Option<&Self>) -> bool {
        let (Some((_, end)), Some((start, _))) = (&self.ends, &next.ends) else {
            return false;
        };
        made_gap(end, start).is_some_and(|gap| {
            let behind = behind.map_or("", |behind| &behind.text);
            may_go_on(&self.text, &format!("{} {behind}", next.text), gap)
        })
    }

    /// Takes in `next` if nothing is between them, else gives it back.
    fn join(&mut self, mut next: Self) -> Option<Self> {
        let (Some((_, end)), Some((start, next_end))) = (&mut self.ends, next.ends) else {
            return Some(next);
        };
        let spacing = Spacing::between(end, &start);
        if spacing.is_doubtful {
            self.doubt.get_or_insert(Doubt::UncertainSpacing);
            next.distrust(Doubt::UncertainSpacing);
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
        let moved = next.made_blanks.into_iter();
        self.made_blanks
            .extend(moved.map(|(place, gap)| (length + place, gap)));
        self.text += &next.text;
        self.area = self.area.union(next.area);
        self.characters += next.characters;
        self.unread += next.unread;
        self.doubt = if next.unread > 0 {
            next.doubt
        } else {
            self.doubt.or(next.doubt)
        };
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

/// Joins runs that touch although they were not painted one after the other. The others keep their order. Marks the
/// parts of a number that are too far apart to be joined.
pub(in crate::page) fn join_touching(runs: Vec<Run>) -> Vec<Run> {
    let mut runs: Vec<_> = runs.into_iter().enumerate().collect();
    // Runs without an origin come last.
    let origin = |(_, run): &(usize, Run)| run.origin().unwrap_or((f32::INFINITY, f32::INFINITY));
    runs.sort_by(|a, b| origin(a).1.total_cmp(&origin(b).1));
    for line in runs.chunk_by_mut(|a, b| origin(b).1 - origin(a).1 <= a.1.line_step(&b.1)) {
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
    mark_torn_numbers(&mut joined);
    joined.sort_by_key(|(place, _)| *place);
    joined.into_iter().map(|(_, run)| run).collect()
}

/// `runs` stand in the order of their lines, from left to right.
fn mark_torn_numbers(runs: &mut [(usize, Run)]) {
    for (_, run) in &mut *runs {
        if run.has_torn_number() {
            run.distrust(Doubt::AmountInParts);
        }
    }
    for i in 1..runs.len() {
        let behind = runs.get(i + 1).map(|(_, run)| run);
        if runs[i - 1].1.is_torn_from(&runs[i].1, behind) {
            runs[i - 1].1.distrust(Doubt::AmountInParts);
            runs[i].1.distrust(Doubt::AmountInParts);
        }
    }
}

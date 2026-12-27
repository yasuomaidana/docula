//! Puts the strings of a page together to runs of text, each with its place.
//!
//! A string that follows another one without a move belongs to the same run. In a `TJ` array numbers move the next
//! string; many PDF writers make the blanks between words, and even the columns of a table, this way.

use super::font::Font;
use super::geometry::{Matrix, Rect};
use super::lookup::{number, numbers};
use lopdf::Object;
use std::rc::Rc;

/// From this move on, in parts of the font size, a blank stands between two strings of a `TJ` array. Kerning stays
/// below about 0.12 and the blank of a narrow font is about 0.2 wide.
const WORD_GAP: f32 = 0.18;
/// From this move on, forward or back, the next string is a run of its own, as in another column.
const COLUMN_GAP: f32 = 1.0;
/// A blank of less than this, in parts of the font size, is not seen: word spacing can take its width away.
const MIN_BLANK: f32 = 0.1;
/// Text of this rendering mode is neither filled nor stroked.
const INVISIBLE: f32 = 3.0;
/// How far characters reach below and above the baseline, in parts of the font size.
const DESCENT: f32 = 0.2;
const ASCENT: f32 = 1.0;
const UNREAD: &str = "\u{FFFD}";

/// Text in one line without a jump.
#[derive(Clone, Debug)]
pub(crate) struct Run {
    /// Holds U+FFFD for each code that has no known character.
    pub text: String,
    pub(super) area: Rect,
    /// Whether a reader of the page can see it.
    pub is_visible: bool,
    /// Characters that are not blank, known or not.
    pub characters: usize,
    /// How many of them are not known.
    pub unread: usize,
}

impl Run {
    pub(super) fn new(area: Rect, is_visible: bool) -> Self {
        Self {
            text: String::new(),
            area,
            is_visible,
            characters: 0,
            unread: 0,
        }
    }

    pub(super) fn push(&mut self, text: Option<&str>, area: Rect) {
        self.area = self.area.union(area);
        self.text.push_str(text.unwrap_or(UNREAD));
        let visible = text.map_or(1, |text| text.chars().filter(|c| !is_blank(*c)).count());
        self.characters += visible;
        self.unread += usize::from(text.is_none());
    }

    pub fn bounding_box(&self) -> docula_core::BoundingBox {
        self.area.bounding_box()
    }
}

fn is_blank(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(
            c,
            '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}'
        )
}

/// The part of the graphics state that text depends on; `q` saves it and `Q` restores it.
#[derive(Clone)]
pub(super) struct TextState {
    pub font: Rc<Font>,
    pub size: f32,
    character_spacing: f32,
    word_spacing: f32,
    /// 1.0 for `100 Tz`.
    scale: f32,
    leading: f32,
    rise: f32,
    mode: f32,
    /// Some OCR software hides text with opacity 0.
    pub opacity: f32,
}

impl TextState {
    pub fn new() -> Self {
        Self {
            font: Rc::new(Font::unknown()),
            size: 0.0,
            character_spacing: 0.0,
            word_spacing: 0.0,
            scale: 1.0,
            leading: 0.0,
            rise: 0.0,
            mode: 0.0,
            opacity: 1.0,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.mode != INVISIBLE && self.opacity > 0.0
    }

    /// Follows an operator that sets one number.
    pub fn set(&mut self, operator: &str, operands: &[Object]) {
        let Some(value) = number(operands.first()) else {
            return;
        };
        match operator {
            "Tc" => self.character_spacing = value,
            "Tw" => self.word_spacing = value,
            "Tz" => self.scale = value / 100.0,
            "TL" => self.leading = value,
            "Ts" => self.rise = value,
            "Tr" => self.mode = value,
            _ => {}
        }
    }
}

/// Follows the text operators of one content stream.
pub(super) struct TextCursor {
    line: Matrix,
    next: Matrix,
    /// The move since the last character by the numbers of a `TJ` array, or by spacing, in parts of the font size.
    gap: f32,
    run: Option<Run>,
    pub runs: Vec<Run>,
}

impl TextCursor {
    pub fn new() -> Self {
        Self {
            line: Matrix::IDENTITY,
            next: Matrix::IDENTITY,
            gap: 0.0,
            run: None,
            runs: Vec::new(),
        }
    }

    /// Ends the current run.
    pub fn finish_run(&mut self) {
        self.runs.extend(self.run.take());
        self.gap = 0.0;
    }

    fn start_line(&mut self, line: Matrix) {
        self.finish_run();
        self.line = line;
        self.next = line;
    }

    fn move_line(&mut self, x: f32, y: f32) {
        self.start_line(Matrix::translation(x, y).then(self.line));
    }

    /// Follows an operator that places text.
    pub fn place(&mut self, operator: &str, operands: &[Object], state: &mut TextState) {
        match operator {
            "BT" => self.start_line(Matrix::IDENTITY),
            "Tm" => {
                if let Some(matrix) = Matrix::from_objects(operands) {
                    self.start_line(matrix);
                }
            }
            "T*" => self.move_line(0.0, -state.leading),
            _ => {
                let [x, y] = numbers(operands).unwrap_or_default();
                if operator == "TD" {
                    state.leading = -y;
                }
                self.move_line(x, y);
            }
        }
    }

    /// Follows an operator that shows text. `page` is the current transformation matrix.
    pub fn show(
        &mut self,
        operator: &str,
        operands: &[Object],
        state: &mut TextState,
        page: Matrix,
    ) {
        if operator == "\""
            && let Some([word, character]) = numbers(operands)
        {
            state.word_spacing = word;
            state.character_spacing = character;
        }
        if matches!(operator, "'" | "\"") {
            self.move_line(0.0, -state.leading);
        }
        // The text is the last operand; `"` has two numbers before it.
        match operands.last() {
            Some(Object::Array(parts)) if operator == "TJ" => {
                for part in parts {
                    match number(Some(part)) {
                        Some(back) => self.shift(-back / 1000.0, state),
                        None => self.show_string(part, state, page),
                    }
                }
            }
            Some(text) => self.show_string(text, state, page),
            None => self.push(None, 0.0, state, page),
        }
    }

    /// Moves by `gap` parts of the font size.
    fn shift(&mut self, gap: f32, state: &TextState) {
        self.gap += gap;
        self.advance(gap * state.size * state.scale);
    }

    fn advance(&mut self, distance: f32) {
        self.next = Matrix::translation(distance, 0.0).then(self.next);
    }

    fn show_string(&mut self, text: &Object, state: &TextState, page: Matrix) {
        let Object::String(bytes, _) = text else {
            return self.push(None, 0.0, state, page);
        };
        let font = Rc::clone(&state.font);
        let glyphs = font.glyphs(bytes);
        // Ghostscript writes a blank as the character spacing of two characters; over more it is letter spacing.
        let is_gap = glyphs.len() == 2 && state.size != 0.0;
        for (i, glyph) in glyphs.iter().enumerate() {
            let width = glyph.width * state.size;
            let mut advance = width + state.character_spacing;
            if glyph.is_word_space {
                advance += state.word_spacing;
            }
            if !glyph.is_word_space || advance / state.size >= MIN_BLANK {
                self.push(glyph.text.as_deref(), width * state.scale, state, page);
            }
            if is_gap && i == 0 {
                self.gap += state.character_spacing / state.size;
            }
            self.advance(advance * state.scale);
        }
    }

    /// Adds the characters of one code, `None` if they are not known.
    fn push(&mut self, text: Option<&str>, width: f32, state: &TextState, page: Matrix) {
        let foot = state.rise - DESCENT * state.size;
        let head = state.rise + ASCENT * state.size;
        let area = Rect::enclosing(self.next.then(page), (0.0, foot), (width, head));

        let gap = std::mem::take(&mut self.gap);
        let is_visible = state.is_visible();
        let continues = |run: &Run| run.is_visible == is_visible && gap.abs() < COLUMN_GAP;
        if !self.run.as_ref().is_some_and(continues) {
            self.finish_run();
        }
        let run = self.run.get_or_insert_with(|| Run::new(area, is_visible));
        let has_blank = run.text.ends_with(char::is_whitespace)
            || text.is_some_and(|text| text.starts_with(char::is_whitespace));
        if gap >= WORD_GAP && !run.text.is_empty() && !has_blank {
            run.text.push(' ');
        }
        run.push(text, area);
    }
}

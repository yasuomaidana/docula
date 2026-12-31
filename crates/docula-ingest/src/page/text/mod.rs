//! Puts the characters of a page together to runs of text, each with its place.
//!
//! What belongs together is decided by the distance on the page, see [`spacing`].

mod run;
mod spacing;
mod torn;

use super::font::Font;
use super::geometry::{Matrix, Rect};
use super::lookup::{number, numbers};
use docula_core::Doubt;
use lopdf::Object;
use spacing::{End, Joint, Spacing, Start, WORD_GAP};
use std::rc::Rc;

pub(crate) use run::Run;
pub(super) use run::{is_blank, join_touching};

/// Text of this rendering mode is neither filled nor stroked.
const INVISIBLE: f32 = 3.0;
/// How far characters reach below and above the baseline, in parts of the font size.
const DESCENT: f32 = 0.2;
const ASCENT: f32 = 1.0;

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
    /// The text is in a layer that is switched off: it takes its place, but is not on the page.
    pub is_in_hidden_layer: bool,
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
            is_in_hidden_layer: false,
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
    /// Whether an operator has moved `next` since the last character.
    is_placed: bool,
    /// The blanks since the last character. They are only text if something follows them.
    blanks: String,
    /// The character spacing of the last string.
    last_spacing: f32,
    run: Option<Run>,
    pub runs: Vec<Run>,
}

impl TextCursor {
    pub fn new() -> Self {
        Self {
            line: Matrix::IDENTITY,
            next: Matrix::IDENTITY,
            is_placed: true,
            blanks: String::new(),
            last_spacing: 0.0,
            run: None,
            runs: Vec::new(),
        }
    }

    /// Ends the current run.
    pub fn finish_run(&mut self) {
        self.runs.extend(self.run.take());
        self.blanks.clear();
    }

    fn start_line(&mut self, line: Matrix) {
        self.line = line;
        self.next = line;
        self.is_placed = true;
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
                        Some(back) => self.advance(-back / 1000.0 * state.size * state.scale),
                        None => self.show_string(part, state, page),
                    }
                }
            }
            Some(text) => self.show_string(text, state, page),
            None => self.push(None, 0.0, 0.0, state, page),
        }
    }

    fn advance(&mut self, distance: f32) {
        self.next = Matrix::translation(distance, 0.0).then(self.next);
    }

    fn show_string(&mut self, text: &Object, state: &TextState, page: Matrix) {
        let Object::String(bytes, _) = text else {
            return self.push(None, 0.0, 0.0, state, page);
        };
        let font = Rc::clone(&state.font);
        let is_pair = {
            let mut glyphs = font.glyphs(bytes).skip(1);
            glyphs.next().is_some() && glyphs.next().is_none()
        };
        for (i, glyph) in font.glyphs(bytes).enumerate() {
            let mut spacing = state.character_spacing;
            if glyph.is_word_space {
                spacing += state.word_spacing;
            }
            self.push(glyph.text.as_deref(), glyph.width, spacing, state, page);
            if is_pair && i == 0 {
                self.look_for_blank_in_pair(state);
            }
        }
        self.last_spacing = state.character_spacing;
    }

    /// Ghostscript writes a blank as the character spacing of two characters: `3 Tc (ab) Tj` is "a b". Two letters
    /// that are only spaced look the same. If they are digits, the number is in doubt.
    fn look_for_blank_in_pair(&mut self, state: &TextState) {
        let is_spaced = state.character_spacing / state.size >= WORD_GAP;
        let is_new_spacing = (state.character_spacing - self.last_spacing).abs() > f32::EPSILON;
        if let Some(run) = &mut self.run
            && let Some((_, end)) = &mut run.ends
            && is_spaced
        {
            let is_digit = end.character.is_ascii_digit();
            end.is_in_spaced_pair = true;
            if !is_digit || (is_new_spacing && run.characters > 1) {
                end.pen = end.ink;
            }
        }
    }

    /// Adds the characters of one code, `None` if they are not known, and moves on by its `width`, in parts of the
    /// font size, and `spacing`.
    fn push(
        &mut self,
        text: Option<&str>,
        width: f32,
        spacing: f32,
        state: &TextState,
        page: Matrix,
    ) {
        let em = Matrix::scaling(state.size * state.scale, state.size)
            .then(Matrix::translation(0.0, state.rise));
        let place = em.then(self.next).then(page);
        self.advance((width * state.size + spacing) * state.scale);
        if state.is_in_hidden_layer {
            return;
        }
        if let Some(blank) = text.filter(|text| text.chars().all(char::is_whitespace)) {
            self.blanks.push_str(blank);
            let end = self.run.as_mut().and_then(|run| run.ends.as_mut());
            if let Some((_, end)) = end
                && (!self.is_placed || (end.has_known_width && end.is_next_to(place)))
            {
                end.pen = em.then(self.next).then(page);
                self.is_placed = false;
            }
            return;
        }
        let characters = text.unwrap_or("\u{FFFD}");
        let start = Start {
            place,
            character: characters.chars().next().unwrap_or_default(),
            is_placed: std::mem::take(&mut self.is_placed),
            follows_blank: !self.blanks.is_empty(),
        };
        let end = End {
            ink: Matrix::translation(width, 0.0).then(place),
            pen: em.then(self.next).then(page),
            place,
            width,
            character: characters.chars().last().unwrap_or_default(),
            has_known_width: state.font.has_widths(),
            is_in_spaced_pair: false,
            gap: None,
        };
        let area = Rect::enclosing(place, (0.0, -DESCENT), (width, ASCENT));
        self.push_character(text, area, start, end, state.is_visible());
    }

    fn push_character(
        &mut self,
        text: Option<&str>,
        area: Rect,
        start: Start,
        mut end: End,
        is_visible: bool,
    ) {
        if let Some(run) = &self.run
            && let Some((_, last)) = &run.ends
            && text.is_some()
            && run.is_visible == is_visible
            && last.is_repeated_by(&start)
        {
            return;
        }
        let blanks = std::mem::take(&mut self.blanks);
        let mut is_doubtful = false;
        if let Some(run) = &mut self.run
            && let Some((_, last)) = &run.ends
        {
            let spacing = Spacing::between(last, &start);
            end.gap = spacing.gap;
            is_doubtful = spacing.is_doubtful;
            if is_doubtful {
                run.distrust(Doubt::UncertainSpacing);
            }
            if spacing.joint == Joint::Apart || run.is_visible != is_visible {
                self.finish_run();
            } else if spacing.joint == Joint::Blank {
                if let Some(gap) = spacing.gap {
                    run.made_blanks.push((run.text.len(), gap));
                }
                let made = if blanks.is_empty() { " " } else { &blanks };
                run.text.push_str(made);
            }
        }
        let run = self.run.get_or_insert_with(|| Run::new(area, is_visible));
        run.push(text, area);
        if is_doubtful {
            run.distrust(Doubt::UncertainSpacing);
        }
        run.ends = Some((run.ends.map_or(start, |(first, _)| first), end));
    }
}

//! Follows the operators of a page, and of the forms it draws, with one graphics state.

use super::annotation::Drawing;
use super::font::Font;
use super::geometry::{Matrix, Rect};
use super::known::{
    Kind, PdfReader, Resource, Resources, StateEntries, is_see_through, parse, pixels,
};
use super::lookup::{Ancestry, number};
use super::text::{Run, TextCursor, TextState, join_touching};
use super::{PageContent, Picture};
use lopdf::content::Operation;
use lopdf::{Dictionary, Object, ObjectId, Stream};
use std::rc::Rc;

/// Forms inside forms are followed down to this level.
const MAX_FORM_DEPTH: usize = 16;
/// So many graphics states can be saved at once. The limit of old PDF readers was 28.
const MAX_SAVED_STATES: usize = 1_000;
/// A page has at most this many runs. Even a page of a newspaper has fewer words.
pub(super) const MAX_RUNS: usize = 20_000;
/// What a page, a run of text, a character and a picture cost.
const PAGE_COST: usize = 1_000;
const RUN_COST: usize = 16;
const CHARACTER_COST: usize = 4;
const PICTURE_COST: usize = 8;
/// A picture that lets more than half of the page show through is a watermark and not the content of the page.
const MIN_OPACITY: f32 = 0.5;

/// The graphics state, as far as it matters here.
#[derive(Clone)]
struct State {
    matrix: Matrix,
    text: TextState,
    is_blended: bool,
    is_masked: bool,
}

impl State {
    /// At the start of a page or of an annotation.
    fn new(matrix: Matrix) -> Self {
        Self {
            matrix,
            text: TextState::new(),
            is_blended: false,
            is_masked: false,
        }
    }

    /// Follows `gs` with these entries.
    fn set_from(&mut self, entries: &StateEntries) {
        self.text.opacity = entries.opacity.unwrap_or(self.text.opacity);
        self.is_blended = entries.is_blended.unwrap_or(self.is_blended);
        self.is_masked = entries.is_masked.unwrap_or(self.is_masked);
    }

    /// Whether a picture painted now hides what is below it.
    fn hides(&self) -> bool {
        self.text.opacity >= 1.0 && !self.is_blended && !self.is_masked
    }
}

/// Reads the content of one page.
pub(super) struct PageReader<'r, 'a> {
    pub known: &'r mut PdfReader<'a>,
    content: PageContent,
    is_incomplete: bool,
    /// Whether text was written with a font whose map is damaged.
    has_damaged_font: bool,
    /// The forms that are being drawn, the innermost last.
    open_forms: Vec<*const Stream>,
    /// Width and height of the page in points.
    pub page_size: (f32, f32),
}

impl<'r, 'a> PageReader<'r, 'a> {
    pub fn new(known: &'r mut PdfReader<'a>) -> Self {
        Self {
            known,
            content: PageContent::default(),
            is_incomplete: false,
            has_damaged_font: false,
            open_forms: Vec::new(),
            page_size: (1.0, 1.0),
        }
    }

    pub fn read(known: &'r mut PdfReader<'a>, page_id: ObjectId) -> PageContent {
        let mut reader = Self::new(known);
        reader.read_page(page_id);
        let mut content = std::mem::take(&mut reader.content);
        content.runs.retain(|run| run.area.is_on_page());
        if reader.is_incomplete || content.runs.len() > MAX_RUNS {
            content.runs.truncate(MAX_RUNS);
            content.runs.push(Run::of_unread_rest());
        }
        content
    }

    fn read_page(&mut self, page_id: ObjectId) {
        self.known.forget_forms();
        if !self.can_do(PAGE_COST) {
            return;
        }
        let doc = self.known.doc;
        let page = Ancestry::of(doc, page_id);
        let matrix = Matrix::of_page(doc, &page);
        self.page_size = matrix.size_of_page();
        let state = State::new(matrix);
        let operations = self.page_operations(page_id);
        self.follow(&operations, &mut Resources::new(page.resources(doc)), state);
        self.content.outlines.finish(self.page_size);
        self.content.runs = join_touching(std::mem::take(&mut self.content.runs));
    }

    /// Draws a form that is no part of the page. `place` puts it there, and it uses `resources` if it has none.
    pub fn draw_alone(
        &mut self,
        form: &'a Stream,
        place: Matrix,
        resources: &[&'a Dictionary],
    ) -> Drawing {
        self.content = PageContent::default();
        (self.is_incomplete, self.has_damaged_font) = (false, false);
        let mut resources = Resources::new(resources.to_vec());
        self.draw_form(form, &mut resources, &State::new(place));
        self.content.outlines.finish(self.page_size);
        let content = std::mem::take(&mut self.content);
        Drawing {
            has_picture: content.has_picture() || content.has_outlined_text(),
            runs: join_touching(content.runs),
            is_complete: !self.is_incomplete && !self.has_damaged_font,
        }
    }

    /// Whether there is enough left of the budget. If not, the page stays incomplete.
    pub fn can_do(&mut self, units: usize) -> bool {
        let can_do = self.known.budget.spend(units);
        self.is_incomplete |= !can_do;
        can_do
    }

    fn page_operations(&mut self, page_id: ObjectId) -> Vec<Operation> {
        let mut data = Vec::new();
        let mut packed = 0;
        for id in self.known.doc.get_page_contents(page_id) {
            let stream = self.known.doc.get_object(id).and_then(Object::as_stream);
            packed += stream.as_ref().map_or(0, |stream| stream.content.len());
            match stream
                .ok()
                .and_then(|stream| self.known.budget.unpack(stream))
            {
                Some(part) => data.extend(part),
                None => self.is_incomplete = true,
            }
            data.push(b'\n');
        }
        let (operations, is_complete) = parse(&data, packed);
        self.is_incomplete |= !is_complete;
        operations
    }

    fn follow(
        &mut self,
        operations: &[Operation],
        resources: &mut Resources<'a>,
        mut state: State,
    ) {
        let mut saved = Vec::new();
        let mut cursor = TextCursor::new();
        let mut marks = Vec::new();
        for Operation { operator, operands } in operations {
            let is_full = self.content.runs.len() + cursor.runs.len() >= MAX_RUNS;
            if is_full || saved.len() > MAX_SAVED_STATES || !self.can_do(cost(operands)) {
                self.is_incomplete = true;
                break;
            }
            match operator.as_str() {
                "q" => saved.push(state.clone()),
                "Q" => {
                    let is_hidden = state.text.is_in_hidden_layer;
                    state = saved.pop().unwrap_or(state);
                    state.text.is_in_hidden_layer = is_hidden;
                }
                "cm" => {
                    if let Some(matrix) = Matrix::from_objects(operands) {
                        state.matrix = matrix.then(state.matrix);
                    }
                }
                "Tf" => self.select_font(operands, resources, &mut state.text),
                "BT" | "Tm" | "Td" | "TD" | "T*" => {
                    cursor.place(operator, operands, &mut state.text);
                }
                "Tj" | "TJ" | "'" | "\"" => {
                    let runs = cursor.runs.len();
                    cursor.show(operator, operands, &mut state.text, state.matrix);
                    self.can_do(RUN_COST * (cursor.runs.len() - runs));
                }
                "gs" => {
                    let found = self.known.find(resources, Kind::State, operands.first());
                    if let Resource::State(entries) = found {
                        state.set_from(&entries);
                    }
                }
                "BMC" | "BDC" => {
                    marks.push(state.text.is_in_hidden_layer);
                    state.text.is_in_hidden_layer |= self.is_hidden_layer(operands, resources);
                }
                "EMC" => {
                    let is_hidden = marks.pop();
                    state.text.is_in_hidden_layer =
                        is_hidden.unwrap_or(state.text.is_in_hidden_layer);
                }
                "BI" | "Do" if !state.text.is_in_hidden_layer => {
                    cursor.finish_run();
                    self.content.runs.append(&mut cursor.runs);
                    self.draw(operator, operands, resources, &state);
                }
                "sh" => self.content.has_shapes = true,
                "m" | "l" | "c" | "v" | "y" | "re" | "W" | "W*" | "n" => {
                    self.trace(operator, operands, &state);
                }
                "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "S" | "s" => {
                    self.content.has_shapes = true;
                    self.trace(operator, operands, &state);
                }
                _ => state.text.set(operator, operands),
            }
        }
        cursor.finish_run();
        self.content.runs.append(&mut cursor.runs);
    }

    fn trace(&mut self, operator: &str, operands: &[Object], state: &State) {
        let is_visible = state.text.opacity >= MIN_OPACITY && !state.text.is_in_hidden_layer;
        let outlines = &mut self.content.outlines;
        outlines.trace(operator, operands, state.matrix, self.page_size, is_visible);
    }

    fn select_font(
        &mut self,
        operands: &[Object],
        resources: &mut Resources<'a>,
        text: &mut TextState,
    ) {
        text.font = match self.known.find(resources, Kind::Font, operands.first()) {
            Resource::Font(font) => font,
            _ => Rc::new(Font::unknown()),
        };
        self.has_damaged_font |= text.font.has_damaged_map;
        text.size = number(operands.get(1)).unwrap_or(0.0);
    }

    /// Whether `BDC` with these operands begins content of a layer that is off.
    fn is_hidden_layer(&mut self, operands: &[Object], resources: &mut Resources<'a>) -> bool {
        let is_layer = operands
            .first()
            .is_some_and(|tag| matches!(tag.as_name(), Ok(b"OC")));
        let layer = operands.get(1).filter(|_| is_layer);
        let layer = self.known.find(resources, Kind::Properties, layer);
        matches!(layer, Resource::Hidden)
    }

    fn draw(
        &mut self,
        operator: &str,
        operands: &[Object],
        resources: &mut Resources<'a>,
        state: &State,
    ) {
        if operator == "BI" {
            self.content.has_inline_picture = true;
            let picture = operands.first().and_then(|o| o.as_stream().ok());
            // `lopdf` leaves the picture out if it cannot unpack it.
            let doc = self.known.doc;
            let is_see_through = picture.is_some_and(|picture| is_see_through(doc, &picture.dict));
            let pixels = picture.map_or(usize::MAX, |picture| pixels(doc, &picture.dict));
            return self.add_picture(is_see_through, pixels, state);
        }
        match self.known.find(resources, Kind::XObject, operands.first()) {
            Resource::Form(form) => self.draw_form(form, resources, state),
            Resource::Picture {
                is_see_through,
                pixels,
            } => self.add_picture(is_see_through, pixels, state),
            _ => {}
        }
    }

    /// A picture fills the unit square.
    fn add_picture(&mut self, is_see_through: bool, pixels: usize, state: &State) {
        if state.text.opacity >= MIN_OPACITY && self.can_do(PICTURE_COST) {
            self.content.pictures.push(Picture {
                area: Rect::enclosing(state.matrix, (0.0, 0.0), (1.0, 1.0)),
                is_opaque: state.hides() && !is_see_through,
                pixels,
                runs_below: self.content.runs.len(),
            });
        }
    }

    fn draw_form(&mut self, stream: &'a Stream, resources: &mut Resources<'a>, state: &State) {
        let address = std::ptr::from_ref(stream);
        if self.open_forms.contains(&address) {
            return; // It draws itself, and has been read.
        }
        if self.open_forms.len() >= MAX_FORM_DEPTH {
            self.is_incomplete = true;
            return;
        }
        let form = self.known.form(stream);
        self.is_incomplete |= !form.is_complete;
        let mut state = state.clone();
        state.matrix = form.matrix.then(state.matrix);
        self.open_forms.push(address);
        match form.resources {
            Some(own) => self.follow_form(&form.operations, own, state),
            None => self.follow(&form.operations, resources, state),
        }
        self.open_forms.pop();
    }

    fn follow_form(&mut self, operations: &[Operation], own: &'a Dictionary, state: State) {
        self.follow(operations, &mut Resources::new(vec![own]), state);
    }
}

/// What an operator with these operands costs.
fn cost(operands: &[Object]) -> usize {
    let of_part = |part: &Object| match part {
        Object::String(text, _) => 1 + CHARACTER_COST * text.len(),
        _ => 1,
    };
    let of_operand = |operand: &Object| match operand {
        Object::Array(parts) => parts.iter().map(of_part).sum(),
        operand => of_part(operand),
    };
    1 + operands.iter().map(of_operand).sum::<usize>()
}

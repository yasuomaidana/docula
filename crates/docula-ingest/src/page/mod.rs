//! Reads what a page draws: its content stream and the form XObjects it names, with one graphics state.
//!
//! Nothing is left out in silence. A code without a known character, or an operand that is no text, becomes U+FFFD in
//! its run; a stream that cannot be followed to its end makes the content incomplete.

mod font;
mod geometry;
mod lookup;
mod text;

use font::Font;
use geometry::{Matrix, Rect, covered_share};
use lookup::{Ancestry, Resources, array, number, value};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::HashMap;
use std::rc::Rc;
use text::{TextCursor, TextState};

pub(crate) use text::Run;

/// Forms inside forms are followed down to this level.
const MAX_FORM_DEPTH: usize = 16;
/// Forms are followed until this many operators were read, because a form can be drawn any number of times.
const MAX_FORM_OPERATORS: usize = 5_000_000;

/// What a page draws.
#[derive(Debug, Default)]
pub(crate) struct PageContent {
    /// The text in the order in which it is painted.
    pub runs: Vec<Run>,
    pictures: Vec<Picture>,
    pub has_inline_picture: bool,
}

#[derive(Debug)]
struct Picture {
    area: Rect,
    /// Nothing below it can be seen.
    is_opaque: bool,
    /// How many runs of text were painted before it.
    runs_below: usize,
}

impl PageContent {
    /// The share of the page that pictures cover, from 0 to 1.
    pub fn picture_share(&self) -> f32 {
        covered_share(self.pictures.iter().map(|picture| picture.area))
    }

    /// Marks text as not visible that an opaque picture was painted over.
    pub fn hide_text_below_pictures(&mut self) {
        for picture in self.pictures.iter().filter(|picture| picture.is_opaque) {
            for run in &mut self.runs[..picture.runs_below] {
                run.is_visible &= !picture.area.has_centre_of(run.area);
            }
        }
    }

    pub fn read(doc: &Document, page_id: ObjectId) -> Self {
        let page = Ancestry::of(doc, page_id);
        let mut reader = Reader {
            doc,
            content: Self::default(),
            is_incomplete: false,
            fonts: HashMap::new(),
            forms: HashMap::new(),
            open_forms: Vec::new(),
            form_operators: 0,
        };
        let state = State {
            matrix: Matrix::of_page(doc, &page),
            text: TextState::new(),
            is_blended: false,
            is_masked: false,
        };
        let operations = reader.page_operations(page_id);
        reader.follow(&operations, &page.resources(doc), state);
        let mut content = reader.content;
        if reader.is_incomplete {
            let mut rest = Run::new(Rect::FOOT, true);
            rest.push(None, Rect::FOOT);
            content.runs.push(rest);
        }
        content
    }
}

/// The graphics state, as far as it matters here.
#[derive(Clone)]
struct State {
    matrix: Matrix,
    text: TextState,
    is_blended: bool,
    is_masked: bool,
}

impl State {
    /// Follows `gs` with this dictionary. Entries that are not in it stay as they are.
    fn set_from(&mut self, doc: &Document, entries: &Dictionary) {
        if let Some(opacity) = number(value(doc, entries, b"ca")) {
            self.text.opacity = opacity;
        }
        if let Some(mode) = value(doc, entries, b"BM") {
            // It can be a list, of which the first known mode counts.
            let mode = match mode {
                Object::Array(modes) => modes.first().unwrap_or(mode),
                mode => mode,
            };
            self.is_blended = !matches!(mode.as_name(), Ok(b"Normal" | b"Compatible"));
        }
        if let Some(mask) = value(doc, entries, b"SMask") {
            // The only name is `/None`.
            self.is_masked = mask.as_name().is_err();
        }
    }

    /// Whether a picture painted now hides what is below it.
    fn hides(&self) -> bool {
        self.text.opacity >= 1.0 && !self.is_blended && !self.is_masked
    }
}

struct Reader<'a> {
    doc: &'a Document,
    content: PageContent,
    is_incomplete: bool,
    /// By the address of the font dictionary in `doc`.
    fonts: HashMap<*const Dictionary, Rc<Font>>,
    forms: HashMap<ObjectId, Rc<Vec<Operation>>>,
    /// The forms that are being drawn, the innermost last.
    open_forms: Vec<ObjectId>,
    form_operators: usize,
}

impl<'a> Reader<'a> {
    /// The operators of a stream, up to the first thing that is none.
    fn parse(&mut self, data: &[u8]) -> Vec<Operation> {
        if let Ok(content) = Content::decode_strict(data) {
            return content.operations;
        }
        self.is_incomplete = true;
        Content::decode(data).map_or_else(|_| Vec::new(), |content| content.operations)
    }

    fn page_operations(&mut self, page_id: ObjectId) -> Vec<Operation> {
        let mut data = Vec::new();
        for id in self.doc.get_page_contents(page_id) {
            let stream = self.doc.get_object(id).and_then(Object::as_stream);
            match stream.and_then(Stream::decompressed_content) {
                Ok(part) => data.extend(part),
                Err(_) => self.is_incomplete = true,
            }
            data.push(b'\n');
        }
        self.parse(&data)
    }

    fn follow(&mut self, operations: &[Operation], resources: &Resources<'a>, mut state: State) {
        let mut saved = Vec::new();
        let mut cursor = TextCursor::new();
        for Operation { operator, operands } in operations {
            match operator.as_str() {
                "q" => saved.push(state.clone()),
                "Q" => state = saved.pop().unwrap_or(state),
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
                    cursor.show(operator, operands, &mut state.text, state.matrix);
                }
                "gs" => {
                    let name = operands.first();
                    let entries = name.and_then(|n| resources.find(self.doc, b"ExtGState", n));
                    if let Some(entries) = entries.and_then(|found| found.object.as_dict().ok()) {
                        state.set_from(self.doc, entries);
                    }
                }
                "BI" | "Do" => {
                    cursor.finish_run();
                    self.content.runs.append(&mut cursor.runs);
                    if operator == "BI" {
                        self.content.has_inline_picture = true;
                        let picture = operands.first().and_then(|o| o.as_stream().ok());
                        self.add_picture(picture.map(|picture| &picture.dict), &state);
                    } else {
                        self.draw(operands, resources, &state);
                    }
                }
                _ => state.text.set(operator, operands),
            }
        }
        cursor.finish_run();
        self.content.runs.append(&mut cursor.runs);
    }

    fn select_font(
        &mut self,
        operands: &[Object],
        resources: &Resources<'a>,
        text: &mut TextState,
    ) {
        let doc = self.doc;
        let font = operands.first();
        let font = font.and_then(|name| resources.find(doc, b"Font", name));
        text.font = match font.and_then(|font| font.object.as_dict().ok()) {
            Some(font) => {
                let known = self.fonts.entry(std::ptr::from_ref(font));
                Rc::clone(known.or_insert_with(|| Rc::new(Font::load(doc, font))))
            }
            None => Rc::new(Font::unknown()),
        };
        text.size = number(operands.get(1)).unwrap_or(0.0);
    }

    fn draw(&mut self, operands: &[Object], resources: &Resources<'a>, state: &State) {
        let name = operands.first();
        let Some(found) = name.and_then(|name| resources.find(self.doc, b"XObject", name)) else {
            return;
        };
        let (Some(id), Object::Stream(stream)) = (found.id, found.object) else {
            return;
        };
        let subtype = value(self.doc, &stream.dict, b"Subtype").and_then(|s| s.as_name().ok());
        match subtype {
            Some(b"Form") => self.draw_form(id, stream, resources, state),
            Some(b"Image") => self.add_picture(Some(&stream.dict), state),
            _ => {}
        }
    }

    /// A picture fills the unit square. `entries` is missing for an inline picture that `lopdf` cannot unpack.
    fn add_picture(&mut self, entries: Option<&Dictionary>, state: &State) {
        let is_see_through = entries.is_some_and(|entries| {
            let is_stencil = |key: &[u8]| {
                let stencil = value(self.doc, entries, key);
                stencil.is_some_and(|stencil| stencil.as_bool().unwrap_or(false))
            };
            entries.has(b"SMask")
                || entries.has(b"Mask")
                || is_stencil(b"ImageMask")
                || is_stencil(b"IM")
        });
        self.content.pictures.push(Picture {
            area: Rect::enclosing(state.matrix, (0.0, 0.0), (1.0, 1.0)),
            is_opaque: state.hides() && !is_see_through,
            runs_below: self.content.runs.len(),
        });
    }

    fn draw_form(
        &mut self,
        id: ObjectId,
        form: &'a Stream,
        resources: &Resources<'a>,
        state: &State,
    ) {
        if self.open_forms.contains(&id) {
            return; // It draws itself, and has been read.
        }
        let operations = self.form_operations(id, form);
        self.form_operators += operations.len();
        if self.open_forms.len() >= MAX_FORM_DEPTH || self.form_operators > MAX_FORM_OPERATORS {
            self.is_incomplete = true;
            return;
        }
        let matrix = array(self.doc, &form.dict, b"Matrix").and_then(Matrix::from_objects);
        let mut state = state.clone();
        state.matrix = matrix.unwrap_or(Matrix::IDENTITY).then(state.matrix);
        self.open_forms.push(id);
        self.follow(&operations, &resources.of_form(self.doc, &form.dict), state);
        self.open_forms.pop();
    }

    fn form_operations(&mut self, id: ObjectId, form: &Stream) -> Rc<Vec<Operation>> {
        if let Some(operations) = self.forms.get(&id) {
            return Rc::clone(operations);
        }
        let data = form.decompressed_content().unwrap_or_else(|_| {
            self.is_incomplete = true;
            Vec::new()
        });
        let operations = Rc::new(self.parse(&data));
        self.forms.insert(id, Rc::clone(&operations));
        operations
    }
}

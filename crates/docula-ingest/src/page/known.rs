//! What the pages of a document share. Fonts, forms and the like are read once, however often they are used.

use super::budget::Budget;
use super::font::{CodeMap, Font};
use super::geometry::Matrix;
use super::layers::HiddenLayers;
use super::lookup::{array, dictionary, number, value};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, Stream};
use std::collections::HashMap;
use std::rc::Rc;

/// What looking up a name for the first time costs: the way to it can lead over a hundred references.
const LOOKUP_COST: usize = 100;
/// When the forms of the last pages have more operators than this, they are forgotten.
const MAX_KEPT_OPERATORS: usize = 1_000_000;

/// The kinds of resources that a content stream names.
#[derive(Clone, Copy)]
pub(super) enum Kind {
    Font,
    XObject,
    State,
    Properties,
    Pattern,
}

/// A named resource.
#[derive(Clone)]
pub(super) enum Resource<'a> {
    Font(Rc<Font>),
    Form(&'a Stream),
    Picture {
        is_see_through: bool,
        pixels: usize,
    },
    State(Rc<StateEntries>),
    /// An XObject or marked content in a layer that is off.
    Hidden,
    /// Not there, or of no interest.
    Nothing,
}

/// The entries of an `/ExtGState` dictionary that matter here. Those that are `None` leave the state as it is.
#[derive(Default)]
pub(super) struct StateEntries {
    pub opacity: Option<f32>,
    pub is_blended: Option<bool>,
    pub is_masked: Option<bool>,
}

impl StateEntries {
    fn read(doc: &Document, entries: &Dictionary) -> Self {
        // The blend mode can be a list, of which the first known mode counts.
        let mode = value(doc, entries, b"BM").map(|mode| match mode {
            Object::Array(modes) => modes.first().unwrap_or(mode),
            mode => mode,
        });
        Self {
            opacity: number(value(doc, entries, b"ca")),
            is_blended: mode.map(|m| !matches!(m.as_name(), Ok(b"Normal" | b"Compatible"))),
            // The only name is `/None`.
            is_masked: value(doc, entries, b"SMask").map(|mask| mask.as_name().is_err()),
        }
    }
}

/// Where the names in a content stream are looked up.
pub(super) struct Resources<'a> {
    /// The nearest dictionary first.
    pub nodes: Vec<&'a Dictionary>,
    /// By [`Kind`].
    found: [HashMap<Vec<u8>, Resource<'a>>; 5],
}

impl<'a> Resources<'a> {
    pub fn new(nodes: Vec<&'a Dictionary>) -> Self {
        Self {
            nodes,
            found: Default::default(),
        }
    }
}

/// A form XObject, ready to be drawn.
pub(super) struct Form<'a> {
    pub operations: Vec<Operation>,
    pub matrix: Matrix,
    /// `None` if it uses those of the page.
    pub resources: Option<&'a Dictionary>,
    pub is_complete: bool,
}

/// Reads the pages of one document.
pub(crate) struct PdfReader<'a> {
    pub(super) doc: &'a Document,
    pub(super) budget: Budget,
    hidden_layers: HiddenLayers,
    // All by the address in `doc`.
    maps: HashMap<*const Stream, Option<Rc<CodeMap>>>,
    fonts: HashMap<*const Dictionary, Rc<Font>>,
    forms: HashMap<*const Stream, Rc<Form<'a>>>,
    form_operators: usize,
}

impl<'a> PdfReader<'a> {
    pub fn new(doc: &'a Document) -> Self {
        Self {
            doc,
            budget: Budget::of(doc),
            hidden_layers: HiddenLayers::of(doc),
            maps: HashMap::new(),
            fonts: HashMap::new(),
            forms: HashMap::new(),
            form_operators: 0,
        }
    }

    /// Frees memory between two pages.
    pub(super) fn forget_forms(&mut self) {
        if self.form_operators > MAX_KEPT_OPERATORS {
            self.forms.clear();
            self.form_operators = 0;
        }
    }

    /// The resource that `name` stands for.
    pub(super) fn find(
        &mut self,
        resources: &mut Resources<'a>,
        kind: Kind,
        name: Option<&Object>,
    ) -> Resource<'a> {
        let Some(name) = name.and_then(|name| name.as_name().ok()) else {
            return Resource::Nothing;
        };
        if let Some(found) = resources.found[kind as usize].get(name) {
            return found.clone();
        }
        let is_affordable = self.budget.spend(LOOKUP_COST * (1 + resources.nodes.len()));
        let category: &[u8] = match kind {
            Kind::Font => b"Font",
            Kind::XObject => b"XObject",
            Kind::State => b"ExtGState",
            Kind::Properties => b"Properties",
            Kind::Pattern => b"Pattern",
        };
        let entry = resources.nodes.iter().find_map(|node| {
            dictionary(self.doc, node, category)?
                .get(name)
                .ok()
                .filter(|_| is_affordable)
        });
        let found = entry.map_or(Resource::Nothing, |entry| self.read(kind, entry));
        resources.found[kind as usize].insert(name.to_vec(), found.clone());
        found
    }

    fn read(&mut self, kind: Kind, entry: &'a Object) -> Resource<'a> {
        let doc = self.doc;
        if matches!(kind, Kind::Properties) {
            let is_hidden = self.hidden_layers.hide(doc, entry, &mut self.budget);
            return if is_hidden == Some(true) {
                Resource::Hidden
            } else {
                Resource::Nothing
            };
        }
        let Ok((_, object)) = doc.dereference(entry) else {
            return Resource::Nothing;
        };
        match (kind, object) {
            (Kind::Font, Object::Dictionary(font)) => Resource::Font(self.font(font)),
            (Kind::State, Object::Dictionary(entries)) => {
                Resource::State(Rc::new(StateEntries::read(doc, entries)))
            }
            // A tiling pattern is drawn like a form. A shading is a dictionary, and shows no text.
            (Kind::Pattern, Object::Stream(tile)) => Resource::Form(tile),
            (Kind::XObject, Object::Stream(stream)) => {
                if self.is_in_hidden_layer(&stream.dict) == Some(true) {
                    return Resource::Hidden;
                }
                let subtype = value(doc, &stream.dict, b"Subtype");
                match subtype.and_then(|subtype| subtype.as_name().ok()) {
                    Some(b"Form") => Resource::Form(stream),
                    Some(b"Image") => Resource::Picture {
                        is_see_through: is_see_through(doc, &stream.dict),
                        pixels: pixels(doc, &stream.dict),
                    },
                    _ => Resource::Nothing,
                }
            }
            _ => Resource::Nothing,
        }
    }

    /// Whether a form, a picture or an annotation with these entries belongs to a layer that is off. `None` if
    /// that takes too much work to find out.
    pub(super) fn is_in_hidden_layer(&mut self, entries: &Dictionary) -> Option<bool> {
        let Ok(layer) = entries.get(b"OC") else {
            return Some(false);
        };
        self.hidden_layers.hide(self.doc, layer, &mut self.budget)
    }

    fn font(&mut self, font: &'a Dictionary) -> Rc<Font> {
        let address = std::ptr::from_ref(font);
        if let Some(known) = self.fonts.get(&address) {
            return Rc::clone(known);
        }
        let map = value(self.doc, font, b"ToUnicode").and_then(|map| map.as_stream().ok());
        let map = map.and_then(|map| self.code_map(map));
        let font = Rc::new(Font::load(self.doc, font, map, &mut self.budget));
        self.fonts.insert(address, Rc::clone(&font));
        font
    }

    /// The `/ToUnicode` map in a stream, `None` if there is no map in it.
    pub(super) fn code_map(&mut self, stream: &'a Stream) -> Option<Rc<CodeMap>> {
        let address = std::ptr::from_ref(stream);
        if let Some(known) = self.maps.get(&address) {
            return known.clone();
        }
        let data = self.budget.unpack(stream);
        let map = data.filter(|data| CodeMap::is_map(data));
        let map = map.map(|data| Rc::new(CodeMap::parse(&data)));
        self.maps.insert(address, map.clone());
        map
    }

    pub(super) fn form(&mut self, stream: &'a Stream) -> Rc<Form<'a>> {
        let address = std::ptr::from_ref(stream);
        if let Some(known) = self.forms.get(&address) {
            return Rc::clone(known);
        }
        let data = self.budget.unpack(stream);
        let (operations, is_complete) =
            data.map_or_else(Default::default, |data| parse(&data, stream.content.len()));
        self.form_operators += operations.len();
        let matrix = array(self.doc, &stream.dict, b"Matrix").and_then(Matrix::from_objects);
        let form = Rc::new(Form {
            operations,
            matrix: matrix.unwrap_or(Matrix::IDENTITY),
            resources: dictionary(self.doc, &stream.dict, b"Resources"),
            is_complete,
        });
        self.forms.insert(address, Rc::clone(&form));
        form
    }
}

/// The operators of a content stream up to the first thing that is none, and whether that is the end. `packed` is its
/// size in the file.
pub(super) fn parse(data: &[u8], packed: usize) -> (Vec<Operation>, bool) {
    if !Budget::can_parse(data, packed) {
        return (Vec::new(), false);
    }
    if let Ok(content) = Content::decode_strict(data) {
        return (content.operations, true);
    }
    let content = Content::decode(data);
    (content.map_or_else(|_| Vec::new(), |c| c.operations), false)
}

/// Whether what is below a picture with these entries can be seen.
pub(super) fn is_see_through(doc: &Document, entries: &Dictionary) -> bool {
    let is_stencil = |key: &[u8]| {
        let stencil = value(doc, entries, key);
        stencil.is_some_and(|stencil| stencil.as_bool().unwrap_or(false))
    };
    entries.has(b"SMask") || entries.has(b"Mask") || is_stencil(b"ImageMask") || is_stencil(b"IM")
}

/// How many pixels a picture with these entries has, `usize::MAX` if they do not say it.
pub(super) fn pixels(doc: &Document, entries: &Dictionary) -> usize {
    let side = |key: &[u8], short: &[u8]| {
        let side = value(doc, entries, key).or_else(|| value(doc, entries, short))?;
        usize::try_from(side.as_i64().ok()?).ok()
    };
    let sides = side(b"Width", b"W").zip(side(b"Height", b"H"));
    sides.map_or(usize::MAX, |(width, height)| width.saturating_mul(height))
}

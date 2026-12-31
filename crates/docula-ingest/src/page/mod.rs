//! Reads what a page draws: its content stream and the form XObjects it names, and the annotations and form fields on
//! top of it.
//!
//! Nothing is left out in silence. A code without a known character, or an operand that is no text, becomes U+FFFD in
//! its run; content that cannot be followed to its end, or only with more work than a file may ask for, makes the page
//! incomplete. Only what nobody sees is left out: text beside the page and in layers that are off.

mod annotation;
mod budget;
mod coverage;
mod font;
mod geometry;
mod known;
mod layers;
mod lookup;
mod path;
mod reader;
mod text;

use crate::types::{PicturePlace, RouterConfig};
use coverage::{Coverage, Patch};
use geometry::{Matrix, Rect};
use lookup::Ancestry;
use lopdf::{Dictionary, Object, ObjectId};
use reader::PageReader;
use std::collections::HashSet;

pub(crate) use known::PdfReader;
pub(crate) use text::Run;

/// So many comparisons of a picture with a run of text cost one unit.
const COMPARISONS_PER_UNIT: usize = 8;
/// What a box in or beside a picture costs. It is kept for as long as the document is read.
const BOX_COST: usize = 8;

/// A picture with fewer pixels holds no text: the smallest digits that can be read are six pixels high, and an amount has
/// four of them. Pictures of a single pixel fill areas with a colour.
const MIN_PIXELS: usize = 200;

/// What a page draws.
#[derive(Debug, Default)]
pub(crate) struct PageContent {
    /// The text in the order in which it is painted.
    pub runs: Vec<Run>,
    pictures: Vec<Picture>,
    pub has_inline_picture: bool,
    /// Whether the page draws lines or areas, which can have the shape of letters.
    has_shapes: bool,
    /// The text of annotations and form fields, which lie on top of the page.
    pub annotations: Vec<Run>,
    /// What of it is not in the appearances, and so not in a picture of the page.
    pub undrawn: Vec<Run>,
}

#[derive(Debug)]
struct Picture {
    area: Rect,
    /// Nothing below it can be seen.
    is_opaque: bool,
    /// Its own size, `usize::MAX` if the file does not say it.
    pixels: usize,
    /// How many runs of text were painted before it.
    runs_below: usize,
}

impl PageContent {
    /// The share of the page that pictures cover, from 0 to 1.
    pub fn picture_share(&self) -> f32 {
        self.coverage().share()
    }

    fn coverage(&self) -> Coverage {
        Coverage::of(self.pictures.iter().map(|picture| picture.area))
    }

    /// Whether the pictures of a patch are large enough to hold text, and no text nobody sees is on them, as OCR software
    /// writes it.
    fn may_hold_text(&self, patch: &Patch, config: &RouterConfig) -> bool {
        let pictures = self.pictures.iter();
        let pixels = pictures
            .filter(|picture| patch.area.touches(picture.area))
            .fold(0_usize, |sum, picture| sum.saturating_add(picture.pixels));
        let hidden = self.runs.iter().filter(|run| !run.is_visible);
        let hidden = hidden.filter(|run| patch.area.touches(run.area));
        let hidden: usize = hidden.map(|run| run.characters).sum();
        patch.share >= config.min_read_picture_share
            && pixels >= MIN_PIXELS
            && hidden < config.min_text_chars.max(1)
    }

    /// What the reader of a place has to know about a patch.
    fn picture_place(&self, patch: &Patch) -> PicturePlace {
        let cells = patch.cells();
        let text = self.runs.iter().chain(&self.annotations);
        let text = text.filter(|run| run.is_visible && !run.is_covered && run.characters > 0);
        let (slanted, level): (Vec<_>, Vec<_>) = text
            .filter(|run| patch.area.touches(run.area))
            .partition(|run| run.is_slanted());
        let mut slanted = slanted.iter().flat_map(|run| run.boxes_along());
        let words = level.iter().flat_map(|run| run.words());
        let words = words
            .map(|(_, word)| word)
            .filter(|word| cells.touch(*word));
        let beside = cells.gaps(patch.area);
        PicturePlace {
            bbox: patch.area.bounding_box(),
            share: patch.share,
            text_on_it: words.map(Rect::bounding_box).collect(),
            beside: beside.into_iter().map(Rect::bounding_box).collect(),
            has_slanted_text: slanted.any(|letter| cells.touch(letter)),
        }
    }

    fn has_picture(&self) -> bool {
        self.has_inline_picture || !self.pictures.is_empty()
    }

    /// The text that shows whether the page is a digital one. That of the annotations says nothing about a page that
    /// has other content, such as the scan of a form with fields on it.
    pub fn deciding_runs(&self) -> impl Iterator<Item = &Run> {
        let is_empty = !self.has_shapes && !self.has_picture();
        self.runs
            .iter()
            .chain(self.annotations.iter().filter(move |_| is_empty))
    }
}

impl<'a> PdfReader<'a> {
    /// What the page draws itself.
    pub fn read_page(&mut self, page_id: ObjectId) -> PageContent {
        PageReader::read(self, page_id)
    }

    /// Adds the annotations. Which text of the page is hidden has to be known by then, because a value that only hidden
    /// text repeats must not be left out.
    pub fn read_annotations(&mut self, page_id: ObjectId, content: &mut PageContent) {
        PageReader::new(self).read_annotations(page_id, content);
    }

    /// Marks text that an opaque picture was painted over; with `is_hiding` it is not visible either. If there are too
    /// many of both to compare, the page counts as not read to its end.
    pub fn mark_text_below_pictures(&mut self, content: &mut PageContent, is_hiding: bool) {
        for picture in content.pictures.iter().filter(|picture| picture.is_opaque) {
            let runs = picture.runs_below.min(content.runs.len());
            if !self.budget.spend(runs / COMPARISONS_PER_UNIT) {
                content.runs.push(Run::of_unread_rest());
                return;
            }
            for run in &mut content.runs[..runs] {
                run.is_covered |= picture.area.has_centre_of(run.area);
                run.is_visible &= !(run.is_covered && is_hiding);
            }
        }
    }

    /// Where pictures lie that can hold text which the page has nowhere else. Pictures that touch are one place. If there
    /// is too much text on them, the page counts as not read to its end.
    pub fn picture_places(
        &mut self,
        content: &mut PageContent,
        config: &RouterConfig,
    ) -> Vec<PicturePlace> {
        let runs = content.runs.len() + content.annotations.len();
        let mut places = Vec::new();
        for patch in content.coverage().patches() {
            let can_compare = self.budget.spend(1 + runs / COMPARISONS_PER_UNIT);
            if can_compare && !content.may_hold_text(&patch, config) {
                continue;
            }
            let place = can_compare.then(|| content.picture_place(&patch));
            let place = place.filter(|place| {
                let boxes = place.text_on_it.len() + place.beside.len();
                self.budget.spend(BOX_COST * boxes)
            });
            let Some(place) = place else {
                content.runs.push(Run::of_unread_rest());
                break;
            };
            places.push(place);
        }
        places
    }

    /// The fonts that the page can use. Of two with the same name it uses the first.
    pub fn page_fonts(&mut self, page_id: ObjectId) -> Vec<&'a Dictionary> {
        let mut names = HashSet::new();
        self.page_entries(page_id, b"Font")
            .into_iter()
            .filter(|(name, _)| names.insert(*name))
            .filter_map(|(_, font)| font.as_dict().ok())
            .collect()
    }

    /// Whether the resources of the page, or of the forms in them, hold a picture.
    pub fn has_picture(&mut self, page_id: ObjectId) -> bool {
        let mut seen = HashSet::new();
        let mut open = self.page_entries(page_id, b"XObject");
        while let Some((_, object)) = open.pop() {
            let Object::Stream(stream) = object else {
                continue;
            };
            match stream.dict.get(b"Subtype").and_then(Object::as_name) {
                Ok(b"Image") => return true,
                Ok(b"Form") if seen.insert(std::ptr::from_ref(stream)) => {
                    let own = lookup::dictionary(self.doc, &stream.dict, b"Resources");
                    open.extend(own.map_or_else(Vec::new, |own| self.entries(own, b"XObject")));
                }
                _ => {}
            }
        }
        false
    }

    /// The names and objects of a category in the resources of the page, its own and inherited ones.
    fn page_entries(&mut self, page_id: ObjectId, category: &[u8]) -> Vec<(&'a [u8], &'a Object)> {
        let nodes = Ancestry::of(self.doc, page_id).resources(self.doc);
        nodes
            .into_iter()
            .flat_map(|node| self.entries(node, category))
            .collect()
    }

    fn entries(
        &mut self,
        resources: &'a Dictionary,
        category: &[u8],
    ) -> Vec<(&'a [u8], &'a Object)> {
        let doc = self.doc;
        let entries = lookup::dictionary(doc, resources, category);
        let Some(entries) = entries.filter(|entries| self.budget.spend(entries.len())) else {
            return Vec::new();
        };
        let object = |object: &'a Object| match object {
            Object::Reference(id) => doc.objects.get(id),
            object => Some(object),
        };
        entries
            .iter()
            .filter_map(|(name, entry)| Some((name.as_slice(), object(entry)?)))
            .collect()
    }

    /// Whether a `/ToUnicode` entry is no map: missing, damaged, or something else.
    pub fn is_damaged_map(&mut self, map: &'a Object) -> bool {
        let map = self.doc.dereference(map).ok();
        let map = map.and_then(|(_, map)| map.as_stream().ok());
        map.is_none_or(|map| self.code_map(map).is_none())
    }
}

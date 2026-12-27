//! Finds things in the dictionaries of a page.

use lopdf::{Dictionary, Document, Object, ObjectId};

/// Levels of the page tree that are searched for inherited entries.
const MAX_TREE_DEPTH: usize = 32;

/// The value of `key`, behind any reference.
pub(super) fn value<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    dict.get_deref(key, doc).ok()
}

pub(super) fn dictionary<'a>(
    doc: &'a Document,
    dict: &'a Dictionary,
    key: &[u8],
) -> Option<&'a Dictionary> {
    value(doc, dict, key)?.as_dict().ok()
}

pub(super) fn array<'a>(
    doc: &'a Document,
    dict: &'a Dictionary,
    key: &[u8],
) -> Option<&'a [Object]> {
    value(doc, dict, key)?.as_array().ok().map(Vec::as_slice)
}

pub(super) fn number(object: Option<&Object>) -> Option<f32> {
    object?.as_float().ok()
}

/// The first `N` operands, if they are numbers.
pub(super) fn numbers<const N: usize>(objects: &[Object]) -> Option<[f32; N]> {
    let mut values = [0.0; N];
    for (i, value) in values.iter_mut().enumerate() {
        *value = number(objects.get(i))?;
    }
    Some(values)
}

/// A page and the nodes of the page tree above it, which it inherits from.
pub(super) struct Ancestry<'a>(Vec<&'a Dictionary>);

impl<'a> Ancestry<'a> {
    pub fn of(doc: &'a Document, page_id: ObjectId) -> Self {
        let page = doc.get_dictionary(page_id).ok();
        let parent = |node: &&'a Dictionary| dictionary(doc, node, b"Parent");
        Self(
            std::iter::successors(page, parent)
                .take(MAX_TREE_DEPTH)
                .collect(),
        )
    }

    pub fn attribute(&self, doc: &'a Document, key: &[u8]) -> Option<&'a Object> {
        self.0.iter().find_map(|node| value(doc, node, key))
    }

    /// The resources of the page, then those of the nodes above it.
    pub fn resources(&self, doc: &'a Document) -> Resources<'a> {
        let nodes = self.0.iter();
        Resources(
            nodes
                .filter_map(|node| dictionary(doc, node, b"Resources"))
                .collect(),
        )
    }
}

/// Where the names in a content stream are looked up, the nearest dictionary first.
#[derive(Clone)]
pub(super) struct Resources<'a>(Vec<&'a Dictionary>);

impl<'a> Resources<'a> {
    /// For the content of a form: its own resources, or those of the page if it has none.
    pub fn of_form(&self, doc: &'a Document, form: &'a Dictionary) -> Self {
        dictionary(doc, form, b"Resources").map_or_else(|| self.clone(), |own| Self(vec![own]))
    }

    pub fn find(&self, doc: &'a Document, category: &[u8], name: &Object) -> Option<Found<'a>> {
        let name = name.as_name().ok()?;
        self.0.iter().find_map(|resources| {
            let entry = dictionary(doc, resources, category)?.get(name).ok()?;
            let (id, object) = doc.dereference(entry).ok()?;
            Some(Found { id, object })
        })
    }
}

/// A named resource.
pub(super) struct Found<'a> {
    pub id: Option<ObjectId>,
    pub object: &'a Object,
}

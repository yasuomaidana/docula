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

/// A page and the nodes of the page tree above it, which it inherits from; or a field of a form and those above it.
pub(super) struct Ancestry<'a>(Vec<&'a Dictionary>);

impl<'a> Ancestry<'a> {
    pub fn of(doc: &'a Document, page_id: ObjectId) -> Self {
        Self::starting(doc, doc.get_dictionary(page_id).ok())
    }

    /// A field of a form and the fields above it.
    pub fn above(doc: &'a Document, field: &'a Dictionary) -> Self {
        Self::starting(doc, Some(field))
    }

    fn starting(doc: &'a Document, node: Option<&'a Dictionary>) -> Self {
        let parent = |node: &&'a Dictionary| dictionary(doc, node, b"Parent");
        Self(
            std::iter::successors(node, parent)
                .take(MAX_TREE_DEPTH)
                .collect(),
        )
    }

    /// The page or field itself, then the nodes above it.
    pub fn nodes(&self) -> impl Iterator<Item = &'a Dictionary> {
        self.0.iter().copied()
    }

    /// Whether there may be more nodes than are searched.
    pub fn is_cut_off(&self) -> bool {
        self.0.len() == MAX_TREE_DEPTH
    }

    /// An entry of the nearest node that has it. An entry that is null counts as missing (ISO 32000, 7.3.9).
    pub fn attribute(&self, doc: &'a Document, key: &[u8]) -> Option<&'a Object> {
        let mut values = self.0.iter().filter_map(|node| value(doc, node, key));
        values.find(|value| !matches!(value, Object::Null))
    }

    /// The resources of the page, then those of the nodes above it.
    pub fn resources(&self, doc: &'a Document) -> Vec<&'a Dictionary> {
        let nodes = self.0.iter();
        nodes
            .filter_map(|node| dictionary(doc, node, b"Resources"))
            .collect()
    }
}

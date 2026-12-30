//! Layers ("optional content") that are switched off when the file is opened. A reader of the page does not see them,
//! on the screen or on paper.

use super::budget::Budget;
use super::lookup::{array, dictionary, value};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::HashSet;

/// The layers that are off by the default configuration of the document.
#[derive(Debug, Default)]
pub(super) struct HiddenLayers(HashSet<ObjectId>);

impl HiddenLayers {
    pub fn of(doc: &Document) -> Self {
        let Some(properties) = doc
            .catalog()
            .ok()
            .and_then(|catalog| dictionary(doc, catalog, b"OCProperties"))
        else {
            return Self::default();
        };
        let config = dictionary(doc, properties, b"D");
        let layers = |dict: Option<&Dictionary>, key: &[u8]| -> HashSet<ObjectId> {
            let list = dict.and_then(|dict| array(doc, dict, key));
            let list = list.unwrap_or_default().iter();
            list.filter_map(|layer| layer.as_reference().ok()).collect()
        };
        let base = config.and_then(|config| value(doc, config, b"BaseState")?.as_name().ok());
        let mut hidden = layers(config, b"OFF");
        if base == Some(b"OFF") {
            let shown = layers(config, b"ON");
            hidden.extend(layers(Some(properties), b"OCGs").difference(&shown));
        }
        Self(hidden)
    }

    /// Whether the content that belongs to `membership` is hidden: a layer, or a group of layers of which one has to
    /// be on. Groups with another rule are taken as visible. `None` if the group is too long to look through.
    pub fn hide(&self, doc: &Document, membership: &Object, budget: &mut Budget) -> Option<bool> {
        if self.0.is_empty() {
            return Some(false);
        }
        let is_off = |layer: &Object| layer.as_reference().is_ok_and(|id| self.0.contains(&id));
        if is_off(membership) {
            return Some(true);
        }
        let Ok((_, Object::Dictionary(group))) = doc.dereference(membership) else {
            return Some(false);
        };
        let rule = value(doc, group, b"P").and_then(|rule| rule.as_name().ok());
        if group.has(b"VE") || rule.is_some_and(|rule| rule != b"AnyOn") {
            return Some(false);
        }
        match value(doc, group, b"OCGs") {
            Some(Object::Array(layers)) => {
                let is_affordable = budget.spend(layers.len());
                is_affordable.then(|| !layers.is_empty() && layers.iter().all(is_off))
            }
            _ => Some(group.get(b"OCGs").is_ok_and(is_off)),
        }
    }
}

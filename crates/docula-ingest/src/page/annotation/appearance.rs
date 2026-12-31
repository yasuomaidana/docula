//! What an annotation looks like: a form that is fitted into its rectangle (ISO 32000, 12.5.5).

use super::super::geometry::Matrix;
use super::super::lookup::{array, dictionary, numbers, value};
use super::super::reader::PageReader;
use super::evidence::Drawing;
use super::{Annotation, Shared};
use docula_core::Doubt;
use lopdf::{Dictionary, Document, Object, Stream};

/// The normal appearance, for the state that `/AS` names.
pub(super) enum Appearance<'a> {
    /// The file leaves it to the viewer.
    Missing,
    Drawn(&'a Stream),
    /// There is none for this state, so nothing is shown.
    Blank,
    /// The entry is something else, or not in the file.
    Broken,
}

impl<'a> Appearance<'a> {
    pub fn of(doc: &'a Document, entries: &'a Dictionary) -> Self {
        let Some(normal) = normal(doc, entries) else {
            return Self::Missing;
        };
        match doc.dereference(normal) {
            Ok((_, Object::Null)) => Self::Missing,
            Ok((_, Object::Stream(stream))) => Self::Drawn(stream),
            Ok((_, Object::Dictionary(states))) => {
                let state = value(doc, entries, b"AS").and_then(|state| state.as_name().ok());
                let Some(entry) = state.and_then(|state| states.get(state).ok()) else {
                    return Self::Blank;
                };
                match doc.dereference(entry) {
                    Ok((_, Object::Stream(stream))) => Self::Drawn(stream),
                    Ok((_, Object::Null)) => Self::Blank,
                    _ => Self::Broken,
                }
            }
            _ => Self::Broken,
        }
    }
}

/// The entry for the normal appearance, a stream or a dictionary of states.
pub(super) fn normal<'a>(doc: &'a Document, entries: &'a Dictionary) -> Option<&'a Object> {
    dictionary(doc, entries, b"AP")?.get(b"N").ok()
}

impl<'a> PageReader<'_, 'a> {
    /// The text and pictures of an appearance, `None` if it is missing.
    pub(super) fn draw_state(
        &mut self,
        appearance: &Appearance<'a>,
        annotation: &Annotation<'a>,
        shared: &Shared<'a>,
    ) -> Option<Drawing> {
        let stream = match appearance {
            Appearance::Missing => return None,
            Appearance::Blank => return Some(Drawing::blank()),
            Appearance::Broken => return Some(Drawing::unread()),
            Appearance::Drawn(stream) => stream,
        };
        match self.known.is_in_hidden_layer(&stream.dict) {
            Some(false) => {}
            Some(true) => return Some(Drawing::blank()),
            None => return Some(Drawing::unread()),
        }
        let place = place(self.known.doc, stream, annotation.corners);
        let Some(place) = place.filter(|_| self.can_do(super::ANNOTATION_COST)) else {
            return Some(Drawing::unread());
        };
        let mut drawing = self.draw_alone(stream, place.then(shared.page), &shared.resources);
        // The rectangle cuts off what lies beside it.
        drawing
            .runs
            .retain(|run| run.area.touches(annotation.place.area));
        for run in &mut drawing.runs {
            if !run.is_visible {
                run.distrust(Doubt::HiddenText);
            }
        }
        Some(drawing)
    }
}

/// The matrix that puts the form into the rectangle; it comes after the one of the form.
fn place(doc: &Document, stream: &Stream, corners: [f32; 4]) -> Option<Matrix> {
    let bounds = numbers(array(doc, &stream.dict, b"BBox")?)?;
    let matrix = array(doc, &stream.dict, b"Matrix").and_then(Matrix::from_objects);
    Matrix::fitting(bounds, matrix.unwrap_or(Matrix::IDENTITY), corners)
}

//! Annotations and form fields of a PDF: what they show, what the file states about them, and what the page holds already.

mod fields;
mod fixture;
mod held_values;
mod hostile;
mod notes;
#[path = "../common/outlines.rs"]
mod outlines;
#[path = "../common/pdf_fixture.rs"]
mod pdf_fixture;

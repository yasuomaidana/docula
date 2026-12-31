//! Reads the XML parts of office files, without losing a character or hiding a fault.

use crate::error::IngestError;
use quick_xml::XmlVersion;
use quick_xml::escape::resolve_xml_entity;
use quick_xml::events::{BytesEnd, BytesRef, BytesStart, Event};
use quick_xml::reader::Reader;
use std::borrow::Cow;

/// An element that opens or closes, or text between them. `<a/>` opens and closes.
pub(crate) enum Piece<'a> {
    Open(BytesStart<'a>),
    Close(BytesEnd<'a>),
    Text(Cow<'a, str>),
}

pub(crate) struct OfficeXml<'a> {
    reader: Reader<&'a [u8]>,
    /// The name of the part, for errors.
    part: &'a str,
    open_elements: usize,
}

impl<'a> OfficeXml<'a> {
    pub fn new(xml: &'a str, part: &'a str) -> Self {
        let mut reader = Reader::from_str(xml);
        reader.config_mut().expand_empty_elements = true;
        Self {
            reader,
            part,
            open_elements: 0,
        }
    }

    /// The next piece, or `None` at the end. XML that is broken or cut off is an error: what comes after it is not known.
    pub fn next(&mut self) -> Result<Option<Piece<'a>>, IngestError> {
        loop {
            let event = self.reader.read_event();
            return Ok(Some(match event.map_err(|e| self.fault(e))? {
                Event::Start(start) => {
                    self.open_elements += 1;
                    Piece::Open(start)
                }
                Event::End(end) => {
                    self.open_elements -= 1;
                    Piece::Close(end)
                }
                Event::Text(text) => Piece::Text(text.xml10_content()),
                Event::CData(text) => Piece::Text(text.xml10_content()),
                Event::GeneralRef(reference) => Piece::Text(resolve(&reference)),
                Event::Eof if self.open_elements == 0 => return Ok(None),
                Event::Eof => return Err(self.fault("it ends before its last element")),
                _ => continue,
            }));
        }
    }

    /// Leaves out the rest of the element that was opened last. Returns whether there was text in it.
    pub fn skip(&mut self) -> Result<bool, IngestError> {
        let outside = self.open_elements - 1;
        let mut has_text = false;
        while self.open_elements > outside {
            if let Some(Piece::Text(text)) = self.next()? {
                has_text |= !text.trim().is_empty();
            }
        }
        Ok(has_text)
    }

    /// The value of the attribute `name` of an element of this part.
    pub fn attribute(
        &self,
        element: &BytesStart<'_>,
        name: &str,
    ) -> Result<Option<String>, IngestError> {
        let attribute = element.try_get_attribute(name);
        let Some(attribute) = attribute.map_err(|e| self.fault(e))? else {
            return Ok(None);
        };
        let value = attribute.normalized_value(XmlVersion::Implicit1_0);
        Ok(Some(value.map_err(|e| self.fault(e))?.into_owned()))
    }

    pub fn fault(&self, cause: impl ToString) -> IngestError {
        let cause = cause.to_string();
        IngestError::OfficeFormat(format!("{} is broken: {cause}", self.part))
    }
}

/// The characters of `&amp;` or `&#8364;`; U+FFFD for a reference without a known character.
fn resolve(reference: &BytesRef<'_>) -> Cow<'static, str> {
    match reference.resolve_char_ref() {
        Ok(Some(character)) => Cow::Owned(character.to_string()),
        Ok(None) => Cow::Borrowed(resolve_xml_entity(reference).unwrap_or("\u{FFFD}")),
        Err(_) => Cow::Borrowed("\u{FFFD}"),
    }
}

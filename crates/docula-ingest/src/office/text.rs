//! Gathers the paragraphs of an XML part, and names what is not read.

use super::xml::{OfficeXml, Piece};
use crate::error::IngestError;
use docula_core::Doubt;
use quick_xml::events::BytesStart;

/// Ends a line inside a paragraph. XML cannot hold this character, so it is never text.
const BREAK: char = '\u{B}';

/// What an element means for the text.
#[derive(Clone)]
pub(crate) enum Mark {
    /// A slide.
    Page,
    /// A paragraph, whose text stands in elements marked `Text`.
    Paragraph,
    /// A paragraph that holds text itself.
    TextParagraph,
    Text,
    /// Stands for these characters.
    Put(String),
    Break,
    /// Left out. The cause is noted when there is text in it.
    Skip(Option<Doubt>),
    /// Something that is not read. The text in it is.
    Unread(Doubt),
    /// An element without a meaning. Text in it is no text of the document.
    Other,
}

pub(crate) type Marks = fn(&BytesStart<'_>) -> Mark;

/// The elements of Word and PowerPoint files. The prefix does not matter: `w:t` and `a:t` are both text.
pub(crate) fn ooxml_marks(element: &BytesStart<'_>) -> Mark {
    match element.local_name().as_ref() {
        "p" => Mark::Paragraph,
        "t" => Mark::Text,
        "tab" | "ptab" => Mark::Put("\t".into()),
        "br" | "cr" => Mark::Break,
        "noBreakHyphen" => Mark::Put("-".into()),
        // Its font decides what it looks like
        "sym" => Mark::Put("\u{FFFD}".into()),
        // Formats, and the same content again for old programs
        "pPr" | "rPr" | "endParaRPr" | "lstStyle" | "Fallback" => Mark::Skip(None),
        // Formulas lose their shape: a fraction of 1 and 2 would be 12
        "delText" | "moveFrom" | "oMath" => Mark::Skip(Some(Doubt::UnreadPart)),
        "altChunk" | "subDoc" | "ddList" | "checkBox" | "textpath" => {
            Mark::Unread(Doubt::UnreadPart)
        }
        "blip" | "imagedata" | "chart" | "relIds" | "oleObj" | "OLEObject" | "contentPart" => {
            Mark::Unread(Doubt::UnreadPicture)
        }
        _ => Mark::Other,
    }
}

/// The elements of OpenDocument files.
pub(crate) fn odf_marks(element: &BytesStart<'_>) -> Mark {
    match element.name().as_ref() {
        "draw:page" => Mark::Page,
        "text:p" | "text:h" | "text:note-citation" | "text:number" => Mark::TextParagraph,
        "text:tab" => Mark::Put("\t".into()),
        "text:s" => Mark::Put(" ".repeat(repeated(element, "text:c").min(1000))),
        "text:line-break" => Mark::Break,
        "svg:title" | "svg:desc" => Mark::Skip(None),
        "office:annotation"
        | "text:tracked-changes"
        | "table:tracked-changes"
        | "text:ruby-text"
        | "presentation:header-decl"
        | "presentation:footer-decl"
        | "presentation:date-time-decl" => Mark::Skip(Some(Doubt::UnreadPart)),
        "draw:control" => Mark::Unread(Doubt::UnreadPart),
        "draw:image" | "draw:object" | "draw:object-ole" | "draw:plugin" => {
            Mark::Unread(Doubt::UnreadPicture)
        }
        _ => Mark::Text,
    }
}

/// The number in the attribute `name`, which says how often something is there: 1 without it.
pub(crate) fn repeated(element: &BytesStart<'_>, name: &str) -> usize {
    let attribute = element.try_get_attribute(name).ok().flatten();
    let number = attribute.and_then(|a| a.value.parse().ok());
    number.unwrap_or(1).max(1)
}

/// The lines of a page, and what of it was not read.
#[derive(Default)]
pub(crate) struct PageText {
    paragraphs: Vec<String>,
    pub unread: Vec<Doubt>,
}

impl PageText {
    /// The paragraphs as they are in the file, also empty ones.
    pub fn into_paragraphs(self) -> Vec<String> {
        self.paragraphs
    }

    /// The lines with text, without the blanks around them.
    pub fn lines(&self) -> Vec<String> {
        let lines = self.paragraphs.iter().flat_map(|text| text.split(BREAK));
        let lines = lines.map(str::trim).filter(|line| !line.is_empty());
        lines.map(str::to_string).collect()
    }
}

/// Adds a cause once.
pub(crate) fn note(unread: &mut Vec<Doubt>, doubt: Doubt) {
    if !unread.contains(&doubt) {
        unread.push(doubt);
    }
}

/// Follows the pieces of a part. Paragraphs can stand inside others: a text box, a footnote.
pub(crate) struct Gatherer {
    marks: Marks,
    /// The marks of the open elements.
    open: Vec<Mark>,
    /// The places of the open paragraphs in `page`.
    open_paragraphs: Vec<usize>,
    page: PageText,
    pages: Vec<PageText>,
    has_page: bool,
}

impl Gatherer {
    pub fn new(marks: Marks) -> Self {
        Self {
            marks,
            open: Vec::new(),
            open_paragraphs: Vec::new(),
            page: PageText::default(),
            pages: Vec::new(),
            has_page: false,
        }
    }

    pub fn feed(&mut self, xml: &mut OfficeXml<'_>, piece: &Piece<'_>) -> Result<(), IngestError> {
        match piece {
            Piece::Open(element) => match (self.marks)(element) {
                Mark::Skip(doubt) => {
                    let has_text = xml.skip()?;
                    if let Some(doubt) = doubt.filter(|_| has_text) {
                        note(&mut self.page.unread, doubt);
                    }
                }
                mark => {
                    self.start(&mark);
                    self.open.push(mark);
                }
            },
            Piece::Close(_) => {
                if let Some(Mark::Paragraph | Mark::TextParagraph) = self.open.pop() {
                    self.open_paragraphs.pop();
                }
            }
            Piece::Text(text) => {
                if let Some(Mark::Text | Mark::TextParagraph) = self.open.last() {
                    self.put(text);
                }
            }
        }
        Ok(())
    }

    fn start(&mut self, mark: &Mark) {
        match mark {
            // What stands before the first slide belongs to it
            Mark::Page if self.has_page => {
                let page = self.take_page();
                self.pages.push(page);
            }
            Mark::Page => self.has_page = true,
            Mark::Paragraph | Mark::TextParagraph => {
                self.open_paragraphs.push(self.page.paragraphs.len());
                self.page.paragraphs.push(String::new());
            }
            Mark::Put(text) => self.put(text),
            Mark::Break => self.put(BREAK.encode_utf8(&mut [0; 4])),
            Mark::Unread(doubt) => note(&mut self.page.unread, *doubt),
            Mark::Text | Mark::Skip(_) | Mark::Other => {}
        }
    }

    fn put(&mut self, text: &str) {
        let paragraph = self.open_paragraphs.last();
        if let Some(paragraph) = paragraph.and_then(|&at| self.page.paragraphs.get_mut(at)) {
            paragraph.push_str(text);
        }
    }

    /// What was gathered since the last call.
    pub fn take_page(&mut self) -> PageText {
        self.open_paragraphs.clear();
        std::mem::take(&mut self.page)
    }
}

/// The pages of a part. There is always one; only slides give more.
pub(crate) fn read_pages(
    xml: &str,
    part: &str,
    marks: Marks,
) -> Result<Vec<PageText>, IngestError> {
    let mut xml = OfficeXml::new(xml, part);
    let mut gatherer = Gatherer::new(marks);
    while let Some(piece) = xml.next()? {
        gatherer.feed(&mut xml, &piece)?;
    }
    let last = gatherer.take_page();
    gatherer.pages.push(last);
    Ok(gatherer.pages)
}

/// [`read_pages`] for a part without slides.
pub(crate) fn read_page(xml: &str, part: &str, marks: Marks) -> Result<PageText, IngestError> {
    Ok(read_pages(xml, part, marks)?.swap_remove(0))
}

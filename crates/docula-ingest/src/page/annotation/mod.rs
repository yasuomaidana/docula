//! Reads the annotations of a page, and the form fields among them, which are annotations too.
//!
//! A reader of the page sees the appearance of an annotation, a form that is painted on top of the page. The file also
//! states what it holds: `/V` of a field, `/Contents` of a note. Both are read and compared, see [`evidence`]. What
//! they do not agree on, what is seen only on the screen or only on paper, and what cannot be read is in doubt.

mod amount;
mod appearance;
mod evidence;
mod field;
mod overlap;
mod place;
mod strings;

use super::budget::Budget;
use super::geometry::Rect;
use super::lookup::{array, dictionary, numbers, value};
use super::reader::{MAX_RUNS, PageReader};
use super::text::Run;
use super::{Matrix, PageContent};
use appearance::Appearance;
use docula_core::Doubt;
pub(super) use evidence::Drawing;
use evidence::{Evidence, InPicture, Note, UNREAD, comment, has_text, letters};
use lopdf::{Dictionary, Document, Object, ObjectId};
use overlap::Held;
use place::Place;
use std::collections::HashSet;

/// What an entry of `/Annots` costs, and what one that is not a link costs beside it.
const ENTRY_COST: usize = 10;
const ANNOTATION_COST: usize = 100;

/// The kinds of annotations in ISO 32000-2, table 171. Only for others the flag `Invisible` means something.
const KINDS: [&[u8]; 28] = [
    b"Text",
    b"Link",
    b"FreeText",
    b"Line",
    b"Square",
    b"Circle",
    b"Polygon",
    b"PolyLine",
    b"Highlight",
    b"Underline",
    b"Squiggly",
    b"StrikeOut",
    b"Caret",
    b"Stamp",
    b"Ink",
    b"Popup",
    b"FileAttachment",
    b"Sound",
    b"Movie",
    b"Screen",
    b"Widget",
    b"PrinterMark",
    b"TrapNet",
    b"Watermark",
    b"3D",
    b"Redact",
    b"Projection",
    b"RichMedia",
];

/// Bits of `/F`.
const INVISIBLE: i64 = 1;
const HIDDEN: i64 = 1 << 1;
const PRINT: i64 = 1 << 2;
const NO_VIEW: i64 = 1 << 5;

/// What the annotations of all pages share.
struct Shared<'a> {
    /// `/AcroForm`.
    form: Option<&'a Dictionary>,
    /// A viewer paints the fields anew from their values when it opens the file.
    is_redrawn: bool,
    /// For appearances without resources of their own: those of the form, then those of the page.
    resources: Vec<&'a Dictionary>,
    /// From the space of the page to that of a [`Rect`].
    page: Matrix,
}

/// An annotation that somebody can see.
struct Annotation<'a> {
    entries: &'a Dictionary,
    /// `/Rect`, its lower left corner first.
    corners: [f32; 4],
    place: Place,
    /// It is not both on the screen and on paper.
    is_in_one_medium: bool,
    /// The page is rendered as on the screen.
    is_on_screen: bool,
}

impl<'a> PageReader<'_, 'a> {
    /// Adds the text of the annotations of a page to what the page draws itself.
    pub(super) fn read_annotations(&mut self, page_id: ObjectId, content: &mut PageContent) {
        let doc = self.known.doc;
        let Ok(page) = doc.get_dictionary(page_id) else {
            return;
        };
        let mut is_complete = !is_made_by_the_viewer(doc);
        let entries = match page.get(b"Annots").map(|entry| doc.dereference(entry)) {
            Err(_) | Ok(Ok((_, Object::Null))) => &[],
            Ok(Ok((_, Object::Array(entries)))) => entries.as_slice(),
            Ok(_) => {
                is_complete = false;
                &[]
            }
        };
        if !entries.is_empty() {
            let shared = Shared::of(doc, page_id);
            let mut seen = HashSet::new();
            for entry in entries {
                let runs = content.runs.len() + content.annotations.len();
                if runs >= MAX_RUNS || !self.can_do(ENTRY_COST) {
                    is_complete = false;
                    break;
                }
                match doc.dereference(entry) {
                    Ok((_, Object::Dictionary(entries))) => {
                        if seen.insert(std::ptr::from_ref(entries)) {
                            is_complete &= self.read_annotation(entries, &shared, content);
                        }
                    }
                    Ok((_, Object::Null)) => {}
                    _ => is_complete = false,
                }
            }
        }
        for runs in [&mut content.annotations, &mut content.undrawn] {
            runs.retain(|run| run.area.is_on_page());
            if !is_complete {
                runs.push(Run::of_unread_rest());
            }
        }
    }

    /// Gives `false` if the annotation could not be read and nothing in `content` says so.
    fn read_annotation(
        &mut self,
        entries: &'a Dictionary,
        shared: &Shared<'a>,
        content: &mut PageContent,
    ) -> bool {
        let doc = self.known.doc;
        let kind = value(doc, entries, b"Subtype").and_then(|kind| kind.as_name().ok());
        let kind = kind.unwrap_or_default();
        // A popup is the window of another annotation. A link without an appearance shows nothing.
        if kind == b"Popup" || (kind == b"Link" && !entries.has(b"AP")) {
            return true;
        }
        if !self.can_do(ANNOTATION_COST) {
            return false;
        }
        match self.is_hidden(entries) {
            Some(false) => {}
            Some(true) => return true,
            None => return false,
        }
        let Some(annotation) = Annotation::of(doc, entries, shared.page) else {
            return false;
        };
        if !annotation.place.area.has_size() {
            return true;
        }
        let notes = match kind {
            b"Widget" => self.read_field(&annotation, shared),
            b"FreeText" => self.read_free_text(&annotation, shared),
            _ => self.read_markup(kind, &annotation, shared),
        };
        // Two lines of one annotation can be the same.
        let earlier = content.annotations.len();
        let undrawn = notes.iter().filter(|note| note.in_picture == InPicture::No);
        let undrawn = letters(undrawn.map(|note| note.run.text.as_str()));
        for note in notes {
            let place = overlap::Place {
                estimate: (note.in_picture == InPicture::No)
                    .then_some((annotation.place.area, undrawn.as_str())),
                is_disputed: note.in_picture == InPicture::Disputed,
            };
            if !add(
                note,
                &place,
                &annotation,
                content,
                earlier,
                &mut self.known.budget,
            ) {
                return false;
            }
        }
        true
    }

    /// Whether nobody sees the annotation, on the screen or on paper. `None` if that takes too much work to find out.
    fn is_hidden(&mut self, entries: &Dictionary) -> Option<bool> {
        let flags = flags(self.known.doc, entries);
        if flags & HIDDEN != 0 || flags & (NO_VIEW | PRINT) == NO_VIEW {
            return Some(true);
        }
        self.known.is_in_hidden_layer(entries)
    }

    /// Text that was written on the page.
    fn read_free_text(&mut self, annotation: &Annotation<'a>, shared: &Shared<'a>) -> Vec<Note> {
        let drawing = self.draw_appearance(annotation, shared);
        let contents = self.contents(annotation.entries);
        let is_rich_only = contents.is_none() && annotation.entries.has(b"RC");
        // Without an appearance, formatted text alone is not read.
        let contents =
            contents.or_else(|| (is_rich_only && drawing.is_none()).then(|| UNREAD.to_string()));
        let evidence = Evidence {
            stated: contents,
            is_single_line: false,
            is_redrawn: false,
            place: annotation.place.sized(self.known.doc, [annotation.entries]),
        };
        let has_picture = drawing.as_ref().is_some_and(|drawing| drawing.has_picture);
        let mut notes = evidence.compare(drawing);
        notes.extend(has_picture.then(|| Note::unread(annotation.place)));
        notes
    }

    /// Stamps, drawings, marks and comments. The page does not show their `/Contents`; they are what somebody has to
    /// say about it, so they are given in doubt.
    fn read_markup(
        &mut self,
        kind: &[u8],
        annotation: &Annotation<'a>,
        shared: &Shared<'a>,
    ) -> Vec<Note> {
        let drawing = self.draw_appearance(annotation, shared);
        let (is_missing, drawing) = (drawing.is_none(), drawing.unwrap_or(Drawing::blank()));
        let contents = (kind != b"Link").then(|| self.contents(annotation.entries));
        // Some programs repeat the text of a stamp there: "Approved" for "APPROVED".
        let plain = |text: &str| letters([text]).to_lowercase();
        let shown: String = drawing.runs.iter().map(|run| plain(&run.text)).collect();
        let contents = contents.flatten().filter(|text| plain(text) != shown);

        let is_picture = matches!(kind, b"Stamp" | b"Ink");
        // The text below it is still on the page, but somebody wants it removed.
        let is_removal = matches!(kind, b"Redact" | b"StrikeOut");
        let is_unread = is_removal
            || !drawing.is_complete
            || (is_picture && drawing.has_picture)
            || (is_picture && drawing.runs.is_empty() && contents.is_none());
        let mut notes: Vec<_> = drawing.runs.into_iter().map(Note::shown).collect();
        notes.extend(is_unread.then(|| {
            if is_removal {
                Note::marked_for_removal(annotation.place).undrawn()
            } else if is_missing {
                Note::unread(annotation.place).undrawn()
            } else {
                Note::unread(annotation.place)
            }
        }));
        notes.extend(
            contents
                .iter()
                .flat_map(|text| comment(text, annotation.place)),
        );
        notes
    }

    /// `/Contents`, if there is any text in it.
    fn contents(&mut self, entries: &Dictionary) -> Option<String> {
        let contents = value(self.known.doc, entries, b"Contents")?;
        self.stated_text(contents).filter(|text| has_text(text))
    }

    fn draw_appearance(
        &mut self,
        annotation: &Annotation<'a>,
        shared: &Shared<'a>,
    ) -> Option<Drawing> {
        let appearance = Appearance::of(self.known.doc, annotation.entries);
        self.draw_state(&appearance, annotation, shared)
    }
}

/// Puts a note into `content`, unless the page or one of the `earlier` annotations holds it already at this `place`.
/// Gives `false` if the file asks for too much work.
fn add(
    note: Note,
    place: &overlap::Place,
    annotation: &Annotation,
    content: &mut PageContent,
    earlier: usize,
    budget: &mut Budget,
) -> bool {
    let known = content.runs.len() + content.annotations.len();
    if known >= MAX_RUNS || !budget.spend(known / super::COMPARISONS_PER_UNIT) {
        return false;
    }
    let Note {
        mut run,
        in_picture,
    } = note;
    let known = content
        .runs
        .iter_mut()
        .chain(&mut content.annotations[..earlier]);
    let Some(held) = overlap::find(&run, place, known, budget) else {
        return false;
    };
    if place.is_disputed {
        let mark = Run::mark(run.area, Doubt::DisputedValue);
        content.undrawn.push(mark);
    } else if held != Held::Same && (in_picture == InPicture::No || !annotation.is_on_screen) {
        let mut undrawn = run.clone();
        undrawn.distrust(Doubt::NotInPicture);
        content.undrawn.push(undrawn);
    }
    if held == Held::Same {
        return true;
    }
    if held == Held::Other {
        run.distrust(Doubt::OtherTextThere);
    }
    if annotation.is_in_one_medium {
        run.distrust(Doubt::OneMedium);
    }
    content.annotations.push(run);
    true
}

impl<'a> Shared<'a> {
    fn of(doc: &'a Document, page_id: ObjectId) -> Self {
        let page = super::Ancestry::of(doc, page_id);
        let form = doc.catalog().ok();
        let form = form.and_then(|catalog| dictionary(doc, catalog, b"AcroForm"));
        let is_redrawn = form.and_then(|form| value(doc, form, b"NeedAppearances"));
        let defaults = form.and_then(|form| dictionary(doc, form, b"DR"));
        Self {
            form,
            is_redrawn: is_redrawn.is_some_and(|is_redrawn| is_redrawn.as_bool().unwrap_or(false)),
            resources: defaults.into_iter().chain(page.resources(doc)).collect(),
            page: Matrix::of_page(doc, &page),
        }
    }
}

impl<'a> Annotation<'a> {
    fn of(doc: &Document, entries: &'a Dictionary, page: Matrix) -> Option<Self> {
        let [x0, y0, x1, y1] = numbers(array(doc, entries, b"Rect")?)?;
        let flags = flags(doc, entries);
        let kind = value(doc, entries, b"Subtype").and_then(|kind| kind.as_name().ok());
        let is_known = kind.is_some_and(|kind| KINDS.contains(&kind));
        let may_be_unseen = !is_known && flags & INVISIBLE != 0;
        Some(Self {
            entries,
            corners: [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)],
            place: Place::new(Rect::enclosing(page, (x0, y0), (x1, y1)), page),
            is_in_one_medium: may_be_unseen || flags & (NO_VIEW | PRINT) != PRINT,
            is_on_screen: flags & NO_VIEW == 0,
        })
    }
}

fn flags(doc: &Document, entries: &Dictionary) -> i64 {
    let flags = value(doc, entries, b"F").and_then(|flags| flags.as_i64().ok());
    flags.unwrap_or(0)
}

/// Whether the pages are only made from a program in the file (XFA) when a viewer opens it. What is in the file as
/// pages then says "please wait" or the like.
fn is_made_by_the_viewer(doc: &Document) -> bool {
    let catalog = doc.catalog().ok();
    let entry = catalog.and_then(|catalog| value(doc, catalog, b"NeedsRendering"));
    entry.is_some_and(|entry| entry.as_bool().unwrap_or(false))
}

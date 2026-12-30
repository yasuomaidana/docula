//! Text of the photo that is in none of the documents found by their brightness.

use crate::paper::Paper;
use crate::regions::Region;
use crate::segment::SegmentationConfig;
use crate::text::{
    Block, Corners, Line, Photo, area, has_clear_line, is_surely_text, rows, shared,
};

/// A document has this many lines of text below each other. Fewer can be the print on a thing.
const MIN_LINES: usize = 3;
/// Two sheets with nearly all lines of text on them are documents, and what they lie on is a table.
const MIN_SHARE_ON_SHEETS: f64 = 0.8;
/// With fewer of its lines on such sheets, they are the shaded parts of one document.
const MIN_SHARE_TO_DOUBT: f64 = 0.5;
/// A sheet that covers more of a document is this document.
const MAX_SHARE_OF_DOCUMENT: f64 = 0.7;

/// What is left after [`complete`].
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Unread {
    /// Blocks of text in none of the documents.
    pub texts: usize,
    /// Documents that may be several ones.
    pub may_be_several: usize,
}

/// What a region was found to be.
enum Kind {
    Document,
    MayBeSeveral,
    /// A table with these sheets on it.
    Table(Vec<Paper>),
}

fn holds(outer: Corners, inner: Corners) -> bool {
    let middle = ((inner.0 + inner.2) / 2, (inner.1 + inner.3) / 2);
    (outer.0..=outer.2).contains(&middle.0) && (outer.1..=outer.3).contains(&middle.1)
}

fn overlap(a: Corners, b: Corners) -> f64 {
    let columns = shared((a.0, a.2), (b.0, b.2));
    f64::from(columns) * f64::from(shared((a.1, a.3), (b.1, b.3)))
}

/// The different ones of these sheets, the largest first.
fn distinct(papers: impl Iterator<Item = Paper>) -> Vec<Paper> {
    let mut papers: Vec<_> = papers.collect();
    papers.sort_by(|a, b| area(b.corners).total_cmp(&area(a.corners)));
    let mut kept: Vec<Paper> = Vec::new();
    for paper in papers {
        let is_other =
            |other: &Paper| overlap(other.corners, paper.corners) < 0.3 * area(paper.corners);
        if kept.iter().all(is_other) {
            kept.push(paper);
        }
    }
    kept
}

/// Adds the sheets with text that are not bright on dark, and splits a table that was taken for a document. Without any
/// document the whole photo is one.
pub(crate) fn complete(
    documents: &mut Vec<Region>,
    photo: &Photo,
    canvas: (u32, u32),
    config: &SegmentationConfig,
) -> Unread {
    let whole = Region::of_corners((0, 0, canvas.0 - 1, canvas.1 - 1), 1.0);
    let blocks = photo.blocks();
    let texts = Texts::new(&blocks, photo);
    let mut unread = Unread::default();
    let is_whole = documents.is_empty();
    let before = if is_whole {
        vec![whole]
    } else {
        std::mem::take(documents)
    };
    let places: Vec<_> = before.iter().map(|of| photo.reduced(of.corners)).collect();
    let mut has_table = false;
    for (document, place) in before.iter().zip(&places) {
        match texts.kind(*place, &places) {
            Kind::Document => documents.push(*document),
            Kind::MayBeSeveral => {
                unread.may_be_several += 1;
                documents.push(*document);
            }
            Kind::Table(papers) => {
                documents.extend(papers.iter().map(|paper| paper.region(photo)));
                // Nobody gets the table any more, so any other text on it counts.
                has_table = true;
            }
        }
    }
    if is_whole && documents.len() == 1 {
        documents.clear();
        return unread;
    }
    let canvas_area = f64::from(canvas.0) * f64::from(canvas.1);
    // The sheet around it says that it is no grain of wood or stone.
    let left = texts.left(documents, |lines| rows(lines) >= MIN_LINES);
    for paper in distinct(left.filter_map(|(_, paper)| *paper)) {
        let region = paper.region(photo);
        let is_free = |of: &Region| overlap(of.corners, region.corners) == 0.0;
        if documents.iter().all(is_free) && region.is_usable(canvas_area, config) {
            documents.push(region);
        }
    }
    // The same text can be found twice, bright on dark between the letters.
    let mut places: Vec<Corners> = Vec::new();
    let is_unread = |lines: &[Line]| {
        is_surely_text(lines, MIN_LINES)
            || has_table && (is_surely_text(lines, 2) || has_clear_line(lines))
    };
    for (block, _) in texts.left(documents, is_unread) {
        if !places
            .iter()
            .any(|place| overlap(*place, block.corners) > 0.0)
        {
            places.push(block.corners);
        }
    }
    unread.texts = places.len();
    unread
}

/// The blocks of text, each with the sheet around it when there is one.
struct Texts<'a> {
    found: Vec<(&'a Block, Option<Paper>)>,
    photo: &'a Photo,
}

impl<'a> Texts<'a> {
    fn new(blocks: &'a [Block], photo: &'a Photo) -> Self {
        let paper = |block: &Block| {
            let is_text = rows(&block.lines) >= MIN_LINES;
            is_text.then(|| Paper::around(block, photo)).flatten()
        };
        let found = blocks.iter().map(|block| (block, paper(block))).collect();
        Self { found, photo }
    }

    /// The blocks whose lines in none of these documents are wanted.
    fn left(
        &self,
        documents: &[Region],
        is_wanted: impl Fn(&[Line]) -> bool,
    ) -> impl Iterator<Item = &(&'a Block, Option<Paper>)> {
        let places: Vec<_> = documents
            .iter()
            .map(|of| self.photo.reduced(of.corners))
            .collect();
        self.found.iter().filter(move |(block, _)| {
            let is_left = |line: &&Line| !places.iter().any(|place| holds(*place, line.corners));
            let left: Vec<Line> = block.lines.iter().filter(is_left).copied().collect();
            is_wanted(&left)
        })
    }

    /// Looks at the sheets on a document. `others` are the places of all documents: one can lie on another.
    fn kind(&self, place: Corners, others: &[Corners]) -> Kind {
        let is_elsewhere = |line: Corners| {
            let mut smaller = others.iter().filter(|other| area(**other) < area(place));
            smaller.any(|other| holds(*other, line))
        };
        let is_inside = |line: Corners| holds(place, line) && !is_elsewhere(line);
        let inside = self
            .found
            .iter()
            .filter(|(block, _)| rows(&block.lines) >= MIN_LINES && is_inside(block.corners));
        let inside: Vec<_> = inside.collect();
        let is_part = |paper: &Paper| area(paper.corners) < MAX_SHARE_OF_DOCUMENT * area(place);
        let papers = distinct(
            inside
                .iter()
                .filter_map(|(_, paper)| *paper)
                .filter(is_part),
        );
        let lines = inside.iter().flat_map(|(block, _)| &block.lines);
        let (on_sheets, beside): (Vec<&Line>, Vec<&Line>) = lines.partition(|line| {
            papers
                .iter()
                .any(|paper| holds(paper.corners, line.corners))
        });
        let share = on_sheets.len() as f64 / (on_sheets.len() + beside.len()).max(1) as f64;
        // The shaded parts of a document are darker than the paper around them.
        let is_shaded = papers.iter().all(|paper| paper.is_darker);
        if papers.len() < 2 || share < MIN_SHARE_TO_DOUBT {
            Kind::Document
        } else if share >= MIN_SHARE_ON_SHEETS {
            Kind::Table(papers)
        } else if is_shaded {
            Kind::Document
        } else {
            Kind::MayBeSeveral
        }
    }
}

impl Paper {
    fn region(&self, photo: &Photo) -> Region {
        Region::of_corners(photo.enlarged(self.corners), self.fill)
    }
}

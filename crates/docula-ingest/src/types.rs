use docula_core::{BoundingBox, SpatialSpan};
use serde::{Deserialize, Serialize};

/// A place on a digital page with a picture, or several that touch, that may hold text.
#[derive(Clone, Debug, PartialEq)]
pub struct PicturePlace {
    /// Holds the pictures, and up to two hundredths of the page around them.
    pub bbox: BoundingBox,
    /// The share of the page that the pictures cover, from 0.0 to 1.0. It can be much less than the area of `bbox`.
    pub share: f32,
    /// The words of the text layer on the pictures. Paint them over before the place is read by OCR, or they are read
    /// twice.
    pub text_on_it: Vec<BoundingBox>,
    /// The parts of `bbox` beside the pictures. They can show another picture or digital text, so paint them over too.
    pub beside: Vec<BoundingBox>,
    /// Text of the text layer runs over the pictures at a slant, such as "COPY". It cannot be painted over without the
    /// letters around it, and what OCR reads below it can be wrong, so a person has to look.
    pub has_slanted_text: bool,
}

/// Routing classification for a single document page.
#[derive(Clone, Debug, PartialEq)]
pub enum PageRoute {
    /// Born-digital page with native text layer extracted directly from PDF streams.
    BornDigital {
        /// 0-indexed page number.
        page_index: usize,
        /// Extracted spatial text spans, those of form fields and annotations last, with normalized coordinates
        /// $[0.0, 1.0]$. Text that is there but could not be read is a span with U+FFFD and confidence 0, and so is a span
        /// with digits that can be one number or two; the pipeline sends such a page to review.
        text_layer: Vec<SpatialSpan>,
        /// The page has a picture and text nobody sees, because it is invisible or lies under the picture: a scan
        /// whose text layer some OCR software added. How well that text matches the picture is not known.
        is_searchable_scan: bool,
        /// Text of annotations and form fields that a picture of the page does not show, with confidence 0. It is already
        /// in `text_layer`, so it is only for callers that render the page and read the picture instead.
        undrawn_text: Vec<SpatialSpan>,
        /// Pictures that may hold text which is not in `text_layer`, such as a receipt pasted into a report. Without
        /// those smaller than [`RouterConfig::min_read_picture_share`] and those with an invisible text layer.
        pictures: Vec<PicturePlace>,
    },
    /// Scanned page, also one with a little digital text on it (a stamp, a fax header, a signature), corrupt font map, or image requiring rasterization and deep learning OCR.
    NeedsOcr {
        /// 0-indexed page number.
        page_index: usize,
        /// Parameters for the downstream rasterization and OCR job.
        raster_job: RasterJob,
        /// Text of annotations and form fields that the rendered page does not show, such as the value of a field
        /// without an appearance. It has confidence 0; U+FFFD stands for a value that differs from what is shown.
        /// Add it to what OCR reads, so that it is not lost and the page goes to review.
        undrawn_text: Vec<SpatialSpan>,
    },
}

impl PageRoute {
    /// Returns the 0-indexed page number of this route.
    #[must_use]
    pub fn page_index(&self) -> usize {
        match self {
            Self::BornDigital { page_index, .. } | Self::NeedsOcr { page_index, .. } => *page_index,
        }
    }

    /// Returns `true` if the page is classified as born-digital.
    #[must_use]
    pub fn is_born_digital(&self) -> bool {
        matches!(self, Self::BornDigital { .. })
    }

    /// Returns `true` if the page requires neural OCR.
    #[must_use]
    pub fn needs_ocr(&self) -> bool {
        matches!(self, Self::NeedsOcr { .. })
    }
}

/// Specifications for a page rasterization and OCR execution task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RasterJob {
    /// 0-indexed page number.
    pub page_index: usize,
    /// Target rasterization resolution in DPI (default 300).
    pub dpi: u32,
}

impl RasterJob {
    /// Creates a new `RasterJob` with target DPI.
    #[must_use]
    pub const fn new(page_index: usize, dpi: u32) -> Self {
        Self { page_index, dpi }
    }
}

/// Aggregated routing report for all pages of an ingested document.
#[derive(Clone, Debug, PartialEq)]
pub struct DocumentRoutingReport {
    /// Total number of pages evaluated.
    pub total_pages: usize,
    /// Ordered routing decisions for all pages.
    pub routes: Vec<PageRoute>,
}

impl DocumentRoutingReport {
    /// Constructs a report from a sequence of page routes.
    #[must_use]
    pub fn new(routes: Vec<PageRoute>) -> Self {
        Self {
            total_pages: routes.len(),
            routes,
        }
    }

    /// Count of pages successfully routed to the born-digital fast path.
    #[must_use]
    pub fn born_digital_count(&self) -> usize {
        self.routes.iter().filter(|r| r.is_born_digital()).count()
    }

    /// Count of pages routed to the OCR pipeline.
    #[must_use]
    pub fn needs_ocr_count(&self) -> usize {
        self.routes.iter().filter(|r| r.needs_ocr()).count()
    }

    /// Returns `true` if all pages in the document are born-digital.
    #[must_use]
    pub fn is_entirely_digital(&self) -> bool {
        self.total_pages > 0 && self.born_digital_count() == self.total_pages
    }

    /// Returns `true` if any page in the document requires OCR.
    #[must_use]
    pub fn requires_ocr(&self) -> bool {
        self.needs_ocr_count() > 0
    }
}

/// Heuristic thresholds for the [`DocumentRouter`](crate::DocumentRouter).
#[derive(Clone, Debug)]
pub struct RouterConfig {
    /// Minimum non-whitespace character count required for a page to qualify as digital.
    pub min_text_chars: usize,
    /// Default DPI for pages routed to OCR.
    pub default_dpi: u32,
    /// Maximum allowed ratio of replacement characters (`\u{FFFD}`) before routing to OCR.
    pub max_replacement_char_ratio: f32,
    /// From this share of the page on, 0.0 to 1.0, pictures may hold its content. A receipt of 80 by 100 mm covers an
    /// eighth of an A4 page; most logos stay below a tenth. A page with smaller ones is digital, however little text it has.
    pub min_picture_share: f32,
    /// A picture on a digital page that covers less than this share, 0.0 to 1.0, is not in
    /// [`PageRoute::BornDigital::pictures`]: it is neither read nor reported. The default, 0.00015, leaves out what holds
    /// only one of the 100 by 100 points that the router looks at: 6 by 8 points on an A4 page.
    pub min_read_picture_share: f32,
    /// On a page with that much picture, fewer visible characters than this (without blanks) are taken for a stamp,
    /// a fax header or a signature on a scan, and the page is read by OCR. In the tests such notes have 17, 70
    /// and 148, 235 together, and a short invoice of one item has 289.
    pub min_chars_on_picture: usize,
    /// How many bytes the object streams of a PDF, which hold its fonts, pages and links, may unpack to. For each packed
    /// byte 16 more are allowed, so that large files need no other setting. A file with more is refused with
    /// [`IngestError::UnpacksTooLarge`](crate::IngestError::UnpacksTooLarge). Reading it can take 50 times as much memory.
    pub max_unpacked_objects: usize,
}

impl Default for RouterConfig {
    fn default() -> Self {
        Self {
            min_text_chars: 10,
            default_dpi: 300,
            max_replacement_char_ratio: 0.15,
            min_picture_share: 0.10,
            min_read_picture_share: 0.000_15,
            min_chars_on_picture: 250,
            max_unpacked_objects: 4_000_000,
        }
    }
}

impl RouterConfig {
    /// Configures the minimum text characters threshold.
    #[must_use]
    pub const fn with_min_text_chars(mut self, min_chars: usize) -> Self {
        self.min_text_chars = min_chars;
        self
    }

    /// Configures the default rasterization DPI.
    #[must_use]
    pub const fn with_default_dpi(mut self, dpi: u32) -> Self {
        self.default_dpi = dpi;
        self
    }

    /// Configures the maximum replacement character ratio tolerance.
    #[must_use]
    pub const fn with_max_replacement_char_ratio(mut self, ratio: f32) -> Self {
        self.max_replacement_char_ratio = ratio;
        self
    }

    /// Configures the share of the page from which pictures may hold its content.
    #[must_use]
    pub const fn with_min_picture_share(mut self, share: f32) -> Self {
        self.min_picture_share = share;
        self
    }

    /// Configures the share of the page from which pictures beside digital text are read.
    #[must_use]
    pub const fn with_min_read_picture_share(mut self, share: f32) -> Self {
        self.min_read_picture_share = share;
        self
    }

    /// Configures the number of characters below which a page with that much picture is read by OCR.
    #[must_use]
    pub const fn with_min_chars_on_picture(mut self, chars: usize) -> Self {
        self.min_chars_on_picture = chars;
        self
    }

    /// Configures how many bytes the object streams of a PDF may unpack to.
    #[must_use]
    pub const fn with_max_unpacked_objects(mut self, bytes: usize) -> Self {
        self.max_unpacked_objects = bytes;
        self
    }
}

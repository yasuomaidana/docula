# Module 01: Ingestion & Intelligent Routing

## 1. Overview & Purpose

The **Ingestion & Intelligent Routing** module is the entry point for all incoming document artifacts. Financial and operational documents arrive in varied forms:
- Single-page raster images (JPEG, PNG, WebP, TIFF).
- Multi-page raster images or collections of images (e.g., photo sets of a multi-page invoice).
- Born-digital PDFs containing structured text streams and embedded fonts.
- Scanned PDFs containing only embedded images with no text layer.
- Hybrid PDFs where some pages have digital text and others are scanned attachments or receipts.

Running a full rasterization + deep learning OCR pipeline on every single page is computationally wasteful. The Ingestion & Routing module inspects incoming payloads, unpacks PDF hierarchies, detects text layer presence, and dispatches each page to either a **Fast-Path Spatial Text Extractor** or an **Image Preprocessing & OCR Pipeline**.

```mermaid
flowchart TD
    In[Input Source: PDF bytes / Image / Slice of Images] --> Classify{Source Type}
    
    Classify -->|Image / Image Batch| ImgQueue[Queue for Preprocessing & OCR]
    Classify -->|PDF Binary Stream| ParsePDF[lopdf Tree Inspection]
    
    ParsePDF --> PageLoop[Iterate Pages]
    PageLoop --> Detect{Page Has Valid Digital Text Streams?}
    
    Detect -->|"Yes (Born-Digital)"| FastPath[Fast Path: Text Layer Reader of docula-ingest]
    Detect -->|No / Scanned| RasterQueue["Queue for Rasterization via pdf_oxide [rendering]"]
    
    FastPath --> LayoutMerge[Spatial Layout Aggregator]
    RasterQueue --> LayoutMerge
    ImgQueue --> LayoutMerge
```

---

## 2. Technical Stack & Pure-Rust Dependencies

| Crate       | Version Target                 | Purpose                                                                                         |
|:------------|:-------------------------------|:------------------------------------------------------------------------------------------------|
| `pdf_oxide` | `^0.3` (features: `rendering`) | Page rasterizer based on `tiny-skia`, used by `docula-preprocess`. Its text extraction is not used, see 3.3. |
| `lopdf`     | `^0.45`                        | PDF objects, streams and operators; the text layer reader of `docula-ingest` is built on it.    |
| `image`     | `^0.25`                        | Native Rust decoding and representation of raster formats (PNG, JPEG, TIFF, BMP).               |
| `rayon`     | `^1.10`                        | Parallel page inspection and processing across multi-core CPUs.                                 |

---

## 3. Detailed Architecture & Mechanisms

### 3.1 Input Abstraction: `DocumentSource`

To handle single PDFs, single images, and collections of images uniformly, the module defines the `DocumentSource` enum and `DocumentPage` representation:

```rust
use std::path::PathBuf;

pub enum DocumentSource {
    PdfBytes(Vec<u8>),
    PdfPath(PathBuf),
    ImageBytes { format: ImageFormat, data: Vec<u8> },
    ImagePath(PathBuf),
    ImageBatch(Vec<DocumentSource>),
}

pub enum PageContent {
    /// Born-digital page text with native bounding boxes
    Digital(NativePageText),
    /// Page requires rasterization and deep learning OCR
    ScannedPdfPage { page_num: u32, pdf_data: Vec<u8> },
    /// Raw raster image ready for preprocessing
    RawImage(image::DynamicImage),
}
```

### 3.2 PDF Object Tree Inspection (`lopdf`)

When a PDF is received, `lopdf::Document::load_mem` inspects the internal object model:
1. **Catalog & Pages Traversal:** Extract page objects and their associated `/Contents` and `/Resources` dictionaries.
2. **Font & ToUnicode Evaluation:** Inspect whether fonts contain valid `ToUnicode` mapping streams. In many corrupted or legacy PDFs, text is encoded with custom glyph indices lacking Unicode mappings; these must be marked as scanned.
3. **Text Density vs. Image XObjects:** Calculate the ratio of text extraction operators (`Tj`, `TJ`, `'`, `"`) against `/XObject` `/Subtype /Image` occurrences.

```rust
pub fn evaluate_pdf_page(doc: &lopdf::Document, page_id: lopdf::ObjectId) -> PageRoutingDecision {
    if let Ok(page_dict) = doc.get_object(page_id).and_then(|obj| obj.as_dict()) {
        // Check for content stream text operators
        let has_text_streams = inspect_content_streams(doc, page_dict);
        let has_embedded_images = inspect_xobject_images(doc, page_dict);
        
        if has_text_streams && !is_tounicode_corrupted(doc, page_dict) {
            PageRoutingDecision::DirectDigitalExtraction
        } else if has_embedded_images || !has_text_streams {
            PageRoutingDecision::RasterizeAndOcr
        } else {
            PageRoutingDecision::RasterizeAndOcr
        }
    } else {
        PageRoutingDecision::RasterizeAndOcr
    }
}
```

A page with invisible text (rendering mode `3 Tr`, or opacity 0) and a picture is still routed as digital, with `PageRoute::BornDigital::is_searchable_scan` set: OCR software wrote that text, and the pipeline sends the page to review.

A scan stays a scan when somebody writes on it. The area of the pictures comes from the current transformation matrix (`cm`,
`q`, `Q`), also in form XObjects; strips and tiles add up, overlaps count once. Two limits in `RouterConfig` decide:

- `min_picture_share` = 0.10 of the page. From there on pictures may hold the content of the page. A receipt of 80 by 100 mm
  covers an eighth of an A4 page and a longer one a quarter; most logos stay below a tenth.
- `min_chars_on_picture` = 250 visible characters without blanks. On such a page less text than this is taken for a stamp, a fax
  header or a signature, and the whole page is read by OCR. In the tests these have 17, 70 and 148, and an invoice of one item has 289. More text is an ordinary
  page with a background or a photo, and stays digital.

Both are estimates. What follows from them:

- A digital page with that much picture and that little text (a flyer, a very short invoice on a full-page background or under a
  wide banner) is read by OCR too. That costs time, and OCR can misread what the text layer had right; its confidence then says
  so. Without an OCR engine such a page fails with `NotConfigured`, as a scan does.
- A page whose pictures stay **below** the first limit is digital, however little text is beside them. So is a page with 250 or
  more characters. Its pictures are read one by one, see below.
- A picture painted with less than half opacity is a watermark and does not count.

On a page above the first limit, text painted **under** an opaque picture counts as hidden: the page has
`is_searchable_scan` set and goes to review. A picture with a mask, less than full opacity or a blend mode hides
nothing. Clipping is not followed, so a clipped picture counts with its full area.

#### Pictures beside digital text

A receipt pasted into an expense report is no part of the text layer (DOCULA-88). `PageRoute::BornDigital::pictures` names each place
with a picture that may hold text, and the pipeline reads it from the rendered page (`src/pipeline/pictures.rs`):

- Pictures that touch are one place, so strips and tiles stay together. The places come from a grid of 100 by 100 points over the
  page, so their number does not grow with that of the pictures.
- Left out are places below `RouterConfig::min_read_picture_share` (0.005 of the page, 50 by 50 points on A4), pictures with fewer than
  200 pixels, watermarks, and places with ten or more invisible characters on them (`min_text_chars`): that is a text layer, and
  the page goes to review anyway.
- Digital text on top of the picture is painted over before OCR, so that it is not read twice. What OCR reads gets its place
  on the page and keeps its confidence, so a doubtful amount goes to review as on a scan.
- The document goes to review, with a reason that says where the picture is, when there is no OCR engine, when the place shows
  nothing but one colour although the file has a picture there, when OCR finds nothing in a picture that is no decoration (see
  below), and for all but the 16 largest places of a page.

**A logo must not send every letter to review.** A place counts as a decoration when few lines of print are seen in it (fewer than four, and none of
14 times its height or more between the head and the foot of the page), and it is small (below 0.04 of the page), or low (below 0.12 of its height), or the
paper that the letter is written on. Then doubtful text without a digit is left out, and without an engine nothing is reported. A
doubtful digit always counts. So these are lost without a word:

- a name that only the logo shows and that OCR reads with doubt;
- without an engine, a short text in a small picture, such as "EUR 72.50", and a letterhead with up to three lines;
- a logo or a small picture in which OCR finds nothing, and pictures below the smallest share;
- pictures in office files, which are not looked at.

The lines of print are found without reading them (`docula_preprocess::lines_of_print`): the edges of strokes are closed along the line
with `oxipix`, and each connected part that is at least three times as long as high is one line. Upright edges of more than
0.25 inches are taken out first: the edge of dark paper or the rule of a table would join all lines into one block.

#### Text drawn as outlines

Some programs write letters as paths instead of characters (DOCULA-89), so an amount can stand on a digital page and be in no text layer.
`docula-ingest` follows the paths of the page (`page/outline.rs`). Shapes that stand beside each other like the letters of a line are named in
`PicturePlace::outlined`, and the place is read by OCR like a picture:

- A line has at least two letters and three shapes with its dots, 2.5 to 150 points high, on one base line, some of them equally high, and not all with
  the same number of lines and curves. It can run along the page or up and down, and be filled, stroked, a clipping path, or in a form.
- A part that is too short for that, such as "5%", is named when it stands beside a line.
- Shapes with digital text in them, such as the boxes of a flow chart, are no letters. Outlined text with invisible text on it makes the page a
  searchable scan (`is_searchable_scan`), which goes to review.
- All text read there counts, also in a logo. The file says how long each line is, so a line of which OCR reads less than 0.85 goes to review:
  `1 outlined text was not read: on page 1, 17 % from the left and 51 % from the top`. So it does without an OCR engine.

Measured on 750 generated pages in 20 fonts that were not looked at while the rules were made, with the native engine:

| Drawn as paths beside digital text | Pages | Named | Go to review |
|---|---|---|---|
| Words, amounts, paragraphs, tables, turned and white text, names as logos | 210 | 209 | 32 |
| Signatures | 60 | 11 | 11 |
| Rows of icons | 60 | 11 | 9 |
| Charts | 60 | 1 | 1 |
| Tables, forms, bar codes and QR codes, symbols, flow charts, maps, plans, stars, ornaments | 360 | 0 | 0 |

Of the 210 pages, 2 lost text without a reason: "No. 7" was not named, and the amount of one of five rows in Didot was missing.

**Known limits:** not named are one or two letters alone ("75"), equal digits alone ("888"), words of upright and level strokes only ("FILE"), text at an angle, and
handwritten or rough fonts, whose letters differ in height or have hundreds of corners: in another set with two such fonts, 14 of
the 210 pages had missing or garbled text without a reason. The check of the length does not see a wrong character. A logo with an outlined name sends a letter to
review when there is no OCR engine.

### 3.3 Reading the text layer

`docula-ingest` reads the text layer itself (`crates/docula-ingest/src/page/`), on top of the object model of `lopdf`, with the
text and graphics state of the PDF:

- **Operators:** `Tj`, `TJ`, `'` and `"`, placed by `Tm`, `Td`, `TD`, `T*`, `TL`, `Tc`, `Tw`, `Tz`, `Ts` and `cm`, on the page and
  in the form XObjects it draws (`Do`), down to 16 levels. Boxes follow the crop box and `/Rotate`, as the rendered page does.
- **What belongs together** is decided by the distance on the page between the end of a character and the start of the next one,
  in parts of the font size, whichever operator made it. Chrome, for example, places both halves of "11" on their own.
  - Below 0.18 the text goes on without a blank, also when the parts were not painted one after the other. So no two spans of a
    line touch, and the layout step can put a blank between any two of them.
  - From 0.18 on a blank stands there. A move by a `TJ` array adds it to the span, up to 1.0; after any other move, and from
    1.0 on, a new span begins, as in another column.
  - A blank that is written but takes less than 0.05 on the page is left out.
  - The character spacing of a string of two characters is a blank, because Ghostscript writes it so.
- **Characters:** a code is looked up in the `/ToUnicode` map of its font, then in its encoding and glyph names. Dingbats and the
  bullet of the font Symbol, which Word uses for lists, become bullets. Widths come from the font, or from the metrics of the
  standard fonts.
- **What is in doubt is marked** with confidence 0, and the review gate sends the document to a person, as with a region OCR
  could not read:
  - U+FFFD stands for a code without a known character (also one mapped to a private code point), an operand that
    is no text, and a content stream or form that cannot be followed to its end. When more than 15 % of the
    characters are unknown (`RouterConfig::max_replacement_char_ratio`), the page is read by OCR instead.
  - Digits that can be one number or two: 0.1 to 0.2 apart, more than 0.15 over each other, spaced out like a headline
    ("7 2 . 5 0"), in a pair with wide character spacing, or placed one by one in a font without widths.
  - Two parts with a gap between them that fit together as one number (DOCULA-69): up to 1.0 apart when the separator is
    printed at the gap ("12." and "50", "12" and ".50", "1," and "160.00"), and up to 0.4 apart when a group of thousands
    may follow ("1" and "160.00"). They stay two texts and are never joined, because columns can look the same. A quantity
    one blank before a price with three digits ("2 100.00") is marked too, unless the blank is written in the file. So programs
    that make blanks by moving, such as TeX, get more reviews. Also marked is a position before a quantity of two digits
    ("1." and "50"), but not a date with its year ("31. 12. 2026").
- **Digits in two sizes** ("$1" with a small "99", raised or on the line) are spans of their own, never "$199". The layout step
  joins them to "$1.99" or marks them ([docs/05](05_OCR_AND_SPATIAL_EXTRACTION.md), section 3.4). A printed separator in between
  ("12" and a small ".50") keeps the number together when both are on one line.
  The rule for two parts with a gap leaves them alone, unless a separator is printed at the gap: "2" and a smaller "100.00" are a quantity and a price.
- **What nobody sees is left out:** text beside the page (outside the crop box), and text and forms in a layer (optional content)
  that the default configuration of the document switches off. Layers with a visibility expression or a rule other than `AnyOn` are read.
- **The work is limited** for the whole document, because a file of 2 KB can ask for hours of it: 4 million units and 16 for every byte
  of its streams that are no pictures, where a unit is a byte to parse, an operator or an entry of a table and a character counts for four.
  A content stream may have 300,000 words and four for every packed byte, because the parser needs much memory for each.
  A page has at most 20,000 spans. What is beyond that is not read, and its page is marked.
- **Object streams** hold packed fonts, pages and links and are unpacked when the file is loaded. Together they may unpack to 4 MB
  (`RouterConfig::max_unpacked_objects`) and 16 bytes more for each packed byte, with a similar limit for words. A file with more is
  refused with `IngestError::UnpacksTooLarge`, and one with a broken object stream with `ParseError`, because pages could be
  missing. An entry without data that nothing in the file refers to is skipped. A generated file of 6000 pages with links needs 5.4 MB, 8 for each packed byte, and may use 15 MB; the PDFs that come with
  macOS and with crates need up to 11 KB. The pipeline checks a PDF this way before it renders it. `render_or_load_source`,
  `merge_document_source` and `segment_multi_document_source` only render, and `pdf_oxide` has no such limit: a file of 41 KB took
  2 GB there. Use the router first for files from strangers.
  Two ways around the limit are left, both inside `lopdf`: it unpacks an object stream again for each stream whose `/Length` is in it
  (a file of 13 KB took 5 seconds of CPU time and 2.3 GB), and it unpacks all object streams of an encrypted file before docula can add them up.
  Limit the memory of the process where that matters.
- **Bold text made by painting each character twice** is read once: the same character at most 0.08 of the font size from the one before it.
  Digits that lie further on top of each other, or are different, are marked.

Known limits: vertical writing is read, but its boxes are placed as if it ran to the right.
A gap of 0.2 or more in any other place is read as the blank it looks like, without a mark: "11" and "60.00" are two numbers, "To"
and "tal" two words, and a minus stands apart ("- 12.50"). So are a single decimal ("12." and "5"), three parts without a separator
("1", "160" and "00"), and the parts of a number when other text on the line starts between them. In a font without widths the parts of a word are always apart.

#### Annotations and form fields

The annotations of a page (`/Annots`), and the fields of a form, which are annotations too, are read with the page
(`crates/docula-ingest/src/page/annotation/`). Their text comes last in the text layer, each in its place on the page.

**What a reader of the page sees is its appearance** (`/AP /N`, for check boxes the state that `/AS` names). It is drawn like any
other form, fitted into `/Rect` with `/BBox` and `/Matrix` as ISO 32000, 12.5.5 says. The file also states a value: `/V` of a field,
also one inherited over `/Parent`, or `/Contents` of a note. Both are compared, without blanks:

| Appearance | Value | What is read |
|:-----------|:------|:-------------|
| shows text | the same | the text. A field of one line gets the blanks of the value, so digits in cells are one number |
| shows text | other text, or cleared | the appearance, in doubt |
| shows text | none | the appearance; in doubt if `NeedAppearances` is set |
| shows nothing | some | the value, in doubt unless `NeedAppearances` is set |
| missing | some | the value, one span for each line of it |
| anything | differs, and `NeedAppearances` is set | the value, because viewers show it; in doubt if the appearance shows other text |

"In doubt" is confidence 0, which sends the document to a person.

**A number in another format** is the same: `1234.5` in the file and "1,234.50", "$1,234.50" or "1.234,50 EUR" on the page. What the
page shows is read. The value has to be digits with at most one point; the shown text may have a minus, one currency, groups of
three digits, one decimal mark and zeros at its end. The digits are compared as text, so a rounded number is different. One separator with
three digits behind it counts as thousands only: 1234 is "1,234" and "1.234", and 1.234 shown as "1,234" goes to a person. So do
percentages, dates and amounts in brackets.

- **The place of text that has no appearance** is an estimate. Each line gets the height of a line in the font size of `/DA`, or of 12 points,
  from the top of `/Rect`, or in the middle for a field of one line. A line that the viewer would wrap stays one span. So a high field does not
  join the printed lines beside it. Signs of check boxes and marks for what was not read stand in the middle, in a line of 12 points.
- **Check boxes and radio buttons** are given as ☒ (on) or ☐ (off), whatever sign they show, and are in doubt if `/V` and `/AS`
  disagree. Push buttons are left out.
- **Choices:** the text of the chosen option, not its name in the file. A list shows all of its options at once; only the chosen ones
  are read.
- **Passwords** are never given. A field that has one is marked with U+FFFD.
- **Signatures:** the text of the appearance is read. A picture in it is not reported, as with any small picture on a page.
- **Stamps, drawings, marks and comments:** the text of the appearance is read. `/Contents` is what somebody has to say about the
  page, and the page does not show it, so it is given in doubt, if the page or the appearance does not hold the same text there. A stamp or
  a handwritten note (`Ink`) without any text, and a picture in a stamp, a note or a field, are marked with U+FFFD. Of a link only an
  appearance is read, and a popup is left out.
- **Text that somebody wants removed**, below an annotation of the kind `Redact` or `StrikeOut`, is still on the page and is read. A U+FFFD at its
  place sends the document to a person.
- **What nobody sees is left out**, as on the page: the flag `Hidden`, `NoView` without `Print`, a layer that is off, a rectangle without a size or
  beside the page. What is **only on the screen** (no `Print`) or **only on paper** is read in doubt: some programs forget the flag on
  fields that everybody sees. The renderer paints what is on the screen, so on a page that OCR reads such text is read like any other and is
  not in doubt. The flag `Invisible` counts only for kinds of annotations that ISO 32000 does not know. How many fields have no
  `Print` flag is not counted or reported.
- **A value that the page holds already**, as after flattening a form, is read once. It counts as held only when the words of the page
  stand where the value stands, not when the same word is somewhere else in the printed line: "No" in the field of "Smoker Yes / No ____" is
  kept. The place of a value without an appearance is only an estimate, so the page has to hold the whole value, and nothing else but lines
  to write on, in the field. If it holds more than that, both are given and the value is in doubt; so is a value with other text at its place.
  So it is when the same word stands beside the line to write on, such as the number of a row in front of it. Hidden text of the page does
  not count.
- **What cannot be read is marked** with U+FFFD: a missing or damaged entry, an appearance that cannot be placed or followed, a
  font with a damaged `/ToUnicode` map, a value that is no text, 31 or more fields above the one on the page, and a form that only a viewer can build
  (`NeedsRendering`, dynamic XFA).
- The work counts against the same limits as the page: 10 units for each entry, 100 more if it is not a link or popup, 16 for each piece
  of text at the same place and 4 for each byte of it, and 1 for each layer in a group of layers. When the limit is reached, the rest is not
  read and the page is marked. An annotation that is listed twice is read once.

**Whether a page is digital is decided by its own text**, so the scan of a form with fields on it is still read by OCR. Annotations count
only when the page draws nothing else but text. `pdf_oxide` renders the appearances, so OCR sees them. What is not in the picture (a value
without an appearance, a comment) comes in `PageRoute::NeedsOcr::undrawn_text` with confidence 0, and the pipeline adds it to what OCR
reads. U+FFFD there stands for a value that differs from what is shown. `PageRoute::BornDigital` has the same field; there the text is in
`text_layer` too, and the field is for callers that render the page and read the picture. `reconstruct_and_extract` and
`segment_and_extract_batch` do that, and send the document to a person when the field is not empty. The text itself is not in their result.
`extract_from_buffer` gets only a picture, so its caller has to look.

Known limits: a line or area painted by an annotation over text of the page does not hide that text. A field that no page lists in `/Annots` is
not looked for. The flag `NoRotate` is not followed. On a page that OCR reads, a password field whose appearance shows the password in clear is read
like any other print.

#### Why not `pdf_oxide`

`docula-preprocess` renders pages with `pdf_oxide`, which can also extract text. It was considered for the text layer (version
0.3.78, read and tried on the same files) and not used, because it does not say what it leaves out:

- **It reads amounts well.** `extract_text` gave all 22 numbers of an invoice printed by Chrome in each of eight fonts, and those of
  files from reportlab, fpdf2, cairo, WeasyPrint, matplotlib and PyMuPDF, except for letter-spaced text and an amount in two font sizes. Positions of characters and
  areas of pictures are there too. One hand-written file with "110.00" in three parts gave "1 10.00", without a mark.
- **Lost text is not reported.** A content stream cut off in the middle, a missing content stream, and text in a form 20 levels
  down gave the text before it and `Ok`, with no U+FFFD. By its source it stops at 10 levels, 500 forms and 32,767 bytes of a string; the last
  only writes to the log. A string of 1,000,000 characters came back with 32,767.
- **Characters that are not known** are left out of `extract_text` and `extract_spans` unless a setting for the whole process is
  changed: a line "Sum 1234 EUR" whose digits have no known character came back as "Sum EUR". `extract_chars` does give U+FFFD.
  A glyph with the unknown name `g12` was given as "a", its code, without a mark.
- **Hidden text looks like any other.** `TextChar` and `TextSpan` have neither the rendering mode nor the opacity, and nothing says
  whether a picture was painted over a character. The check for scans with a text layer needs all three.
- **The work is not limited enough.** A file of 19 KB with 100,000 pictures and short texts took 10 seconds of CPU time in a release build
  (less than 0.1 here, and the page goes to OCR).

If a later version reports what it leaves out and gives the rendering state of a character, this is worth another look: the reader
here could then become a thin layer above it.

---

## 4. Module Deliverables & Outputs

The Ingestion & Routing module outputs a vector of `RoutedPageTask` objects:

```rust
pub struct RoutedPageTask {
    pub page_index: usize,
    pub task_type: PageExecutionType,
}

pub enum PageExecutionType {
    /// Spatial text is already extracted directly from digital vector stream
    ReadyText(SpatialPageData),
    /// Needs rasterization (Module 02) followed by OCR (Module 03)
    RequiresRasterization { page_num: u32, doc_bytes: Vec<u8> },
    /// Image already decoded; needs preprocessing (Module 02) and OCR (Module 03)
    RequiresOcr(image::DynamicImage),
}
```

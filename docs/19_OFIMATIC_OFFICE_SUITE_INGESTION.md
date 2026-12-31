# Module 19: Pure-Rust Ofimatic & Office Suite Ingestion Engine

## 1. Overview & Purpose

The **Ofimatic & Office Suite Ingestion Engine** extends `docula` beyond PDF and raster image formats to natively ingest, inspect, and extract structured data from popular office and productivity documents:
- **Spreadsheets & Tabular Data**: Microsoft Excel (`.xlsx`, `.xls`), OpenDocument Spreadsheet (`.ods`), and delimited data (`.csv`, `.tsv`).
- **Presentations**: Microsoft PowerPoint (`.pptx`, `.ppt`), OpenDocument Presentation (`.odp`).
- **Word Processing & Documents**: Microsoft Word (`.docx`, `.doc`), OpenDocument Text (`.odt`), and rich/plain text (`.rtf`, `.txt`).

In enterprise financial and operational environments, invoices, purchase orders, financial reports, and shipping manifests routinely arrive as spreadsheets or presentation slide decks rather than compiled PDFs. 

Treating office documents as scanned images and running optical OCR would be inefficient, lossy, and noisy. Instead, office documents are born-digital, highly structured artifacts. This module implements a **pure-Rust, zero-FFI parsing architecture** leveraging `zip`, `quick-xml`, and streaming parsers to reconstruct 2D spatial layouts, cell coordinates, and slide decks directly into `docula`'s spatial model (`SpatialSpan`, `BoundingBox`, `PageRoute::BornDigital`).

```mermaid
flowchart TD
    In[DocumentSource: OfficeBytes / OfficePath] --> Detect{Detect Office Format}
    
    Detect -->|Spreadsheet: XLSX, CSV, TSV, ODS| SpreadParse[SpreadsheetReader]
    Detect -->|Presentation: PPTX, ODP| PresParse[PresentationReader]
    Detect -->|Word Processing: DOCX, ODT, TXT| DocParse[WordProcessingReader]
    
    SpreadParse --> GridMap[Tabular Grid & Cell Projection]
    PresParse --> SlideMap[Slide Geometry & Shape Projection]
    DocParse --> TextFlowMap[Paragraph & Heading Flow Layout]
    
    GridMap --> BornDigitalRoute[PageRoute::BornDigital with Native SpatialSpans]
    SlideMap --> BornDigitalRoute
    TextFlowMap --> BornDigitalRoute
    
    BornDigitalRoute --> PreprocessBuffer[OfficeRasterizer: tiny-skia Synthetic Render]
    PreprocessBuffer --> Downstream[DoculaPipeline: Vision Codes, Spatial Map & LLM Extraction]
```

---

## 2. Technical Stack & Pure-Rust Dependencies

| Crate       | Target Version | Purpose                                                                                     | Zero-FFI Status |
|:------------|:---------------|:--------------------------------------------------------------------------------------------|:----------------|
| `zip`       | `^9.1`         | Pure-Rust ZIP archive decompression for OOXML (`.xlsx`, `.pptx`, `.docx`) and ODF (`.ods`). | 100% Pure Rust  |
| `quick-xml` | `^0.42`        | Streaming SAX/StAX zero-copy XML event parser for high-speed OOXML stream traversal.        | 100% Pure Rust  |
| `encoding_rs` | `^0.8`      | Code pages of `.rtf` files.                                                                 | 100% Pure Rust  |
| `csv`       | `^1.4`         | High-throughput pure-Rust RFC 4180 CSV/TSV delimited tabular reader.                       | 100% Pure Rust  |
| `tiny-skia` | `^0.11`        | 2D software vector rendering of spreadsheet grids and slide geometry for visual buffers.     | 100% Pure Rust  |

---

## 3. Core Architecture & Abstractions

### 3.1 Format Classification & Typing (`docula-core`)

The `OfficeFormat` enum categorizes ofimatic documents into domain verticals:
- `OfficeFormat::Spreadsheet(SpreadsheetSubtype)`: `Xlsx`, `Xls`, `Ods`, `Csv`, `Tsv`.
- `OfficeFormat::Presentation(PresentationSubtype)`: `Pptx`, `Ppt`, `Odp`.
- `OfficeFormat::WordProcessing(WordSubtype)`: `Docx`, `Doc`, `Odt`, `Rtf`, `PlainText`.

`DocumentSource` is extended with:
- `DocumentSource::OfficeBytes { format: OfficeFormat, data: Vec<u8> }`
- `DocumentSource::OfficePath { path: PathBuf, format: OfficeFormat }`

With automatic sniffing based on file extensions and binary magic headers (e.g., PK ZIP headers with OOXML content types).

### 3.2 Spatial Grid & Geometry Projection (`docula-ingest`)

1. **Spreadsheets (`.xlsx`, `.csv`, `.tsv`, `.ods`)**:
   - Each sheet corresponds to an 0-indexed page in `DocumentRoutingReport`. `.xlsx` sheets are in the order of
     `xl/workbook.xml`, hidden ones too; without that part they are in the order of the numbers in their file names.
   - Grid layout coordinates $(col, row)$ are projected onto normalized $[0.0, 1.0]$ bounding boxes based on relative row heights and column indices.
   - Cells carry their text value and alphanumeric cell coordinates (e.g. `A1`, `B2`). A formula gives its stored result.

2. **Presentations (`.pptx`, `.odp`)**:
   - Each slide corresponds to an 0-indexed page. `.pptx` slides are in the order of `ppt/presentation.xml`.
   - The paragraphs of a slide stand below one another in the order of the file; the places of the shapes are not used.

3. **Word Processing Documents (`.docx`, `.odt`, `.txt`)**:
   - Paragraphs, table rows, and headings flow downward sequentially with proportional bounding boxes.

### 3.3 Synthetic Visual Rasterization (`docula-preprocess`)

`OfficeRasterizer` uses `tiny-skia` to render the spatial layout of an office sheet or slide into an RGBA `PageRasterBuffer`:
- Cell borders and table grid lines are drawn with vector strokes.
- Text blocks are represented visually.
- This guarantees compatibility with:
  - Document screenshot generation (`capture_page_screenshot`).
  - Region-of-interest cropping (`PdfRegionCropper` / `ImageCrop`).
  - Optical code detection (`OpticalCodeDetector`).

### 3.4 What is read, and what is not

The text comes out whole, or the document says what was not read. There are three ways:

| What happens | When |
|---|---|
| `IngestError::OfficeFormat`, which names the part | XML that is broken or cut off, also in a part beside the body; RTF that is cut off; a sheet or slide that the list names and the file does not have; repeated `.ods` cells that would take more than 32 MB |
| U+FFFD in the text, confidence 0, `Doubt::UnreadableText` | an unknown reference (`&euro;`) or one that is no character (`&#0;`); a character of a symbol font (`w:sym`, the private use area of Unicode); an RTF code without a known code page; a cell with a number of a shared string that does not exist; an `.xlsx` formula without a stored result, or with the result 0 in a workbook that is to be calculated when it is opened (`fullCalcOnLoad`); an `.ods` cell with a value or formula but no text |
| A line of its own with U+FFFD, confidence 0, `Doubt::UnreadPicture` or `Doubt::UnreadPart` | see the table below |

Confidence 0 sends the document to review, and the reason quotes the cause (`docs/13`, section 3.1). `SpreadsheetSheet::unread`
holds the causes of a sheet. What stands beside the pages, such as headers, is noted on the first page.

| Format | Read | Noted, but not read |
|---|---|---|
| all | references (`&amp;`, `&#8364;`), CDATA, tabs, line breaks, text boxes | pictures, charts, diagrams, embedded objects |
| `.docx` | the body with its tables, fixed hyphens, inserted text | headers, footers, footnotes, endnotes, comments, deleted and moved text, formulas, inserted files (`altChunk`), old check boxes and lists, WordArt of old versions |
| `.odt` | the body, footnotes and their numbers on lines of their own | headers, footers, comments, tracked changes, form fields |
| `.rtf` | the body, `\'hh` in the code page of its font, `\u`, signs such as `\emdash` | headers, footers, footnotes, comments, deleted text, text boxes, formulas, check boxes and lists of forms |
| `.pptx` | the slides | speaker notes, comments, texts and pictures of layouts and masters that are no placeholders |
| `.odp` | the slides, speaker notes too | the texts of header, footer and date |
| `.xlsx` | cells with shared, direct and calculated texts, also without a place (`r`) | headers, footers, comments, drawings |
| `.ods` | cells, each repeated one (`number-columns-repeated`, `number-rows-repeated`) | headers, footers, comments, text in shapes, tracked changes |

A header or footer that holds only the number of the page or the name of the sheet is no reason in `.xlsx` and `.ods`,
because LibreOffice writes one into every file. Most Word files with a logo or a page number in the footer go to review.

Limit the memory of the process when the files come from strangers: a small file can unpack to a very large one.

**Known limits**, which nothing in the result tells:

- `.xlsx`: a cell has the value that the file stores, not what Excel shows. A date is a number of days (46387), 16 % is 0.16,
  TRUE is 1, and the currency signs and leading zeros of a format are missing.
- Raised digits stand directly beside the others: 12 and a raised 50 are 1250.
- `.csv` files must have commas between the fields. With semicolons, `100,50` is cut in two.
- The numbers and bullets of lists in `.docx`, `.odt`, `.pptx` and `.odp` are made by the program and are not read.
- `.odp`: texts and pictures of master pages. A picture that is only a background, in `.odt`, `.odp` and `.ods`.
- Text that is struck out or has the format "hidden", and hidden sheets and slides, are read like the others.
- The cells of a table in `.docx`, `.odt` and `.pptx` are lines below one another, not a row.

---

## 4. Acceptance Criteria & Definition of Done

1. **Format Support**:
   - Parse valid `.xlsx` spreadsheets, resolving shared strings and worksheet cells into spatial spans.
   - Parse `.csv` and `.tsv` files into structured rows and normalized spatial grid spans.
   - Parse `.pptx` presentations, mapping slides to pages and slide shapes to spatial spans.
   - Parse `.docx` documents, mapping paragraphs and tables to spatial spans.
   - Parse `.ods` and `.odt` OpenDocument XML files.
2. **Precision & Zero OCR Jitter**:
   - Extracted text from born-digital office files must be 100% exact character-for-character with zero OCR hallucination, and what is not read must be noted (section 3.4).
3. **Pipeline Integration**:
   - `DoculaPipeline::process_document` accepts any office `DocumentSource`, parses spatial layout, generates synthetic buffer, and extracts strongly typed domain structs via LLM backends.
4. **Code Quality & Complexity**:
   - Zero `unwrap()` or `expect()` in library production code.
   - Cyclomatic complexity $\le 15$, Cognitive complexity $\le 20$, function length $\le 80$ lines.
   - 100% Pure Rust, Zero-FFI.

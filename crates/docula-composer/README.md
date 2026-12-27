# docula-composer

Multi-shot document reconstruction (several photos of one document into one page) and single-shot multi-document instance segmentation (one photo of several documents into several pages).

## Key types

`DocumentReconstructor`, `ReconstructionConfig`, `StitchMode`, `RegistrationMethod`, `MultiDocumentSegmenter`, `SegmentationConfig`, `Segmentation`, `DroppedRegions`, `JoinedDocument`, `JoinReason`

## What a segmentation tells

`MultiDocumentSegmenter::segment_from_*` returns `Segmentation { documents, dropped, joined }`.

- `documents`: the documents in reading order, or the whole picture if no region looks like a document.
- `dropped`: how many regions were left out and why (`DroppedRegions`).
- `joined`: the documents that may be several receipts which were not told apart, as `JoinedDocument { index, reason }`; `index` is the place in `documents`. A caller that expects one receipt in each document refuses these or sends them to review.

| `JoinReason` | What the photo shows | Why it is one document |
|---|---|---|
| `NoLegibleText` | Two or more receipts on a dark mat, folder or tray. The table has grain or a pattern, or is of another brightness than the receipts, and no receipt has a few lines of legible text. | The grain looks like print, so the table looks like a page with a dark panel. |
| `NarrowMargin` | Two or more receipts with text on a mat that is seen around them by less than 1 % of the picture (the square root of its pixels). | The mat looks like the lines of boxes printed on a page. |

Not reported: a sheet of paper on a plain ground, with or without ruled tables, dark heads, panels with white fields or framed paragraphs; one receipt alone on its mat; receipts that touch or lie straight on a bright table (they are one document, as before).

Known false alarms: a page with two or more fields of another colour in a dark panel, a page with such a panel in a photo with much noise, and a sheet without other print that has two or more framed blocks of text.

Not reported although joined: receipts without legible text on a narrow mat on a table that is as bright and smooth as they are.

All of this is measured on drawn pictures. `tests/fixtures/photos/README.md` says which photos are missing.

## Specification

- [Module 09: Multi-Image Stitching & Overlap Deduplication](../../docs/10_IMAGE_STITCHING_AND_DEDUPLICATION.md)

## Internal dependencies

`docula-core`, `docula-preprocess`, `docula-vision-codes`

Part of the [docula](../../README.md) workspace. Licensed under MIT OR Apache-2.0.

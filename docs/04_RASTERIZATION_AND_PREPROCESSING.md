# Module 02: Rasterization & Image Preprocessing

## 1. Overview & Purpose

When a document page is classified as scanned or provided as a raw image, optical character recognition (OCR) models require high-contrast, normalized, and correctly oriented pixel tensors. Real-world documents exhibit physical degradation:
- Rotational skew (e.g., mobile camera captures, crooked scanner feeders).
- Low contrast, uneven lighting, shadows, and watermarks.
- Non-optimal resolution (DPI too low for fine tabular numerals or too high for neural inference throughput).

To adhere strictly to the zero-FFI, pure-Rust mandate, this module completely replaces legacy C++ dependencies (`pdfium`, `poppler`, `OpenCV`, `Leptonica`) with the **`oxipix`** image-processing kernels and pure-Rust engines (`pdf_oxide`, `tiny-skia`, `image`).

```mermaid
flowchart LR
    subgraph Rasterization["Pure-Rust PDF Rasterization"]
        PDFPage[Scanned PDF Page Stream] --> PdfOxide[pdf_oxide: tiny-skia + fontdb + rustybuzz]
        PdfOxide --> Pixmap[64-Byte Aligned oxipix::FrameBuffer]
    end

    subgraph Preprocessing["oxipix & oxipix Hardware Accelerated CV Pipeline"]
        RawImg[oxipix FrameBuffer] --> Deskew["Deskew: Hough Line Transform (oxipix / SIMD)"]
        Deskew --> Binarize["Adaptive Binarization: Otsu & Local Mean (oxipix)"]
        Binarize --> Morph["Morphological Cleaning & Shadow Suppression (oxipix)"]
        Morph --> Resample["Rescaling & Normalization (image)"]
        Resample --> ModelTensor["Normalized OCR-Ready Tensor Buffer"]
    end

    Pixmap --> RawImg
```

---

## 2. Technical Stack & Pure-Rust Dependencies

| Crate | Version Target | Purpose | Zero-FFI Guarantee |
|:---|:---|:---|:---|
| **`oxipix`** | after `0.2.1` (git, pinned commit) | **Sovereign hardware-accelerated pixmap & patent-clean codec engine.** 64-byte aligned `FrameBuffer<Rgba8, Shared>`, zero-allocation `SubPixView`, and pure-Rust ISO/IEC 10918-1 JPEG/PNG codecs. | **100% Pure Rust (`fail0 + Clippy0`)** |
| **`pdf_oxide`** | `^0.3` (features: `rendering`) | Sovereign pure-Rust PDF parser and `tiny-skia` based high-fidelity rasterizer. | **100% Pure Rust** |

---

## 3. Detailed Architecture & Mechanisms

### 3.1 Pure-Rust PDF Rasterization (`pdf_oxide` with `tiny-skia` & `oxipix`)

`pdf_oxide` includes a production-ready rendering pipeline built on `tiny-skia`, `fontdb`, and `rustybuzz`. It interprets PDF vector graphics, font glyph outlines, and inline raster images, rendering them directly into a 64-byte aligned `oxipix::FrameBuffer` without intermediate buffer cloning or external C dependencies.

```rust
use pdf_oxide::{PdfDocument, RenderOptions};
use oxipix::{FrameBuffer, Rgba8, state::Shared};

pub fn rasterize_pdf_page(pdf_bytes: &[u8], page_num: u32, target_dpi: f32) -> Result<FrameBuffer<Rgba8, Shared>, DocumentError> {
    let doc = PdfDocument::from_bytes(pdf_bytes)?;
    let page = doc.get_page(page_num)?;
    
    let render_opts = RenderOptions::builder()
        .dpi(target_dpi)
        .render_annotations(true)
        .build();
    
    let pixmap = page.render_pixmap(&render_opts)?;
    // Zero-copy wrapping of tiny-skia pixel buffer into 64-byte aligned oxipix frame
    let frame = FrameBuffer::<Rgba8>::from_raw_parts(
        pixmap.width(),
        pixmap.height(),
        pixmap.take_data(),
    )?.freeze();
        
    Ok(frame)
}
```

All kernels below are functions of [`oxipix`](https://github.com/yasuomaidana/oxipix), which are compared with OpenCV. A
kernel that oxipix lacks is implemented there, not here; `scripts/check-oxipix-usage.py` checks that in CI, and
`scripts/oxipix-allowlist.toml` lists the places that still wait for one.

### 3.2 Deskewing via Hough Line Detection (`oxipix`)

Text lines that are not level degrade reading and the grouping into rows. `HoughDeskewFilter` finds the tilt of a page to a
tenth of a degree, up to 43.9 degrees to either side, and turns the page upright with `warp_affine`. White fills the corners.

1. Find the edges of the page (`canny`). A side above 4000 pixels is shrunk first. The thresholds suit dark print. When
   the steps below find no direction, they are repeated once with lower thresholds, see "Faint print" below. A picture with
   fewer than 1000 edge pixels has no direction: a few grains of the paper lie on one line by chance. This also leaves
   cuttings alone that are less than about 180 pixels wide and high and hold only a few words.
2. For every direction in steps of 0.1 degrees, sort the edge pixels onto parallel lines and add up the squares of the
   counts (`hough_sharpness`). The sum is large when the pixels gather on few lines.
   The rows are counted in up to three upright strips of the page, each at least 250 pixels wide, and the sums added. On a
   page with columns a slightly slanted line can join a row on the left with the next row on the right; it is longer than
   both, but no strip holds much of it.
3. Multiply the sum along a direction by the sum across it: a page shows its tilt in its rows and in its columns. The
   best tilt has the largest product, and 2 degrees away on both sides the product must be smaller by the factor 1.2 (1.15
   for a tilt above 2 degrees).
4. Tilts up to 2 degrees are looked at first, and level counts as the best when it comes within 3 % of it. So a level chart
   stays level although its curves may line up better than its axes.
5. A tilt above 2 degrees is not believed when the product at level is larger by 2 % than 2 degrees away from it: then
   something on the page is level, and the rest is a stamp or a drawing.
6. The product must still fall by the factor 1.2 when the four longest lines of each direction count no more than the fifth.
   The edges of a sheet on a table and a few slanted edges in a photograph are long, but they say little about the print.

A page that fails step 1, 3, 5 or 6 stays as it is. So does one whose tilt moves the end of a row by less than 2.5 pixels,
because turning softens every letter: that is 0.1 degrees on a letter page at 100 or 150 dpi, and 0.3 on a picture 400 pixels
wide. The OCR engine reads tilted pages by itself (docs/05), so these pages are not lost.

| Page | What happens |
|---|---|
| Level text, table, form, receipt or chart, also in columns | Stays as it is |
| Level page with columns at 50 to 72 dpi | Nearly always stays; 4 of 36 were turned by 0.4 or 0.5 degrees, because their strips are too wide to part the columns |
| Level page with a slanted stamp or label | Stays when it has some lines of print. With one to three short lines it can be **turned to the label** (13 of 83 generated pages, by 9 to 37 degrees) |
| Level handwriting, a few words | Nearly always stays; can be turned by up to 1 degree when its lines slope (2 of 115 pages of handwriting, 2 of 116 with a few words) |
| Tilted full page of text, table, ledger, form, barcode label; also with noise, uneven light or on a dark table | Levelled to 0.1 degrees; a tilt of 0.2 can be taken for level |
| Level page with four or five columns, each a step lower than the last | Can be turned by 0.3 to 1.3 degrees (4 of 34) |
| Tilted page with a slanted stamp and up to a dozen short lines | Often **turned to the stamp** (62 of 145). An invoice with a stamp is levelled |
| Tilted page with a few words or short lines | Often stays; a tilt below a degree can be taken for level |
| Tilted page with faint print | Levelled like dark print when the page is clean; on photographs about half of the pages with print 40 to 60 grey levels from the paper stay; see below |
| Level page with faint print on a table with strong stripes | Nearly always stays; can be **turned to the stripes** when they lean by a degree or two (1 of 151) |
| Blank sheet, also with grain, shadow and creases | Stays |
| Print of 5 pt at 150 dpi, soft or noisy | Can stay |
| Photograph of crumpled paper (`receipt-v2.png`, `receipt-v3.png`) | Stays |
| Photograph or drawing without text | Nearly always stays. 59 of 60 wallpapers used to choose the limits did, one with soft parallel stripes was **turned** to them by 10 degrees; all of 123 others stayed |
| Tilted chart without text | Levelled, or stays, or is **turned to its curves** when many of them run parallel |

Near 45 degrees rows and columns cannot be told apart. Except for the fixtures and the photographs these pages were
generated, not scanned; noise, blur and uneven light were added by calculation.

**Faint print**, such as that of a faded thermal receipt, gives no edges at the thresholds that suit dark print (50 and
150). The range of grey levels in the picture does not help: a receipt on a dark table has a wide range, however faded it is.
So the filter first searches with these two, and only when that finds no direction it measures how much darker the print is
than the paper right beside it. `black_hat` with a radius of 12 pixels keeps only dark spots up to 24 pixels wide, which
leaves out the table, the edge of the sheet and shadows. The contrast is the level that one pixel in 20 exceeds. The upper
threshold of the second search is 1.8 times the contrast, at least 27, and the lower one a third of it. On a picture with
little print this contrast is that of the grain of the paper or of the stripes of the table. So the second search believes a
direction only when it shows both in the rows and in the columns, by 2 % against 2 degrees to either side: print does that,
stripes line up in one direction only.

Generated pages that were not used to choose these numbers, tilted by 0.4 to 39.7 degrees; right or within 0.35 degrees,
before and now. "Photographed" pages have fading that differs over the page, uneven light, a shadow, grain, noise and JPEG
traces, and most lie on a dark or a bright table; the grey levels are those of the least faded print in the best light.

| Grey levels between print and paper | Clean page | Photographed page |
|---|---|---|
| 180 (dark) | 118, now 127 of 129 | 39, now 65 of 69 |
| 80 | 9, now 121 of 122 | 2, now 63 of 73 |
| 60 | 0, now 115 of 120 | 0, now 38 of 62 |
| 50 | 0, now 149 of 156 | 0, now 45 of 80 |
| 40 | 0, now 131 of 135 | 0, now 30 of 65 |
| 30 | 0, now 136 of 151 | 0, now 17 of 57 |

Of the photographed ones that are not right one is turned wrongly, the others stay as they are. Another threshold would find
few of them: on the pages used for choosing, the best of seven thresholds for each page levelled 148 of 209 with print 40 to
60 levels from the paper, the rule 128. On a table with strong stripes the filter can follow the stripes: 9 of 62 tilted
pages end at a wrong angle.

Of 941 level pages of 28 kinds, most of them faint and photographed, 2 are turned that used to stay: a form on a table whose
stripes lean by 1.1 degrees, and a delivery note with a slanted label. Such a label beside one to three short lines turns
faint level pages (7 of 99) as it turns dark ones.

### 3.3 Binarization (`oxipix`)

`AdaptiveBinarizeFilter` gives black and white:

- `adaptive(radius)` compares each pixel with the mean of the window around it (`adaptive_threshold`, equal to OpenCV's
  `adaptiveThreshold` with `C = 2`), which removes shadows and lighting gradients. The radius is 1 to 1023; anything else is an
  error. Beyond the border the window repeats the edge pixels.
- `otsu()` uses one level for the whole page (`otsu_level`). A page of one single grey level comes out white.

The native OCR engine reads the colour picture better than a binarized one, so binarization is for other uses.

### 3.4 Resampling (`oxipix`)

`SimdResizeFilter` equals OpenCV: an axis that shrinks averages the area under each new pixel (`resize_area`,
`INTER_AREA`), so thin strokes fade evenly instead of vanishing, and an axis that grows is bilinear (`resize`, `INTER_LINEAR`).

### 3.5 Pixel buffers and `oxipix`

`PageRasterBuffer` keeps wrapping `image::RgbaImage`. The planned migration to `oxipix::FrameBuffer` and an in-tree JPEG encoder was cancelled (DOC-1101..1104, see [DEV_STATUS.md](../DEV_STATUS.md)); JPEG crops use the `image` crate. `oxipix` is used for `mosaic`, `vectorize` and the image-processing kernels.

---

## 4. Module Deliverables & Outputs

The module outputs a normalized `PreprocessedImage`:

```rust
use oxipix::{FrameBuffer, Luma8, state::Shared};

pub struct PreprocessedImage {
    pub original_width: u32,
    pub original_height: u32,
    pub processed_buffer: FrameBuffer<Luma8, Shared>,
    pub rgb_normalized_tensor: Vec<f32>, // Shape: [1, 3, H, W] for model inference
    pub scale_factor_x: f32,
    pub scale_factor_y: f32,
}
```

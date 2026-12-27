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

Text lines that are not level degrade reading and the grouping into rows. `HoughDeskewFilter` finds the edges of the page
(`canny`), takes the 100 strongest straight lines through them (`hough_lines`), and looks for the direction that most of
them share between -43 and +43 degrees. That direction is refined to a tenth of a degree and `warp_affine` turns the page
upright. White fills the corners.

The page stays as it is when fewer than one in five lines agree. That is the case for `receipt-v2.png` and `receipt-v3.png`,
photographs of crumpled paper: a wrong guess would make them unreadable. Near 45 degrees lines and columns cannot be
told apart. Very dense print that is tilted by a fraction of a degree can also stay as it is, because `hough_lines` counts
whole degrees. The OCR engine reads tilted pages by itself (docs/05), so a page that is left alone is not lost.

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

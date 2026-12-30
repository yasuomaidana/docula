# Module 09: Multi-Image Stitching & Overlap Deduplication

## 1. Overview & Purpose

In real-world mobile and edge document capture, long physical invoices, continuous receipts, or large blueprints cannot fit into a single camera frame. Users capture these documents by taking multiple overlapping photos (e.g., top, middle, and bottom sections).

Handling multi-image sets presents two major challenges:
1. **Geometric & Visual Distortion:** Photos have slight perspective shifts, uneven zoom, shadows, and angular skew.
2. **Duplicate Line Items & Hallucinated Repeats:** Overlapping regions capture identical line items twice. If fed blindly into Step 2, the LLM will duplicate financial entries (e.g., doubling the invoice total or repeating line items).

`Docula` solves this using a **Dual-Layer Merge Strategy** powered by `oxipix`:
1. **Layer A: Geometric / Visual Keypoint Stitching** (Pixel Level via `oxipix`)
2. **Layer B: Fuzzy Spatial Text Overlap & Line-Item Deduplication** (OCR & Spatial Level)

```mermaid
flowchart TD
    subgraph MultiInput["Input: Set of Overlapping Images"]
        Img1["Image 1 (Top Section)"]
        Img2["Image 2 (Middle Section)"]
        Img3["Image 3 (Bottom Section)"]
    end

    subgraph StrategyA["Strategy A: Visual Stitching (Pixel-Level via oxipix)"]
        ORB["ORB Features (oxipix)"]
        ALIGN["Place of Each Photo, Corrected Block by Block (oxipix)"]
        SeamBlend["Seam Blending & Vertical Mosaic Stitch (oxipix)"]
    end

    subgraph OCRStage["OCR Extraction"]
        PPOCR["PP-OCRv6 Text Extraction"]
    end

    subgraph StrategyB["Strategy B (planned, not built): Spatial Text Overlap Reconciliation (Token-Level)"]
        NGram["N-Gram Sliding Window Alignment"]
        Levenshtein["Fuzzy Levenshtein Edit Distance Matcher"]
        BoundaryMerge["Coordinate Space Unification & Duplicate Line Pruning"]
    end

    subgraph Step2Ready["Step 2: Clean Structured Extraction"]
        DeduplicatedDoc["Deduplicated Spatial Layout Document"]
        LLMExtract["Step 2: Typed Struct Extraction (candle / tract)"]
    end

    Img1 & Img2 & Img3 --> ORB
    ORB --> ALIGN --> SeamBlend
    SeamBlend -->|Successful Mosaic| PPOCR --> Step2Ready
    
    ALIGN -->|Photos that do not fit together| Refused["Error AlignmentFailed"]
    Img1 & Img2 & Img3 -.->|Planned, not built| IndepOCR["Independent Per-Image OCR"]
    IndepOCR --> NGram --> Levenshtein --> BoundaryMerge --> DeduplicatedDoc --> LLMExtract
```

---

## 2. Technical Stack & Pure-Rust Dependencies

| Crate | Version Target | Purpose | Zero-FFI Guarantee |
| :--- | :--- | :--- | :--- |
| **`oxipix`** | `0.2.1` (git) | `oxipix::mosaic`: strip overlap detection, drift estimation, feathered stitching and panorama registration (ORB features, block correlation, homographies). | **100% Pure Rust** |
| **`imageproc`** | `^0.25` | Auxiliary pixel math and geometric coordinate manipulation. | **100% Pure Rust** |
| **`strsim`** | `^0.11` | Pure-Rust fuzzy string matching (Levenshtein, Jaro-Winkler, Damerau-Levenshtein) for text overlap scoring. | **100% Pure Rust** |
| **`rayon`** | `^1.10` | Parallel per-image OCR and pairwise string alignment across multi-image sets. | **100% Pure Rust** |

---

## 3. Dual-Layer Merging & Deduplication Mechanisms

### 3.1 Layer A: Visual Keypoint Stitching via `oxipix` (Pixel Level)

`DocumentReconstructor` (`docula-composer`) joins overlapping pictures of one document with `oxipix::mosaic` before OCR:

- **Photos taken by hand** (`StitchMode::PlanarHomography`): `stitch_panorama` proposes a place for each photo from ORB features, corrects it block by block, and compares the pictures there. The photos may be turned, lean and be unevenly lit. They work from about 2 megapixels on, so also as messenger apps send them. Let neighbouring photos share at least a quarter of their height. Photos that do not fit together are refused with `ComposerError::AlignmentFailed`. Limits: rows that are printed exactly alike can be mistaken for one another. Two documents that differ in one digit can be joined, and a whole amount that differs is sometimes missed. With faded print and noise, two receipts of one shop can be joined although the goods differ. Very noisy or smoothed photos are often refused, mostly below 7.7 megapixels. Exact cuts of one picture can be refused too; `StitchMode::VerticalStrip` is the mode for them.
- **Straight strips**, such as scans and screenshots (`VerticalStrip`, `HorizontalStrip`, `Auto`): the overlap with the smallest difference wins, and the seam is blended. These modes always join, also pictures that do not belong together.

---

### 3.2 Layer B: Spatial Text Overlap & Deduplication (OCR Level)

If photos suffer from extreme perspective changes, focal distortion, or reflections, visual stitching may introduce blur. In this case, `Docula` executes **Spatial Text Overlap Reconciliation**:

1. **Independent Parallel OCR:** Each image is processed through PP-OCRv6 independently, generating separate spatial text blocks.
2. **$N$-Gram Sliding Window Search:** The engine extracts a rolling window of text lines from the bottom of Document $N$ and compares them against lines from the top of Document $N+1$.
3. **Fuzzy Levenshtein Edit Distance:**
   $$\text{Similarity}(S_1, S_2) = 1.0 - \frac{\text{LevenshteinDistance}(S_1, S_2)}{\max(|S_1|, |S_2|)}$$
   Lines with $\text{Similarity} \ge 0.85$ (accounting for minor OCR typos in repeated lines) are flagged as **Overlapping Boundary Text**.
4. **Coordinate Space Fusion & Pruning:** 
   - Duplicate header/footer lines and repeated line-item rows in the overlap zone are pruned.
   - The bounding boxes of the non-overlapping segments are offset by $Y_{\text{offset}} = Y_{\text{match}_1} - Y_{\text{match}_2}$ to produce a continuous spatial coordinate layout.

```rust
use strsim::normalized_levenshtein;

pub struct TextOverlapMerger {
    pub similarity_threshold: f64, // e.g. 0.85
    pub min_matching_lines: usize, // e.g. 2 consecutive matching lines
}

impl TextOverlapMerger {
    pub fn merge_spatial_blocks(
        &self,
        top_page: SpatialPageData,
        bottom_page: SpatialPageData,
    ) -> SpatialPageData {
        let top_lines = top_page.extract_lines();
        let bottom_lines = bottom_page.extract_lines();

        // Find longest common fuzzy substring of lines
        if let Some((top_idx, bottom_idx)) = self.find_overlap_anchor(&top_lines, &bottom_lines) {
            let mut merged_blocks = Vec::new();

            // 1. Keep top page blocks up to top_idx
            merged_blocks.extend(top_page.blocks_up_to_line(top_idx));

            // 2. Calculate vertical coordinate offset
            let y_offset = top_lines[top_idx].bbox.bottom_right.1 - bottom_lines[bottom_idx].bbox.top_left.1;

            // 3. Append bottom page blocks starting strictly after bottom_idx (skipping duplicates)
            for mut block in bottom_page.blocks_after_line(bottom_idx) {
                block.bbox.top_left.1 += y_offset;
                block.bbox.bottom_right.1 += y_offset;
                merged_blocks.push(block);
            }

            SpatialPageData::from_merged(merged_blocks)
        } else {
            // No confident overlap found; concatenate with standard page separation
            SpatialPageData::concatenate(top_page, bottom_page)
        }
    }

    fn find_overlap_anchor(&self, top: &[TextLine], bottom: &[TextLine]) -> Option<(usize, usize)> {
        for (t_idx, t_line) in top.iter().enumerate().rev().take(10) {
            for (b_idx, b_line) in bottom.iter().enumerate().take(10) {
                if normalized_levenshtein(&t_line.text, &b_line.text) >= self.similarity_threshold {
                    // Verify adjacent line consistency
                    if self.verify_consecutive_match(top, bottom, t_idx, b_idx) {
                        return Some((t_idx, b_idx));
                    }
                }
            }
        }
        None
    }

    fn verify_consecutive_match(&self, top: &[TextLine], bottom: &[TextLine], t: usize, b: usize) -> bool {
        if t + 1 < top.len() && b + 1 < bottom.len() {
            normalized_levenshtein(&top[t + 1].text, &bottom[b + 1].text) >= self.similarity_threshold
        } else {
            true
        }
    }
}
```

---

## 4. LLM Semantic Deduplication Directive

In addition to algorithmic pruning, the system prompt injected into Step 2 enforces a strict deduplication directive to prevent accidental item duplication when processing multi-image stitched receipts.

use docula_core::{BoundingBox, DocumentSource};
use docula_preprocess::filter::{ClaheFilter, LensUndistortFilter};
use docula_preprocess::{ImageFilter, PageRasterBuffer, PreprocessError, rgba_to_grayscale};
use docula_vision_codes::OpticalCodeDetector;
use image::{GrayImage, ImageFormat, RgbaImage};
use oxipix::imgproc::components::{Connectivity, connected_components_with_stats};
use oxipix::imgproc::contours::{Retrieval, bounding_rect, contour_area, find_contours};
use oxipix::imgproc::hash::{dhash, phash};
use oxipix::imgproc::threshold::threshold_binary;
use oxipix::mosaic::unwarp_quad_rgba;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::ComposerError;
use crate::regions::{Region, SPECK_AREA, Segmentation, select};
use crate::sheet::Labels;
use crate::text::Photo;

/// Deterministic identity fingerprint for a segmented sub-document instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubDocumentIdentity {
    pub instance_id: String,
    pub reading_order_index: usize,
    pub perceptual_hash: u64,
    pub difference_hash: u64,
    pub optical_identifier: Option<String>,
    pub content_digest: String,
}

/// A rectified and dewarped document instance extracted from a multi-document capture.
#[derive(Debug, Clone, PartialEq)]
pub struct SegmentedSubDocument {
    pub identity: SubDocumentIdentity,
    pub buffer: PageRasterBuffer,
    pub original_bounding_box: BoundingBox,
    pub quadrilateral_corners: [(f64, f64); 4],
    pub width: u32,
    pub height: u32,
    pub detection_confidence: f64,
}

impl SegmentedSubDocument {
    #[must_use]
    #[inline]
    pub fn image(&self) -> &RgbaImage {
        &self.buffer.image
    }

    pub fn to_source(&self, format: ImageFormat) -> Result<DocumentSource, ComposerError> {
        self.buffer
            .to_document_source(format)
            .map_err(|e| ComposerError::ImageError(e.to_string()))
    }
}

/// Operational parameters for single-shot multi-document instance segmentation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegmentationConfig {
    pub min_area_ratio: f64,
    pub max_area_ratio: f64,
    pub target_dpi: u32,
    pub scan_optical_codes: bool,
    pub preprocess_subdocs: bool,
    /// Width divided by height, the smallest and the largest. Till receipts of 1:25 (80 mm by 2 m) are kept by
    /// default; what is longer is more likely the edge of a table. Outside 0.15 to 6 a region is kept only if lines of
    /// text run across it.
    pub aspect_ratio_range: (f64, f64),
    pub luminance_threshold: u8,
}

impl Default for SegmentationConfig {
    fn default() -> Self {
        Self {
            min_area_ratio: 0.01,
            max_area_ratio: 0.95,
            target_dpi: 300,
            scan_optical_codes: true,
            preprocess_subdocs: true,
            aspect_ratio_range: (0.04, 25.0),
            luminance_threshold: 60,
        }
    }
}

/// Engine for detecting, isolating, perspective-rectifying, and fingerprinting multiple sub-documents.
///
/// It looks for bright paper on a dark ground, and then for text outside of it, on paper of any brightness. What to
/// expect:
/// - **Dark table, or a dark mat, folder or tray on any table:** each receipt is a document. The table can be of wood or
///   stone, have a patterned cloth or lie in dim light, if the dark ground is seen around the receipts and the text of one
///   of them is legible.
/// - **Straight on a bright table, or a dark receipt anywhere:** the receipt is a document if it has three lines of legible
///   text and its edge can be seen on three sides. Else the table with all that is on it is one document, or
///   [`crate::DroppedRegions::review_reasons`] says that text was not read. On light wood, stone, or a cloth with strong
///   contrast, the edge or the text often cannot be told from the table: all is one document, without a reason.
/// - **A page with cards**, or receipts laid out as evenly as cards: one document, and the reason that it may be several.
/// - **A table with dark stripes, joints or deep shadows:** long strips of it are left out and counted. Pieces of other
///   shapes can be returned as documents without text.
/// - **Dim light:** paper darker than [`SegmentationConfig::luminance_threshold`] is found by its text only. Without
///   legible text it is neither found nor counted.
///
/// A photo works best with the receipts flat and apart on something plain and dark, in good light.
#[derive(Clone, Debug)]
pub struct MultiDocumentSegmenter {
    config: SegmentationConfig,
    code_detector: OpticalCodeDetector,
}

impl Default for MultiDocumentSegmenter {
    fn default() -> Self {
        Self::new(SegmentationConfig::default())
    }
}

impl MultiDocumentSegmenter {
    #[must_use]
    pub fn new(config: SegmentationConfig) -> Self {
        Self {
            config,
            code_detector: OpticalCodeDetector::new(),
        }
    }

    pub fn segment_from_buffer(
        &self,
        parent: &PageRasterBuffer,
    ) -> Result<Segmentation, ComposerError> {
        self.segment_from_rgba(&parent.image, self.config.target_dpi)
    }

    pub fn segment_from_source(
        &self,
        source: &DocumentSource,
    ) -> Result<Segmentation, ComposerError> {
        let buf = PageRasterBuffer::from_document_source(source, self.config.target_dpi).map_err(
            |e: PreprocessError| {
                ComposerError::Fragment(format!("Failed to load source for segmentation: {e}"))
            },
        )?;
        self.segment_from_rgba(&buf.image, self.config.target_dpi)
    }

    pub fn segment_from_rgba(
        &self,
        parent: &RgbaImage,
        dpi: u32,
    ) -> Result<Segmentation, ComposerError> {
        let (canvas_w, canvas_h) = parent.dimensions();
        if canvas_w == 0 || canvas_h == 0 {
            return Err(ComposerError::Fragment("Empty image canvas".to_string()));
        }

        let canvas_area = f64::from(canvas_w) * f64::from(canvas_h);
        let min_area_px = (canvas_area * self.config.min_area_ratio) as u32;

        let (regions, labels) = self.detect_regions(parent, min_area_px.max(SPECK_AREA));
        let photo = Photo::new(&rgba_to_grayscale(parent));
        let canvas = (canvas_w, canvas_h);
        let (regions, dropped) = select(regions, &labels, &photo, canvas, &self.config);

        let mut raw_subdocs = Vec::new();
        for region in regions {
            let (x_min, y_min, x_max, y_max) = region.corners;
            let (width, height) = region.size();

            let quad: [(f64, f64); 4] = [
                (f64::from(x_min), f64::from(y_min)),
                (f64::from(x_max), f64::from(y_min)),
                (f64::from(x_max), f64::from(y_max)),
                (f64::from(x_min), f64::from(y_max)),
            ];

            let rectified_img = unwarp_quad_rgba(parent, &quad, width, height)
                .map_err(|e| ComposerError::ImageError(e.to_string()))?;

            let mut enhanced_img = rectified_img;
            if self.config.preprocess_subdocs {
                let clahe = ClaheFilter::default();
                let lens = LensUndistortFilter::default();
                let _ = lens.apply(&mut enhanced_img);
                let _ = clahe.apply(&mut enhanced_img);
            }

            let norm_x0 = (x_min as f32 / canvas_w as f32).clamp(0.0, 1.0);
            let norm_y0 = (y_min as f32 / canvas_h as f32).clamp(0.0, 1.0);
            let norm_x1 = (x_max as f32 / canvas_w as f32).clamp(norm_x0, 1.0);
            let norm_y1 = (y_max as f32 / canvas_h as f32).clamp(norm_y0, 1.0);
            let bbox = BoundingBox::from_coords(norm_x0, norm_y0, norm_x1, norm_y1)
                .map_err(|e| ComposerError::ImageError(e.to_string()))?;

            raw_subdocs.push((bbox, quad, enhanced_img, region.confidence));
        }

        if raw_subdocs.is_empty() {
            let bbox = BoundingBox::from_coords(0.0, 0.0, 1.0, 1.0)
                .map_err(|e| ComposerError::ImageError(e.to_string()))?;
            let quad = [
                (0.0, 0.0),
                (f64::from(canvas_w), 0.0),
                (f64::from(canvas_w), f64::from(canvas_h)),
                (0.0, f64::from(canvas_h)),
            ];
            raw_subdocs.push((bbox, quad, parent.clone(), 1.0));
        }

        raw_subdocs.sort_by(|a, b| {
            let row_a = (a.0.top_left.y * 10.0).floor() as i32;
            let row_b = (b.0.top_left.y * 10.0).floor() as i32;
            if row_a != row_b {
                row_a.cmp(&row_b)
            } else {
                a.0.top_left
                    .x
                    .partial_cmp(&b.0.top_left.x)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }
        });

        let mut results = Vec::with_capacity(raw_subdocs.len());
        for (idx, (bbox, quad, img, confidence)) in raw_subdocs.into_iter().enumerate() {
            let identity = self.compute_subdoc_identity(&img, idx);
            let (w, h) = img.dimensions();
            let buffer = PageRasterBuffer::new(idx, img, dpi)
                .map_err(|e| ComposerError::Preprocessing(e.to_string()))?;

            results.push(SegmentedSubDocument {
                identity,
                buffer,
                original_bounding_box: bbox,
                quadrilateral_corners: quad,
                width: w,
                height: h,
                detection_confidence: confidence,
            });
        }

        Ok(Segmentation {
            documents: results,
            dropped,
        })
    }

    fn compute_subdoc_identity(
        &self,
        img: &RgbaImage,
        reading_order: usize,
    ) -> SubDocumentIdentity {
        let (w, h) = img.dimensions();
        let luma = GrayImage::from_raw(w, h, oxipix::mosaic::rgba_to_luma_vec(img))
            .expect("one luma byte per pixel");
        let perceptual_hash = phash(&luma);
        let difference_hash = dhash(&luma);

        let optical_identifier = if self.config.scan_optical_codes {
            self.code_detector
                .detect(img)
                .ok()
                .and_then(|codes| codes.first().map(|c| c.raw_content.clone()))
        } else {
            None
        };

        let mut hasher = Sha256::new();
        hasher.update(img.as_raw());
        let digest_bytes = hasher.finalize();
        let content_digest = format!("{digest_bytes:x}");

        let instance_id = if let Some(ref code) = optical_identifier {
            let sanitized_code: String = code
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            format!("subdoc-{reading_order}-{sanitized_code}")
        } else {
            format!("subdoc-{reading_order}-{perceptual_hash:016x}")
        };

        SubDocumentIdentity {
            instance_id,
            reading_order_index: reading_order,
            perceptual_hash,
            difference_hash,
            optical_identifier,
            content_digest,
        }
    }

    /// The picture as a mask: 255 where the luminance is above `luminance_threshold`.
    fn luminance_mask(&self, luma: &GrayImage) -> GrayImage {
        threshold_binary(luma, self.config.luminance_threshold)
    }

    /// The bright regions of the picture without the specks, each with the share of its box that it fills as
    /// confidence. One of fewer than `min_area_px` pixels is too small. When all are, the outer contours of the
    /// mask are used instead: a bright frame has few pixels but encloses a document.
    fn detect_regions(&self, img: &RgbaImage, min_area_px: u32) -> (Vec<Region>, Labels) {
        let luma = rgba_to_grayscale(img);
        let mask = self.luminance_mask(&luma);
        let (mut of_pixels, regions) = connected_components_with_stats(&mask, Connectivity::Eight);
        // Specks are no regions. On dark leather they must not look like something that lies there.
        for label in &mut of_pixels {
            let region = label.checked_sub(1).map(|index| &regions[index as usize]);
            if region.is_some_and(|region| region.area < SPECK_AREA) {
                *label = 0;
            }
        }
        let labels = Labels {
            width: mask.width(),
            of_pixels,
            luma: luma.into_raw(),
        };
        if regions.iter().all(|r| r.area < min_area_px) {
            return (Self::detect_regions_via_contours(&mask), labels);
        }
        let regions = regions
            .iter()
            .zip(1..)
            .filter(|(r, _)| r.area >= SPECK_AREA)
            .map(|(r, label)| {
                let (left, top, width, height) = r.bbox;
                let fill = f64::from(r.area) / (f64::from(width) * f64::from(height));
                Region {
                    corners: (left, top, left + width - 1, top + height - 1),
                    confidence: fill.clamp(0.0, 1.0),
                    is_too_small: r.area < min_area_px,
                    is_blank_strip: false,
                    label: Some(label),
                }
            })
            .collect();
        (regions, labels)
    }

    fn detect_regions_via_contours(mask: &GrayImage) -> Vec<Region> {
        find_contours(mask, Retrieval::External)
            .into_iter()
            .filter(|c| !c.is_hole && contour_area(&c.points) >= 50.0)
            .filter_map(|c| bounding_rect(&c.points))
            .map(|(min_x, min_y, max_x, max_y)| Region {
                corners: (
                    min_x.max(0) as u32,
                    min_y.max(0) as u32,
                    max_x.max(0) as u32,
                    max_y.max(0) as u32,
                ),
                confidence: 0.80,
                is_too_small: false,
                is_blank_strip: false,
                label: None,
            })
            .collect()
    }
}

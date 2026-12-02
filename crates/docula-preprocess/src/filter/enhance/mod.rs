//! Contrast, CLAHE, denoising, sharpening, lens correction, dewarping and stitching for docula
//! preprocessing, built on the `oxipix` image-processing kernels.

pub mod clahe;
pub mod contrast;
pub mod denoise;
pub mod geometry;

pub use clahe::{ClaheConfig, ClaheFilter};
pub use contrast::{ContrastFilter, UnsharpMaskConfig};
pub use denoise::{
    DenoiseFilter, DenoiseMode, MorphologyDenoiseConfig, MorphologyOp, MorphologyShape,
};
pub use geometry::{LensUndistortFilter, PerspectiveDewarpFilter};

use crate::error::PreprocessError;
use image::RgbaImage;
use oxipix::mosaic::{stitch_frames_feathered, stitch_pair_horizontal, stitch_pair_vertical};

/// Wraps a stitching failure as a filter execution error.
fn stitch_error(error: impl ToString) -> PreprocessError {
    PreprocessError::FilterExecution {
        filter: "PageStitcher",
        reason: error.to_string(),
    }
}

/// Pure-Rust image stitcher utilizing CV mosaic primitives.
pub struct PageStitcher;

impl PageStitcher {
    /// Merges two vertically overlapping document image sections into a unified canvas.
    pub fn stitch_vertical(
        top: &RgbaImage,
        bottom: &RgbaImage,
        overlap_height: u32,
    ) -> Result<RgbaImage, PreprocessError> {
        stitch_pair_vertical(top, bottom, overlap_height).map_err(stitch_error)
    }

    /// Merges two horizontally overlapping document image sections into a unified canvas.
    pub fn stitch_horizontal(
        left: &RgbaImage,
        right: &RgbaImage,
        overlap_width: u32,
    ) -> Result<RgbaImage, PreprocessError> {
        stitch_pair_horizontal(left, right, overlap_width).map_err(stitch_error)
    }

    /// Automatically detects vertical overlap between two consecutive document slices.
    #[must_use]
    pub fn detect_overlap_vertical(top: &RgbaImage, bottom: &RgbaImage) -> u32 {
        let (best_overlap, _) = oxipix::mosaic::detect_strip_overlap_zmad(
            top,
            bottom,
            oxipix::mosaic::OverlapAxis::Vertical,
            0.05,
            0.50,
        );
        best_overlap
    }

    /// Stitches multiple RGBA frames with pixel offsets and linear alpha feathering.
    pub fn stitch_frames_feathered(
        frames: &[(&RgbaImage, i64, i64)],
        blend_width_px: u32,
    ) -> Result<RgbaImage, PreprocessError> {
        stitch_frames_feathered(frames, blend_width_px).map_err(|e| {
            PreprocessError::FilterExecution {
                filter: "PageStitcher",
                reason: e.to_string(),
            }
        })
    }
}

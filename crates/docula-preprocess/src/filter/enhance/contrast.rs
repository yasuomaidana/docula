//! Contrast, unsharp mask, and Laplacian sharpening enhancements.

use crate::error::PreprocessError;
use crate::filter::ImageFilter;
use image::{GrayImage, RgbaImage};
use oxipix::imgproc::arith::convert_scale;
use oxipix::imgproc::sharpen::{laplacian_sharpen, unsharp_mask};
use oxipix::imgproc::threshold::histogram;
use oxipix::mosaic::{map_rgb_channels, rgba_to_luma_vec};

use super::denoise::{MorphologyDenoiseConfig, apply_morphology};
use super::denoise::{MorphologyOp, MorphologyShape};

/// Unsharp mask sharpening parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnsharpMaskConfig {
    pub radius: f64,
    pub amount: f64,
    pub threshold: f64,
}

impl Default for UnsharpMaskConfig {
    fn default() -> Self {
        Self {
            radius: 1.0,
            amount: 1.2,
            threshold: 2.0,
        }
    }
}

/// Preprocessing filter for contrast, sharpening and colour compliance, on the `oxipix` image-processing
/// kernels.
#[derive(Debug, Clone)]
pub struct ContrastFilter {
    pub contrast_factor: f32,
    pub enforce_color_compliance: bool,
    pub unsharp_mask: Option<UnsharpMaskConfig>,
    pub laplacian_strength: Option<f64>,
    pub morphological_denoise: Option<MorphologyDenoiseConfig>,
}

/// Runs `op` on one colour plane as a grey picture and returns the new plane.
pub(super) fn plane_op(
    plane: &[u8],
    width: usize,
    height: usize,
    op: impl FnOnce(&GrayImage) -> GrayImage,
) -> Vec<u8> {
    match GrayImage::from_raw(width as u32, height as u32, plane.to_vec()) {
        Some(grey) => op(&grey).into_raw(),
        None => plane.to_vec(),
    }
}

/// Mean luminance of a picture, as a whole grey level.
fn mean_luminance(img: &RgbaImage) -> f32 {
    let levels = histogram(&rgba_to_luma_vec(img));
    let total: u64 = (0u64..).zip(levels).map(|(l, n)| l * u64::from(n)).sum();
    (total / (u64::from(img.width()) * u64::from(img.height())).max(1)) as f32
}

impl Default for ContrastFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl ContrastFilter {
    #[must_use]
    pub fn new() -> Self {
        Self {
            contrast_factor: 1.2,
            enforce_color_compliance: true,
            unsharp_mask: None,
            laplacian_strength: None,
            morphological_denoise: None,
        }
    }

    #[must_use]
    pub fn with_contrast(mut self, factor: f32) -> Self {
        self.contrast_factor = factor.max(0.1);
        self
    }

    #[must_use]
    pub fn with_color_compliance(mut self, enforce: bool) -> Self {
        self.enforce_color_compliance = enforce;
        self
    }

    #[must_use]
    pub fn with_unsharp_mask(mut self, radius: f64, amount: f64, threshold: f64) -> Self {
        self.unsharp_mask = Some(UnsharpMaskConfig {
            radius: radius.max(0.1),
            amount: amount.max(0.0),
            threshold: threshold.max(0.0),
        });
        self
    }

    #[must_use]
    pub fn with_laplacian_sharpen(mut self, strength: f64) -> Self {
        self.laplacian_strength = Some(strength.max(0.0));
        self
    }

    #[must_use]
    pub fn with_morphological_denoise(
        mut self,
        op: MorphologyOp,
        shape: MorphologyShape,
        radius: usize,
    ) -> Self {
        self.morphological_denoise = Some(MorphologyDenoiseConfig {
            op,
            shape,
            radius: radius.max(1),
        });
        self
    }
}

impl ImageFilter for ContrastFilter {
    fn name(&self) -> &'static str {
        "ContrastFilter"
    }

    fn apply(&self, img: &mut RgbaImage) -> Result<(), PreprocessError> {
        let (width, height) = img.dimensions();
        if width == 0 || height == 0 {
            return Err(PreprocessError::InvalidDimensions {
                width,
                height,
                reason: "Dimensions must be non-zero for contrast processing".to_string(),
            });
        }

        if self.enforce_color_compliance {
            let expected_len = (width as usize) * (height as usize) * 4;
            if img.as_raw().len() != expected_len {
                return Err(PreprocessError::FilterExecution {
                    filter: self.name(),
                    reason: format!(
                        "Pixel buffer size mismatch: expected {expected_len} bytes for Rgba32, got {}",
                        img.as_raw().len()
                    ),
                });
            }
        }

        if let Some(denoise_cfg) = self.morphological_denoise {
            apply_morphology(img, denoise_cfg)?;
        }

        if (self.contrast_factor - 1.0).abs() > 1e-4 {
            let mean = mean_luminance(img);
            let shift = mean * (1.0 - self.contrast_factor);
            map_rgb_channels(img, |_c, chan, w, h| {
                plane_op(chan, w, h, |plane| {
                    convert_scale(plane, self.contrast_factor, shift)
                })
            });
        }

        if let Some(unsharp_cfg) = self.unsharp_mask {
            // `radius` is the Gaussian spread; `oxipix` allows at most 64 and a threshold of whole grey levels.
            let sigma = unsharp_cfg.radius.clamp(0.1, 64.0) as f32;
            let threshold = unsharp_cfg.threshold.round().clamp(0.0, 255.0) as u8;
            map_rgb_channels(img, |_c, chan, w, h| {
                plane_op(chan, w, h, |plane| {
                    unsharp_mask(plane, sigma, unsharp_cfg.amount as f32, threshold)
                })
            });
        }

        if let Some(lap_strength) = self.laplacian_strength {
            map_rgb_channels(img, |_c, chan, w, h| {
                plane_op(chan, w, h, |plane| {
                    laplacian_sharpen(plane, lap_strength as f32)
                })
            });
        }

        Ok(())
    }
}

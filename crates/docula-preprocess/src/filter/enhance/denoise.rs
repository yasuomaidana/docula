//! Morphological denoising and impulsive noise reduction.

use super::contrast::plane_op;
use crate::error::PreprocessError;
use crate::filter::ImageFilter;
use image::RgbaImage;
use oxipix::imgproc::median::median_blur;
use oxipix::imgproc::morph::{close, open};
use oxipix::mosaic::map_rgb_channels;

/// Structuring element shape for mathematical morphology operations.
///
/// `oxipix` morphology works with rectangular windows only, so that is the one shape; the cross and ellipse
/// elements of earlier releases were removed with `oximedia-cv`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum MorphologyShape {
    #[default]
    Rectangle,
}

/// Morphological denoising operation type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MorphologyOp {
    Opening,
    Closing,
    #[default]
    FullRestoration,
}

/// Configuration for morphological noise reduction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MorphologyDenoiseConfig {
    pub op: MorphologyOp,
    pub shape: MorphologyShape,
    pub radius: usize,
}

impl Default for MorphologyDenoiseConfig {
    fn default() -> Self {
        Self {
            op: MorphologyOp::FullRestoration,
            shape: MorphologyShape::Rectangle,
            radius: 1,
        }
    }
}

/// Denoise mode selection for [`DenoiseFilter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DenoiseMode {
    PepperRemoval { radius: usize },
    SaltRemoval { radius: usize },
    SaltAndPepper { radius: usize },
    FullRestoration { radius: usize },
}

/// Dedicated document noise reduction and restoration filter built on `oxipix` morphology and median kernels.
#[derive(Debug, Clone)]
pub struct DenoiseFilter {
    pub mode: DenoiseMode,
    pub shape: MorphologyShape,
}

impl Default for DenoiseFilter {
    fn default() -> Self {
        Self::salt_and_pepper(1)
    }
}

impl DenoiseFilter {
    #[must_use]
    pub fn new(mode: DenoiseMode) -> Self {
        Self {
            mode,
            shape: MorphologyShape::Rectangle,
        }
    }

    #[must_use]
    pub fn salt_and_pepper(radius: usize) -> Self {
        Self::new(DenoiseMode::SaltAndPepper {
            radius: radius.max(1),
        })
    }

    #[must_use]
    pub fn pepper_removal(radius: usize) -> Self {
        Self::new(DenoiseMode::PepperRemoval {
            radius: radius.max(1),
        })
    }

    #[must_use]
    pub fn salt_removal(radius: usize) -> Self {
        Self::new(DenoiseMode::SaltRemoval {
            radius: radius.max(1),
        })
    }

    #[must_use]
    pub fn full_restoration(radius: usize) -> Self {
        Self::new(DenoiseMode::FullRestoration {
            radius: radius.max(1),
        })
    }

    #[must_use]
    pub fn with_shape(mut self, shape: MorphologyShape) -> Self {
        self.shape = shape;
        self
    }
}

impl ImageFilter for DenoiseFilter {
    fn name(&self) -> &'static str {
        "DenoiseFilter"
    }

    fn apply(&self, img: &mut RgbaImage) -> Result<(), PreprocessError> {
        let (width, height) = img.dimensions();
        if width == 0 || height == 0 {
            return Err(PreprocessError::InvalidDimensions {
                width,
                height,
                reason: "Dimensions must be non-zero for denoising".to_string(),
            });
        }

        let (op, radius) = match self.mode {
            DenoiseMode::PepperRemoval { radius } => (MorphologyOp::Closing, radius),
            DenoiseMode::SaltRemoval { radius } => (MorphologyOp::Opening, radius),
            DenoiseMode::SaltAndPepper { radius } | DenoiseMode::FullRestoration { radius } => {
                (MorphologyOp::FullRestoration, radius)
            }
        };

        let cfg = MorphologyDenoiseConfig {
            op,
            shape: self.shape,
            radius,
        };

        apply_morphology(img, cfg)
    }
}

/// Applies mathematical morphology and median filtering to an RGBA image buffer.
pub fn apply_morphology(
    img: &mut RgbaImage,
    cfg: MorphologyDenoiseConfig,
) -> Result<(), PreprocessError> {
    if cfg.op == MorphologyOp::FullRestoration {
        apply_median_3x3(img)?;
    }

    let radius = u32::try_from(cfg.radius).unwrap_or(u32::MAX);
    map_rgb_channels(img, |_c, chan, w, h| {
        plane_op(chan, w, h, |plane| match cfg.op {
            MorphologyOp::Closing => close(plane, radius, radius),
            MorphologyOp::Opening | MorphologyOp::FullRestoration => open(plane, radius, radius),
        })
    });

    Ok(())
}

/// Applies a 3x3 median filter across the RGB channels.
pub fn apply_median_3x3(img: &mut RgbaImage) -> Result<(), PreprocessError> {
    let (width, height) = img.dimensions();
    if width < 3 || height < 3 {
        return Ok(());
    }
    map_rgb_channels(img, |_c, chan, w, h| {
        plane_op(chan, w, h, |plane| median_blur(plane, 1))
    });
    Ok(())
}

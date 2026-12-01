//! Lens distortion correction and perspective dewarping filters.

use crate::error::PreprocessError;
use crate::filter::ImageFilter;
use image::RgbaImage;
use oxipix::imgproc::undistort::{Distortion, Intrinsics, undistort};
use oxipix::mosaic::auto_dewarp_dominant_quad;

/// Lens distortion correction filter (`oxipix::imgproc::undistort`): a horizontal field of view and one radial
/// coefficient.
#[derive(Debug, Clone, Copy)]
pub struct LensUndistortFilter {
    pub fov_degrees: f64,
    pub barrel_k1: f64,
}

impl Default for LensUndistortFilter {
    fn default() -> Self {
        Self {
            fov_degrees: 65.0,
            barrel_k1: 0.15,
        }
    }
}

impl LensUndistortFilter {
    #[must_use]
    pub fn new(fov_degrees: f64, barrel_k1: f64) -> Self {
        Self {
            fov_degrees: fov_degrees.clamp(10.0, 120.0),
            barrel_k1,
        }
    }
}

impl ImageFilter for LensUndistortFilter {
    fn name(&self) -> &'static str {
        "LensUndistortFilter"
    }

    fn apply(&self, img: &mut RgbaImage) -> Result<(), PreprocessError> {
        let (width, height) = img.dimensions();
        if width == 0 || height == 0 {
            return Err(PreprocessError::InvalidDimensions {
                width,
                height,
                reason: "Dimensions must be non-zero for lens undistortion".to_string(),
            });
        }

        let intrinsics =
            Intrinsics::from_fov(width, height, (self.fov_degrees as f32).to_radians());
        *img = undistort(img, &intrinsics, &Distortion::barrel(self.barrel_k1 as f32));

        Ok(())
    }
}

/// Automatic perspective rectification and sheet dewarping filter.
#[derive(Debug, Clone)]
pub struct PerspectiveDewarpFilter {
    pub min_area_fraction: f32,
}

impl Default for PerspectiveDewarpFilter {
    fn default() -> Self {
        Self {
            min_area_fraction: 0.20,
        }
    }
}

impl PerspectiveDewarpFilter {
    #[must_use]
    pub fn new(min_area_fraction: f32) -> Self {
        Self {
            min_area_fraction: min_area_fraction.clamp(0.05, 0.95),
        }
    }
}

impl ImageFilter for PerspectiveDewarpFilter {
    fn name(&self) -> &'static str {
        "PerspectiveDewarpFilter"
    }

    fn apply(&self, img: &mut RgbaImage) -> Result<(), PreprocessError> {
        auto_dewarp_dominant_quad(img, self.min_area_fraction).map_err(|e| {
            PreprocessError::FilterExecution {
                filter: self.name(),
                reason: e.to_string(),
            }
        })
    }
}

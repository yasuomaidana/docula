use super::ImageFilter;
use crate::error::PreprocessError;
use image::{DynamicImage, GrayImage, RgbaImage};
use oxipix::imgproc::threshold::{adaptive_threshold, otsu_level, threshold_binary};
use oxipix::mosaic::rgba_to_luma_vec;

/// Largest radius `oxipix` accepts: a window of 2047 pixels.
const MAX_BLOCK_RADIUS: u32 = 1023;

/// Binarization algorithm selection for [`AdaptiveBinarizeFilter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinarizeMethod {
    /// White where a pixel is less than two levels darker than the mean of the `2 * block_radius + 1` wide window
    /// around it, rounded to a whole level.
    /// The radius is 1 to 1023. Beyond the border the window sees the nearest edge pixel, as in OpenCV.
    Adaptive { block_radius: u32 },
    /// Global Otsu clustering threshold. A page of one single grey level comes out white, or black if it is black.
    Otsu,
}

/// Adaptive binarization filter for contrast normalization and shadow removal.
///
/// Converts a document image into high-contrast black and white. Ideal for removing
/// lighting gradients and uneven scanner illumination before OCR line detection.
#[derive(Debug, Clone, Copy)]
pub struct AdaptiveBinarizeFilter {
    method: BinarizeMethod,
}

impl Default for AdaptiveBinarizeFilter {
    fn default() -> Self {
        Self::adaptive(12)
    }
}

impl AdaptiveBinarizeFilter {
    /// Creates an adaptive threshold filter with the specified sliding window block radius.
    #[must_use]
    pub fn new(block_radius: u32) -> Self {
        Self::adaptive(block_radius)
    }

    /// Creates an adaptive threshold filter with the specified block radius.
    #[must_use]
    pub fn adaptive(block_radius: u32) -> Self {
        Self {
            method: BinarizeMethod::Adaptive { block_radius },
        }
    }

    /// Creates a global Otsu threshold filter.
    #[must_use]
    pub fn otsu() -> Self {
        Self {
            method: BinarizeMethod::Otsu,
        }
    }

    /// Returns the currently configured method.
    #[must_use]
    pub fn method(&self) -> BinarizeMethod {
        self.method
    }
}

/// Converts an RGBA image into an 8bpp grayscale buffer using Rec. 601 luminance.
#[must_use]
pub fn rgba_to_grayscale(img: &RgbaImage) -> GrayImage {
    let (width, height) = img.dimensions();
    GrayImage::from_raw(width, height, rgba_to_luma_vec(img)).expect("one grey level per pixel")
}

/// Computes the Otsu optimal bimodal threshold level for a grayscale buffer: the brightest level that still belongs
/// to the dark class. A picture of one single grey level gives 0, an empty one too.
#[must_use]
pub fn compute_otsu_level(gray: &GrayImage) -> u8 {
    otsu_level(gray)
}

impl ImageFilter for AdaptiveBinarizeFilter {
    fn name(&self) -> &'static str {
        "AdaptiveBinarizeFilter"
    }

    fn apply(&self, img: &mut RgbaImage) -> Result<(), PreprocessError> {
        let (width, height) = img.dimensions();
        if width == 0 || height == 0 {
            return Err(PreprocessError::InvalidDimensions {
                width,
                height,
                reason: "cannot binarize empty image".to_string(),
            });
        }

        let gray = rgba_to_grayscale(img);

        let binary_gray = match self.method {
            BinarizeMethod::Adaptive { block_radius } => {
                if !(1..=MAX_BLOCK_RADIUS).contains(&block_radius) {
                    return Err(PreprocessError::FilterExecution {
                        filter: self.name(),
                        reason: format!(
                            "block_radius must be positive and at most {MAX_BLOCK_RADIUS}, not {block_radius}"
                        ),
                    });
                }
                // White has to be every pixel that is not below the mean cut off to a whole level, which keeps even
                // paper white. oxipix rounds the mean and gives white from `round(mean) - (offset - 1)` on. 2 is the
                // smallest whole offset with which that is never above `floor(mean)`.
                adaptive_threshold(&gray, block_radius, 2.0)
            }
            BinarizeMethod::Otsu => threshold_binary(&gray, compute_otsu_level(&gray)),
        };
        *img = DynamicImage::ImageLuma8(binary_gray).into_rgba8();

        Ok(())
    }
}

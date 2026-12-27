use super::ImageFilter;
use crate::error::PreprocessError;
use image::{DynamicImage, GrayImage, Luma, RgbaImage};
use oxipix::imgproc::threshold::{otsu_level, threshold_binary};
use oxipix::mosaic::rgba_to_luma_vec;

/// Binarization algorithm selection for [`AdaptiveBinarizeFilter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinarizeMethod {
    /// Local adaptive mean thresholding with configurable sliding window radius.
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
/// to the dark class. A picture of one single grey level gives 0.
#[must_use]
pub fn compute_otsu_level(gray: &GrayImage) -> u8 {
    otsu_level(gray)
}

/// Applies local mean adaptive thresholding using a 2D integral image.
fn compute_adaptive_threshold(gray: &GrayImage, block_radius: u32) -> GrayImage {
    let width = gray.width();
    let height = gray.height();
    let w = width as usize;
    let h = height as usize;
    let stride = w + 1;

    let mut integral = vec![0u32; stride * (h + 1)];
    for y in 0..h {
        let mut row_sum = 0u32;
        for x in 0..w {
            row_sum += gray.get_pixel(x as u32, y as u32)[0] as u32;
            integral[(y + 1) * stride + (x + 1)] = integral[y * stride + (x + 1)] + row_sum;
        }
    }

    let mut out = GrayImage::new(width, height);
    for y in 0..height {
        let y_low = (y as i32 - block_radius as i32).max(0) as usize;
        let y_high = (y + block_radius).min(height - 1) as usize;

        for x in 0..width {
            let x_low = (x as i32 - block_radius as i32).max(0) as usize;
            let x_high = (x + block_radius).min(width - 1) as usize;

            let x1 = x_low;
            let y1 = y_low;
            let x2 = x_high + 1;
            let y2 = y_high + 1;

            let sum = integral[y2 * stride + x2] + integral[y1 * stride + x1]
                - integral[y1 * stride + x2]
                - integral[y2 * stride + x1];
            let count = (x2 - x1) * (y2 - y1);
            let mean = (sum / count as u32) as u8;

            let val = gray.get_pixel(x, y)[0];
            let bin_val = if val >= mean { 255 } else { 0 };
            out.put_pixel(x, y, Luma([bin_val]));
        }
    }

    out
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
                if block_radius == 0 {
                    return Err(PreprocessError::FilterExecution {
                        filter: self.name(),
                        reason: "block_radius must be positive".to_string(),
                    });
                }
                compute_adaptive_threshold(&gray, block_radius)
            }
            BinarizeMethod::Otsu => threshold_binary(&gray, compute_otsu_level(&gray)),
        };
        *img = DynamicImage::ImageLuma8(binary_gray).into_rgba8();

        Ok(())
    }
}

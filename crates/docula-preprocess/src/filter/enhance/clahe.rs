//! CLAHE (Contrast Limited Adaptive Histogram Equalization) and illumination normalization.

use super::contrast::plane_op;
use crate::error::PreprocessError;
use crate::filter::ImageFilter;
use image::RgbaImage;
use oxipix::imgproc::blur::box_blur;
use oxipix::imgproc::clahe::clahe;
use oxipix::mosaic::map_rgb_channels;

/// Tile grid and clip limit of the CLAHE equalisation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClaheConfig {
    pub tiles_x: u32,
    pub tiles_y: u32,
    pub clip_limit: f64,
}

/// CLAHE and illumination normalization filter.
#[derive(Debug, Clone)]
pub struct ClaheFilter {
    pub clahe_config: ClaheConfig,
    pub background_division_radius: Option<usize>,
}

impl Default for ClaheFilter {
    fn default() -> Self {
        Self {
            clahe_config: ClaheConfig {
                tiles_x: 8,
                tiles_y: 8,
                clip_limit: 2.0,
            },
            background_division_radius: Some(15),
        }
    }
}

impl ClaheFilter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with_tiles(mut self, tiles_x: u32, tiles_y: u32) -> Self {
        self.clahe_config.tiles_x = tiles_x.max(1);
        self.clahe_config.tiles_y = tiles_y.max(1);
        self
    }

    #[must_use]
    pub fn with_clip_limit(mut self, clip_limit: f64) -> Self {
        self.clahe_config.clip_limit = clip_limit.max(1.0);
        self
    }

    #[must_use]
    pub fn with_background_division(mut self, radius: Option<usize>) -> Self {
        self.background_division_radius = radius;
        self
    }
}

impl ImageFilter for ClaheFilter {
    fn name(&self) -> &'static str {
        "ClaheFilter"
    }

    fn apply(&self, img: &mut RgbaImage) -> Result<(), PreprocessError> {
        let (width, height) = img.dimensions();
        if width == 0 || height == 0 {
            return Err(PreprocessError::InvalidDimensions {
                width,
                height,
                reason: "Dimensions must be non-zero for CLAHE".to_string(),
            });
        }

        if width < 32 || height < 32 {
            return Ok(());
        }

        let mut active_config = self.clahe_config;
        active_config.tiles_x = (width / 16).clamp(1, self.clahe_config.tiles_x);
        active_config.tiles_y = (height / 16).clamp(1, self.clahe_config.tiles_y);

        if let Some(radius) = self.background_division_radius {
            // The window is `2 * radius + 1` wide; `box_blur` accepts a radius of at most 128.
            let radius = radius.min(128) as u32;
            map_rgb_channels(img, |_c, chan, w, h| {
                let background = plane_op(chan, w, h, |plane| box_blur(plane, radius));
                chan.iter()
                    .zip(background.iter())
                    .map(|(&fg, &bg)| {
                        let fg_f = f64::from(fg);
                        let bg_f = f64::from(bg).max(1.0);
                        ((fg_f / bg_f) * 220.0).clamp(0.0, 255.0) as u8
                    })
                    .collect()
            });
        }

        let (clip_limit, tiles) = (
            active_config.clip_limit as f32,
            (active_config.tiles_x, active_config.tiles_y),
        );
        map_rgb_channels(img, |_c, chan, w, h| {
            plane_op(chan, w, h, |plane| clahe(plane, clip_limit, tiles))
        });

        Ok(())
    }
}

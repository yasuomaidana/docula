//! Visual region extraction, foreground isolation, and vectorization engine.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use docula_core::{BoundingBox, CropFormat, ImageCrop, Point, Polygon};
use image::{GrayImage, Luma, Rgba, RgbaImage};
use oxipix::imgproc::arith::{add_weighted, convert_scale};
use oxipix::imgproc::threshold::threshold_binary;
use oxipix::mosaic::map_rgb_channels;
use oxipix::vectorize::{
    VectorizeConfig, VectorizedGraphic, otsu_threshold, vectorize_rgba_to_svg,
};

use crate::buffer::encode_rgba_image;
use crate::error::PreprocessError;
use crate::filter::rgba_to_grayscale;

/// `a - b`, and 0 where `b` is larger. Both planes have the size of the same region.
fn minus(a: &GrayImage, b: &GrayImage) -> GrayImage {
    add_weighted(a, b, (1.0, -1.0, 0.0)).expect("planes of one size")
}

/// The smaller value of each pair.
fn smaller(a: &GrayImage, b: &GrayImage) -> GrayImage {
    minus(a, &minus(a, b))
}

/// Extracted visual region of a document page.
#[derive(Clone, Debug, PartialEq)]
pub struct VisualRegion {
    pub bbox: BoundingBox,
    pub image: RgbaImage,
}

/// Vectorized representation of a visual region containing SVG markup and polygons.
#[derive(Clone, Debug, PartialEq)]
pub struct VectorizedRegion {
    pub bbox: BoundingBox,
    pub width: u32,
    pub height: u32,
    pub polygons: Vec<Polygon>,
    pub svg: String,
    pub path_data: String,
}

impl VectorizedRegion {
    #[inline]
    #[must_use]
    pub fn to_svg(&self) -> &str {
        &self.svg
    }

    #[inline]
    #[must_use]
    pub fn polygon_count(&self) -> usize {
        self.polygons.len()
    }

    #[inline]
    #[must_use]
    pub fn polygons(&self) -> &[Polygon] {
        &self.polygons
    }

    #[inline]
    #[must_use]
    pub fn path_data(&self) -> &str {
        &self.path_data
    }
}

impl VisualRegion {
    #[must_use]
    pub fn new(image: RgbaImage, bbox: BoundingBox) -> Self {
        Self { bbox, image }
    }

    #[must_use]
    pub fn extract_from_image(source: &RgbaImage, bbox: &BoundingBox) -> Self {
        let (w, h) = source.dimensions();
        let rect = bbox.to_pixel_rect(w, h);
        let cropped = image::imageops::crop_imm(source, rect.x, rect.y, rect.width, rect.height);
        Self::new(cropped.to_image(), *bbox)
    }

    #[inline]
    #[must_use]
    pub fn raw_image(&self) -> &RgbaImage {
        &self.image
    }

    #[inline]
    #[must_use]
    pub fn bbox(&self) -> &BoundingBox {
        &self.bbox
    }

    #[inline]
    #[must_use]
    pub fn dimensions(&self) -> (u32, u32) {
        self.image.dimensions()
    }

    #[inline]
    #[must_use]
    pub fn width(&self) -> u32 {
        self.image.width()
    }

    #[inline]
    #[must_use]
    pub fn height(&self) -> u32 {
        self.image.height()
    }

    pub fn to_image_crop(&self, format: CropFormat) -> Result<ImageCrop, PreprocessError> {
        let encoded_bytes = encode_rgba_image(&self.image, format)?;
        let encoded_data = BASE64_STANDARD.encode(&encoded_bytes);
        ImageCrop::new(
            0,
            self.bbox,
            self.width(),
            self.height(),
            encoded_data,
            format.mime_type(),
        )
        .map_err(PreprocessError::Crop)
    }

    #[must_use]
    pub fn mask_only(&self) -> RgbaImage {
        self.mask_with_colors(Rgba([255, 255, 255, 255]), Rgba([0, 0, 0, 255]))
    }

    #[must_use]
    pub fn mask_black_on_white(&self) -> RgbaImage {
        self.mask_with_colors(Rgba([0, 0, 0, 255]), Rgba([255, 255, 255, 255]))
    }

    #[must_use]
    pub fn mask_with_colors(&self, fg_color: Rgba<u8>, bg_color: Rgba<u8>) -> RgbaImage {
        let luma = rgba_to_grayscale(&self.image);
        let ink = self.ink_mask(&luma, otsu_threshold(luma.as_raw()));
        RgbaImage::from_fn(self.width(), self.height(), |x, y| {
            if ink.get_pixel(x, y)[0] == u8::MAX {
                fg_color
            } else {
                bg_color
            }
        })
    }

    /// The ink in black on a transparent background: opaque where it is darkest, 75 of 255 at the threshold, and
    /// never more opaque than it was.
    #[must_use]
    pub fn isolate_foreground(&self) -> RgbaImage {
        let luma = rgba_to_grayscale(&self.image);
        let threshold = otsu_threshold(luma.as_raw());
        let fade = if threshold > 0 {
            -180.0 / f32::from(threshold)
        } else {
            0.0
        };
        let opacity = smaller(&convert_scale(&luma, fade, 255.0), &self.opacity());
        let opacity = smaller(&opacity, &self.ink_mask(&luma, threshold));
        RgbaImage::from_fn(self.width(), self.height(), |x, y| {
            Rgba([0, 0, 0, opacity.get_pixel(x, y)[0]])
        })
    }

    #[must_use]
    pub fn grayscale(&self) -> RgbaImage {
        let luma = rgba_to_grayscale(&self.image).into_raw();
        let mut gray = self.image.clone();
        map_rgb_channels(&mut gray, |_c, _chan, _w, _h| luma.clone());
        gray
    }

    #[must_use]
    pub fn vectorize(&self) -> VectorizedRegion {
        let config = VectorizeConfig {
            grid_step: 4.0,
            rdp_epsilon: 1.5,
        };
        let graphic: VectorizedGraphic = vectorize_rgba_to_svg(&self.image, config);
        let (w, h) = self.dimensions();

        let mut polygons = Vec::new();
        let mut path_frags = Vec::new();

        for path in &graphic.paths {
            if path.points.len() < 3 {
                continue;
            }
            path_frags.push(path.to_svg_path_data());

            let vertices: Vec<Point> = path
                .points
                .iter()
                .map(|&(px, py)| {
                    Point::new_unchecked(
                        (px / w as f32).clamp(0.0, 1.0),
                        (py / h as f32).clamp(0.0, 1.0),
                    )
                })
                .collect();

            if let Ok(poly) = Polygon::new(vertices) {
                polygons.push(poly);
            }
        }

        let path_data = path_frags.join(" ");
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}"><path d="{path_data}" fill="#000000" fill-rule="evenodd"/></svg>"##
        );

        VectorizedRegion {
            bbox: self.bbox,
            width: w,
            height: h,
            polygons,
            svg,
            path_data,
        }
    }

    /// The alpha channel as a picture.
    fn opacity(&self) -> GrayImage {
        GrayImage::from_fn(self.width(), self.height(), |x, y| {
            Luma([self.image.get_pixel(x, y)[3]])
        })
    }

    /// 255 on ink: pixels that are not brighter than `threshold` and at least a quarter opaque.
    fn ink_mask(&self, luma: &GrayImage, threshold: u8) -> GrayImage {
        let visible = threshold_binary(&self.opacity(), 64);
        minus(&visible, &threshold_binary(luma, threshold))
    }
}

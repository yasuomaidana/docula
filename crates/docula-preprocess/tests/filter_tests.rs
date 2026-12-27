use docula_preprocess::{
    AdaptiveBinarizeFilter, ClaheFilter, ContrastFilter, DenoiseFilter, HoughDeskewFilter,
    ImageFilter, LensUndistortFilter, PageStitcher, PerspectiveDewarpFilter, PreprocessedImage,
    PreprocessingFilterChain, ResizeMode, SimdResizeFilter,
};
use image::{Rgba, RgbaImage};
use oxipix::imgproc::warp::warp_affine;
use rstest::{fixture, rstest};

/// Helper to generate a test image with clean horizontal dark lines on white background.
#[fixture]
fn create_horizontal_lines_image(
    #[default(600)] width: u32,
    #[default(600)] height: u32,
) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(width, height, Rgba([255, 255, 255, 255]));
    let black = Rgba([0, 0, 0, 255]);

    // Draw multiple horizontal ruling lines simulating text baselines
    for y in (50..height.saturating_sub(50)).step_by(40) {
        for x in 40..(width.saturating_sub(40)) {
            img.put_pixel(x, y, black);
            if y + 1 < height {
                img.put_pixel(x, y + 1, black);
            }
        }
    }

    img
}

/// Rotates an image around its center by `angle_deg` degrees with white background fill.
fn rotate_test_image(img: &RgbaImage, angle_deg: f32) -> RgbaImage {
    let (width, height) = img.dimensions();
    // The picture is rotated by `angle_deg`; `warp_affine` wants the map from the result back to `img`,
    // which is the rotation by `-angle_deg` around the centre.
    let (sin, cos) = (-angle_deg).to_radians().sin_cos();
    let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
    let inverse = [
        cos,
        -sin,
        cx - cos * cx + sin * cy,
        sin,
        cos,
        cy - sin * cx - cos * cy,
    ];
    let mut warped = warp_affine(img, &inverse, (width, height));

    for pixel in warped.pixels_mut().filter(|p| p[3] == 0) {
        *pixel = Rgba([255, 255, 255, 255]);
    }

    warped
}

/// Helper to generate a degraded document with salt-and-pepper scanner noise.
fn create_noisy_document_image(width: u32, height: u32) -> RgbaImage {
    let mut img = create_horizontal_lines_image(width, height);

    // Inject isolated dark pepper noise speck into bright background away from lines (y=20)
    img.put_pixel(50, 20, Rgba([15, 15, 15, 255]));

    // Inject isolated white salt noise speck inside dark text lines (y=50)
    img.put_pixel(100, 50, Rgba([250, 250, 250, 255]));

    img
}

/// Helper to generate an out-of-focus blurred document image.
fn create_blurred_document_image(width: u32, height: u32) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(width, height, Rgba([255, 255, 255, 255]));

    // Draw lines with soft blurred edges (transition: 200 -> 120 -> 40 -> 120 -> 200)
    for y_center in (60..height.saturating_sub(60)).step_by(50) {
        for x in 40..(width.saturating_sub(40)) {
            img.put_pixel(x, y_center.saturating_sub(2), Rgba([210, 210, 210, 255]));
            img.put_pixel(x, y_center.saturating_sub(1), Rgba([130, 130, 130, 255]));
            img.put_pixel(x, y_center, Rgba([45, 45, 45, 255]));
            if y_center + 1 < height {
                img.put_pixel(x, y_center + 1, Rgba([130, 130, 130, 255]));
            }
            if y_center + 2 < height {
                img.put_pixel(x, y_center + 2, Rgba([210, 210, 210, 255]));
            }
        }
    }

    img
}

/// Helper to generate a low-contrast faded carbon-copy document image.
fn create_faded_document_image(width: u32, height: u32) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(width, height, Rgba([245, 245, 245, 255]));

    // Draw very faint text lines (luma ~185 against background ~245)
    for y in (50..height.saturating_sub(50)).step_by(40) {
        for x in 40..(width.saturating_sub(40)) {
            img.put_pixel(x, y, Rgba([185, 185, 185, 255]));
            if y + 1 < height {
                img.put_pixel(x, y + 1, Rgba([190, 190, 190, 255]));
            }
        }
    }

    img
}

#[test]
fn test_simd_resize_aspect_ratio() {
    // 1920x1080 scaled to width 960 must yield height 540
    let img = RgbaImage::new(1920, 1080);
    let mut target = img.clone();

    let resizer = SimdResizeFilter::fit_width(960);
    let (tw, th) = resizer.compute_target_dimensions(1920, 1080).unwrap();
    assert_eq!((tw, th), (960, 540));

    resizer.apply(&mut target).expect("resize to fit_width");
    assert_eq!(target.dimensions(), (960, 540));
}

#[test]
fn test_simd_resize_modes() {
    let mut img = RgbaImage::new(400, 200);

    // Exact
    let exact = SimdResizeFilter::exact(100, 50);
    let mut exact_img = img.clone();
    exact.apply(&mut exact_img).expect("exact resize");
    assert_eq!(exact_img.dimensions(), (100, 50));

    // Fit bounding box
    let fit = SimdResizeFilter::fit(100, 100);
    let mut fit_img = img.clone();
    fit.apply(&mut fit_img).expect("fit resize");
    // 400x200 fitted into 100x100 -> ratio is 100/400 = 0.25 -> 100x50
    assert_eq!(fit_img.dimensions(), (100, 50));

    // Fit height
    let fit_h = SimdResizeFilter::fit_height(100);
    let mut fit_h_img = img.clone();
    fit_h.apply(&mut fit_h_img).expect("fit height");
    assert_eq!(fit_h_img.dimensions(), (200, 100));

    // Scale
    let scale = SimdResizeFilter::new(ResizeMode::Scale {
        factor_x: 0.5,
        factor_y: 0.5,
    });
    scale.apply(&mut img).expect("scale");
    assert_eq!(img.dimensions(), (200, 100));
}

#[test]
fn test_simd_resize_zero_dimension_rejected() {
    let resizer = SimdResizeFilter::exact(0, 100);
    let err = resizer.compute_target_dimensions(400, 200).unwrap_err();
    assert!(err.to_string().contains("positive"));
}

#[test]
fn test_adaptive_binarize_gradient_shadow() {
    let width = 200;
    let height = 200;
    let mut img = RgbaImage::new(width, height);

    // Simulate uneven illumination: brightness fades from 240 on left to 100 on right
    for y in 0..height {
        for x in 0..width {
            let bg_luma = (240.0 - (x as f32 / width as f32) * 140.0) as u8;
            img.put_pixel(x, y, Rgba([bg_luma, bg_luma, bg_luma, 255]));
        }
    }

    // Add dark text strokes across both bright and dark regions
    for y in [40, 80, 120, 160] {
        for x in 20..180 {
            let p = img.get_pixel_mut(x, y);
            // Dark stroke is significantly darker than surrounding background
            p[0] = p[0].saturating_sub(70);
            p[1] = p[1].saturating_sub(70);
            p[2] = p[2].saturating_sub(70);
        }
    }

    let binarizer = AdaptiveBinarizeFilter::adaptive(10);
    binarizer.apply(&mut img).expect("binarization succeeded");

    // Assert that every pixel is strictly black (0) or white (255)
    for pixel in img.pixels() {
        assert!(
            (pixel[0] == 0 || pixel[0] == 255) && pixel[0] == pixel[1] && pixel[1] == pixel[2],
            "Pixel {:?} is not strictly binary",
            pixel
        );
    }

    // Assert that text strokes were extracted as black (0) in both bright and dark zones
    assert_eq!(img.get_pixel(50, 40)[0], 0, "bright region stroke is black");
    assert_eq!(img.get_pixel(150, 40)[0], 0, "dark region stroke is black");
}

#[rstest]
fn test_adaptive_binarize_otsu(
    #[from(create_horizontal_lines_image)]
    #[with(100, 100)]
    mut img: RgbaImage,
) {
    let otsu_binarizer = AdaptiveBinarizeFilter::otsu();

    otsu_binarizer.apply(&mut img).expect("otsu binarize");

    for pixel in img.pixels() {
        assert!(
            pixel[0] == 0 || pixel[0] == 255,
            "Pixel {:?} must be strictly binary",
            pixel
        );
    }
}

#[rstest]
fn test_adaptive_binarize_zero_radius_rejected(
    #[from(create_horizontal_lines_image)]
    #[with(100, 100)]
    mut img: RgbaImage,
) {
    let binarizer = AdaptiveBinarizeFilter::adaptive(0);

    let err = binarizer.apply(&mut img).unwrap_err();
    assert!(err.to_string().contains("block_radius must be positive"));
}

#[rstest]
#[case::smallest(1, true)]
#[case::largest(1023, true)]
#[case::one_too_many(1024, false)]
#[case::far_too_many(u32::MAX, false)]
fn test_adaptive_binarize_radius_range(
    #[from(create_horizontal_lines_image)]
    #[with(100, 100)]
    mut img: RgbaImage,
    #[case] radius: u32,
    #[case] accepted: bool,
) {
    let result = AdaptiveBinarizeFilter::adaptive(radius).apply(&mut img);
    assert_eq!(result.is_ok(), accepted, "{result:?}");
}

/// Every grey level is at least the mean of an even page, so the page is white, whatever its shade.
#[rstest]
fn test_even_page_is_white(
    #[values(1, 100, 128, 200, 255)] level: u8,
    #[values(AdaptiveBinarizeFilter::adaptive(12), AdaptiveBinarizeFilter::otsu())]
    filter: AdaptiveBinarizeFilter,
) {
    let mut img = RgbaImage::from_pixel(40, 30, Rgba([level, level, level, 255]));
    filter.apply(&mut img).expect("binarize");
    assert!(img.pixels().all(|p| p.0 == [255; 4]));
}

#[rstest]
#[case::empty(0, 0)]
#[case::one_level(8, 8)]
fn test_otsu_level_without_two_classes_is_zero(#[case] width: u32, #[case] height: u32) {
    let gray = image::GrayImage::from_pixel(width, height, image::Luma([90]));
    assert_eq!(docula_preprocess::compute_otsu_level(&gray), 0);
}

/// Paper is never perfectly even. Two pixels in three have the level 201, so the mean rounds to 201, and the others
/// must not become black dots.
#[test]
fn test_noise_of_one_level_is_white() {
    let mut img = RgbaImage::from_fn(60, 40, |x, y| {
        let level = if (x + y) % 3 == 0 { 200 } else { 201 };
        Rgba([level, level, level, 255])
    });
    AdaptiveBinarizeFilter::default()
        .apply(&mut img)
        .expect("binarize");
    assert!(img.pixels().all(|p| p.0 == [255; 4]));
}

/// Beyond the border the window repeats the edge pixels, as OpenCV does. Around the pixel of level 100 in the first
/// row the mean is (2 * (90 + 100 + 90) + 3 * 110) / 9 = 98.9; a window that stopped at the border would
/// give 101.7. White is what is less than two levels below the rounded mean.
#[test]
fn test_adaptive_binarize_repeats_the_border() {
    let mut img = RgbaImage::from_fn(9, 9, |x, y| {
        let level = match (x, y) {
            (4, 0) => 100,
            (_, 0) => 90,
            _ => 110,
        };
        Rgba([level, level, level, 255])
    });
    AdaptiveBinarizeFilter::adaptive(1)
        .apply(&mut img)
        .expect("binarize");
    assert_eq!(img.get_pixel(4, 0)[0], 255);
    assert_eq!(img.get_pixel(3, 0)[0], 0);
}

/// One dark column in ten. Averaging keeps its share of the ink at any size; skipping pixels would lose it or make
/// it black.
#[rstest]
#[case::quarter(25, 25)]
#[case::uneven(30, 20)]
#[case::one_axis_grows(20, 150)]
fn test_shrinking_keeps_thin_strokes(#[case] width: u32, #[case] height: u32) {
    let mut img = RgbaImage::from_fn(100, 100, |x, _| {
        let level = if x % 10 == 4 { 0 } else { 250 };
        Rgba([level, level, level, 255])
    });
    SimdResizeFilter::exact(width, height)
        .apply(&mut img)
        .expect("resize");
    assert_eq!(img.dimensions(), (width, height));
    let row: Vec<f64> = (0..width).map(|x| img.get_pixel(x, 0)[0].into()).collect();
    let mean = row.iter().sum::<f64>() / f64::from(width);
    assert!((mean - 225.0).abs() < 1.0, "mean {mean}");
}

#[test]
fn test_adaptive_binarize_empty_image_error() {
    let mut img = RgbaImage::new(0, 0);
    let binarizer = AdaptiveBinarizeFilter::default();

    let err = binarizer.apply(&mut img).unwrap_err();
    assert!(err.to_string().contains("empty"));
}

#[rstest]
fn test_filter_chain_composition(
    #[from(create_horizontal_lines_image)]
    #[with(800, 600)]
    base_img: RgbaImage,
) {
    // Rotate by 10 degrees
    let rotated = rotate_test_image(&base_img, 10.0);

    let chain = PreprocessingFilterChain::new()
        .with_filter(SimdResizeFilter::fit_width(400))
        .with_filter(HoughDeskewFilter::new().with_vote_threshold(50))
        .with_filter(AdaptiveBinarizeFilter::adaptive(8));

    assert_eq!(chain.len(), 3);
    assert!(!chain.is_empty());

    let preprocessed = chain
        .process_to_preprocessed(rotated)
        .expect("processing succeeded");

    assert_eq!(preprocessed.original_width, 800);
    assert_eq!(preprocessed.original_height, 600);
    assert_eq!(preprocessed.processed_buffer.width(), 400);
    assert_eq!(preprocessed.processed_buffer.height(), 300);
    assert_eq!(preprocessed.scale_factor_x, 0.5);
    assert_eq!(preprocessed.scale_factor_y, 0.5);

    // Verify tensor
    assert_eq!(preprocessed.tensor_shape(), (1, 3, 300, 400));
    assert_eq!(preprocessed.rgb_normalized_tensor.len(), 3 * 400 * 300);

    // Tensor values must be clamped in [0.0, 1.0]
    for &val in &preprocessed.rgb_normalized_tensor {
        assert!(
            (0.0..=1.0).contains(&val),
            "Tensor value {val} out of bounds"
        );
    }
}

#[test]
fn test_preprocessed_image_dimensions() {
    let img = RgbaImage::new(100, 50);
    let prep = PreprocessedImage::from_rgba(200, 100, img);
    assert_eq!(prep.original_dimensions(), (200, 100));
    assert_eq!(prep.processed_dimensions(), (100, 50));
    assert_eq!(prep.scale_factor_x, 0.5);
    assert_eq!(prep.scale_factor_y, 0.5);
}

#[test]
fn test_filter_and_stitcher() {
    let mut img = RgbaImage::from_pixel(80, 80, Rgba([128, 128, 128, 255]));
    img.put_pixel(10, 10, Rgba([200, 200, 200, 255]));

    let filter = ContrastFilter::new().with_contrast(1.5);
    assert_eq!(filter.name(), "ContrastFilter");
    filter.apply(&mut img).expect("contrast filter applied");

    // Stitching two images
    let top = RgbaImage::from_pixel(50, 40, Rgba([100, 100, 100, 255]));
    let bottom = RgbaImage::from_pixel(50, 40, Rgba([200, 200, 200, 255]));
    let stitched = PageStitcher::stitch_vertical(&top, &bottom, 10).expect("stitched");
    assert_eq!(stitched.dimensions(), (50, 70));
}

#[test]
fn test_degraded_document_salt_pepper_noise_handling() {
    let noisy_img = create_noisy_document_image(300, 300);

    // Verify initial degraded condition
    assert_eq!(noisy_img.get_pixel(50, 20), &Rgba([15, 15, 15, 255]));

    let denoise_filter = DenoiseFilter::salt_and_pepper(1);
    let mut cleaned_img = noisy_img;
    denoise_filter
        .apply(&mut cleaned_img)
        .expect("denoise filter must succeed");

    // The dark pepper noise on background must be normalized
    let bg_pixel = cleaned_img.get_pixel(50, 20);
    assert!(
        bg_pixel[0] > 180,
        "Dark pepper noise was not normalized: pixel={:?}",
        bg_pixel
    );
}

#[test]
fn test_degraded_document_blur_contrast_enhancement() {
    let blurred_img = create_blurred_document_image(300, 300);

    let mut enhanced_img = blurred_img;

    // Use unsharp mask sharpening filter
    let sharpen_filter = ContrastFilter::new().with_unsharp_mask(2.0, 0.7, 0.0);
    sharpen_filter
        .apply(&mut enhanced_img)
        .expect("sharpen filter must succeed");

    assert_eq!(enhanced_img.dimensions(), (300, 300));

    // Follow with Otsu binarization to verify crisp separation
    let binarize_filter = AdaptiveBinarizeFilter::otsu();
    binarize_filter
        .apply(&mut enhanced_img)
        .expect("binarization must succeed on enhanced blurred image");

    let stroke_pixel = enhanced_img.get_pixel(50, 60);
    assert_eq!(
        stroke_pixel,
        &Rgba([0, 0, 0, 255]),
        "Text stroke should be crisp black"
    );
    let bg_pixel = enhanced_img.get_pixel(50, 20);
    assert_eq!(
        bg_pixel,
        &Rgba([255, 255, 255, 255]),
        "Background should be crisp white"
    );
}

#[test]
fn test_degraded_document_faded_low_contrast() {
    let faded_img = create_faded_document_image(300, 300);

    // Initial contrast is faint: background=245, text=185
    let p_text_init = faded_img.get_pixel(60, 50);
    assert!(p_text_init[0] > 170 && p_text_init[0] < 200);

    // Adaptive thresholding resolves low-contrast local gradients
    let mut binarized_img = faded_img;
    let adaptive_filter = AdaptiveBinarizeFilter::adaptive(12);
    adaptive_filter
        .apply(&mut binarized_img)
        .expect("adaptive filter must succeed on low-contrast input");

    // The faint text line must be binarized to black
    let p_text_bin = binarized_img.get_pixel(60, 50);
    assert_eq!(
        p_text_bin,
        &Rgba([0, 0, 0, 255]),
        "Low-contrast faint ink must resolve to black"
    );

    // The surrounding background must remain white
    let p_bg_bin = binarized_img.get_pixel(60, 20);
    assert_eq!(
        p_bg_bin,
        &Rgba([255, 255, 255, 255]),
        "Background must remain pure white"
    );
}

#[rstest]
fn test_robust_degraded_document_pipeline_end_to_end(
    #[from(create_horizontal_lines_image)]
    #[with(600, 500)]
    base_img: RgbaImage,
) {
    // Generate realistic bad-condition document:
    // 1. Horizontal lines
    // 2. Tilted by 8 degrees
    // 3. Salt and pepper noise
    // 4. Gradient shadow

    let tilted = rotate_test_image(&base_img, 8.0);
    let mut degraded_img = tilted;

    // Inject scanner noise and shadow gradient
    for y in 0..500 {
        for x in 0..600 {
            let p = degraded_img.get_pixel_mut(x, y);
            // Shadow gradient from top to bottom
            let shadow = (y as f32 / 500.0 * 60.0) as u8;
            p[0] = p[0].saturating_sub(shadow);
            p[1] = p[1].saturating_sub(shadow);
            p[2] = p[2].saturating_sub(shadow);

            // Sporadic salt and pepper noise
            if (x * 37 + y * 53) % 293 == 0 {
                p[0] = 10;
                p[1] = 10;
                p[2] = 10;
            } else if (x * 47 + y * 71) % 439 == 0 {
                p[0] = 250;
                p[1] = 250;
                p[2] = 250;
            }
        }
    }

    // Execute the robust degraded document pipeline
    let pipeline = PreprocessingFilterChain::robust_degraded_document_pipeline();
    assert_eq!(pipeline.len(), 4);

    let preprocessed = pipeline
        .process_to_preprocessed(degraded_img)
        .expect("robust pipeline must succeed on hostile degraded document");

    assert_eq!(preprocessed.processed_buffer.width(), 600);
    assert_eq!(preprocessed.processed_buffer.height(), 500);

    // Grayscale buffer output must have valid variance and be fully binarized
    let gray = preprocessed.gray_buffer;
    let black_count = gray.pixels().filter(|p| p[0] == 0).count();
    let white_count = gray.pixels().filter(|p| p[0] == 255).count();
    assert_eq!(
        black_count + white_count,
        (600 * 500) as usize,
        "All pixels must be binary black or white"
    );
    assert!(black_count > 500, "Text lines must be captured");
    assert!(white_count > black_count, "Background must be predominant");
}

#[test]
fn test_clahe_and_illumination_filter() {
    let mut img = RgbaImage::from_pixel(100, 100, Rgba([100, 100, 100, 255]));
    // Add artificial shadow gradient
    for y in 0..100 {
        for x in 0..100 {
            let shadow = ((x + y) / 2) as u8;
            img.put_pixel(
                x,
                y,
                Rgba([
                    180u8.saturating_sub(shadow),
                    180u8.saturating_sub(shadow),
                    180u8.saturating_sub(shadow),
                    255,
                ]),
            );
        }
    }

    let filter = ClaheFilter::new().with_tiles(4, 4).with_clip_limit(2.0);
    assert_eq!(filter.name(), "ClaheFilter");
    filter.apply(&mut img).expect("clahe filter must succeed");
    assert_eq!(img.dimensions(), (100, 100));
}

#[test]
fn test_lens_undistort_filter() {
    let mut img = RgbaImage::from_pixel(64, 64, Rgba([200, 200, 200, 255]));
    let filter = LensUndistortFilter::new(60.0, 0.15);
    assert_eq!(filter.name(), "LensUndistortFilter");
    filter.apply(&mut img).expect("lens undistort must succeed");
    assert_eq!(img.dimensions(), (64, 64));
}

#[test]
fn test_perspective_dewarp_filter() {
    let mut img = RgbaImage::from_pixel(100, 100, Rgba([30, 30, 30, 255]));
    // Draw a bright document sheet in center
    for y in 20..80 {
        for x in 20..80 {
            img.put_pixel(x, y, Rgba([240, 240, 240, 255]));
        }
    }

    let filter = PerspectiveDewarpFilter::new(0.15);
    assert_eq!(filter.name(), "PerspectiveDewarpFilter");
    filter
        .apply(&mut img)
        .expect("perspective dewarp must succeed");
    // The sheet is found and cropped to: 60x60, and nothing of the dark background is left.
    assert_eq!(img.dimensions(), (60, 60));
    assert!(img.pixels().all(|p| *p == Rgba([240, 240, 240, 255])));
}

#[test]
fn test_stitch_horizontal_and_feathered() {
    let left = RgbaImage::from_pixel(50, 40, Rgba([120, 120, 120, 255]));
    let right = RgbaImage::from_pixel(50, 40, Rgba([220, 220, 220, 255]));

    let stitched =
        PageStitcher::stitch_horizontal(&left, &right, 10).expect("horizontal stitch must succeed");
    assert_eq!(stitched.dimensions(), (90, 40));

    // Test feathered multi-frame stitcher
    let frames = [(&left, 0i64, 0i64), (&right, 40i64, 0i64)];
    let feathered = PageStitcher::stitch_frames_feathered(&frames, 10)
        .expect("feathered panorama stitch must succeed");
    assert_eq!(feathered.dimensions(), (90, 40));
}

#[test]
fn test_bad_shape_reconstruction_pipeline_execution() {
    let mut img = RgbaImage::from_pixel(120, 120, Rgba([160, 160, 160, 255]));
    // Simulate folded paper crease
    for y in 55..65 {
        for x in 0..120 {
            img.put_pixel(x, y, Rgba([80, 80, 80, 255]));
        }
    }

    let pipeline = PreprocessingFilterChain::bad_shape_reconstruction_pipeline();
    assert_eq!(pipeline.len(), 4);

    let result = pipeline
        .process_to_preprocessed(img)
        .expect("bad shape reconstruction pipeline must process degraded image");
    assert_eq!(result.original_dimensions(), (120, 120));
}

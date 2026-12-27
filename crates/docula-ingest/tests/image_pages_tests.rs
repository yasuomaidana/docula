//! Every picture of an image file is a page: only the first one is read, so the others have to be reported.

#[path = "common/image_fixture.rs"]
mod image_fixture;

use docula_core::DocumentSource;
use docula_ingest::DocumentRouter;
use image_fixture::{FIRST_PAGE, gif, tiff};
use rstest::rstest;

/// A PNG of one pixel with `frames` frames, plus a picture outside the animation if `separate`.
fn png(frames: u32, separate: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
    if frames > 0 {
        encoder.set_animated(frames, 0).expect("frames");
        encoder.set_sep_def_img(separate).expect("default image");
    }
    let mut writer = encoder.write_header().expect("header");
    for _ in 0..frames.max(1) + u32::from(separate) {
        writer.write_image_data(&[255]).expect("pixel");
    }
    writer.finish().expect("png");
    bytes
}

/// A lossless WebP of one pixel, or an animation of such frames.
fn webp(frames: usize) -> Vec<u8> {
    let chunk = |name: &[u8], data: &[u8]| {
        let mut bytes = name.to_vec();
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
        bytes.extend(vec![0; data.len() % 2]);
        bytes
    };
    let pixel = chunk(b"VP8L", b"\x2f\0\0\0\0\x07\x50\xe8\xff\xfb");
    let mut body = b"WEBP".to_vec();
    if frames == 1 {
        body.extend(pixel);
    } else {
        body.extend(chunk(b"VP8X", &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        body.extend(chunk(b"ANIM", &[0; 6]));
        let frame = [[0; 16].as_slice(), &pixel].concat();
        body.extend(chunk(b"ANMF", &frame).repeat(frames));
    }
    chunk(b"RIFF", &body)
}

#[rstest]
#[case::one_page_tiff(tiff(1, 0), 1)]
#[case::two_page_tiff(tiff(2, 0), 2)]
#[case::damaged_after_the_first_page(tiff(1, 9_999_999), 2)]
#[case::damaged_after_the_second_page(tiff(2, 9_999_999), 3)]
#[case::endless(tiff(2, FIRST_PAGE), 2)]
#[case::very_long(tiff(1200, 0), 1000)]
#[case::gif(gif(1), 1)]
#[case::animated_gif(gif(3), 3)]
#[case::gif_cut_off(gif(2)[..40].to_vec(), 2)]
#[case::png(png(0, false), 1)]
#[case::animated_png(png(2, false), 2)]
#[case::png_with_a_picture_beside_the_animation(png(1, true), 2)]
#[case::webp(webp(1), 1)]
#[case::animated_webp(webp(2), 2)]
#[case::no_image_at_all(b"II, MM and nothing else".to_vec(), 1)]
fn every_picture_of_an_image_is_a_page(#[case] data: Vec<u8>, #[case] pages: usize) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("scan");
    std::fs::write(&path, &data).expect("file");
    for source in [
        DocumentSource::from_image_bytes(data, None),
        DocumentSource::from_image_path(path),
    ] {
        let report = DocumentRouter::new().route_source(&source).expect("route");
        assert_eq!(report.total_pages, pages);
        assert_eq!(report.needs_ocr_count(), pages);
        let last = report.routes.last().expect("page");
        assert_eq!(last.page_index(), pages - 1);
    }
}

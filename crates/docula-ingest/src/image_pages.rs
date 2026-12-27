//! How many pictures an image file holds. Decoding gives the first one only, so the others count as pages that
//! were not read.

use std::io::Cursor;

/// Counting stops here, so that a long chain in a damaged file does not take forever.
const MAX_PAGES: usize = 1000;

/// The pages of a TIFF, or the frames of an animated PNG, GIF or WebP; 1 for any other data. What follows a page
/// but cannot be read counts as one more page. GIF and WebP are only decoded if the application turns those
/// features of `image` on.
pub(crate) fn page_count(data: &[u8]) -> usize {
    let pages = match data {
        [b'I', b'I', ..] | [b'M', b'M', ..] => tiff_pages(data),
        [0x89, b'P', b'N', b'G', ..] => png_frames(data),
        [b'G', b'I', b'F', ..] => gif_frames(data),
        [b'R', b'I', b'F', b'F', ..] => webp_frames(data),
        _ => None,
    };
    // Without a count the first picture is damaged, and decoding it fails later.
    pages.unwrap_or(1).clamp(1, MAX_PAGES)
}

fn tiff_pages(data: &[u8]) -> Option<usize> {
    let mut decoder = tiff::decoder::Decoder::new(Cursor::new(data)).ok()?;
    let mut pages = 1;
    while decoder.more_images() && pages < MAX_PAGES {
        pages += 1;
        // After a damaged directory, or one that leads back to an earlier page, there are no more images.
        let _ = decoder.next_image();
    }
    Some(pages)
}

fn png_frames(data: &[u8]) -> Option<usize> {
    let reader = png::Decoder::new(Cursor::new(data)).read_info().ok()?;
    let frames = reader.info().animation_control?.num_frames as usize;
    // Without a frame control before it, the first picture is not part of the animation.
    let separate = usize::from(reader.info().frame_control.is_none());
    Some(frames.saturating_add(separate))
}

fn gif_frames(data: &[u8]) -> Option<usize> {
    let mut options = gif::DecodeOptions::new();
    options.skip_frame_decoding(true);
    let mut decoder = options.read_info(Cursor::new(data)).ok()?;
    let mut frames = 0;
    while frames < MAX_PAGES {
        match decoder.next_frame_info() {
            Ok(Some(_)) => frames += 1,
            Ok(None) => break,
            Err(_) => return Some(frames + 1),
        }
    }
    Some(frames)
}

fn webp_frames(data: &[u8]) -> Option<usize> {
    let decoder = image_webp::WebPDecoder::new(Cursor::new(data)).ok()?;
    Some(decoder.num_frames() as usize)
}

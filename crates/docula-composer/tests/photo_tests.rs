//! Photos of real receipts, if there are any in `tests/fixtures/photos`. Its README says which ones are wanted. Without
//! photos this passes and proves nothing.

use docula_composer::{JoinReason, MultiDocumentSegmenter, SegmentationConfig};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// What a person counted in a photo: the file with the same name and `.json`.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Counted {
    /// How many documents the segmenter has to return.
    documents: usize,
    /// The reason with which one of them has to be reported as receipts that may be joined; `null` for none.
    joined: Option<JoinReason>,
}

fn photos() -> Vec<PathBuf> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/photos");
    let files = std::fs::read_dir(folder).expect("the folder of the photos");
    let mut counts: Vec<_> = files
        .map(|file| file.expect("a file").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    counts.sort();
    counts
}

fn found(picture: &Path) -> Counted {
    let config = SegmentationConfig {
        scan_optical_codes: false,
        ..Default::default()
    };
    let picture = image::open(picture).expect("a picture").to_rgba8();
    let segmentation = MultiDocumentSegmenter::new(config)
        .segment_from_rgba(&picture, 300)
        .expect("segmentation");
    Counted {
        documents: segmentation.documents.len(),
        joined: segmentation.joined.first().map(|joined| joined.reason),
    }
}

#[test]
fn every_photo_gives_what_a_person_counted() {
    let mut wrong = Vec::new();
    let photos = photos();
    for count in &photos {
        let text = std::fs::read_to_string(count).expect("a count");
        let counted: Counted = serde_json::from_str(&text).expect("documents and joined");
        let pictures = ["jpg", "jpeg", "png"].map(|extension| count.with_extension(extension));
        let picture = pictures.iter().find(|picture| picture.exists());
        let picture = picture.unwrap_or_else(|| panic!("no picture for {}", count.display()));
        let found = found(picture);
        if found != counted {
            wrong.push(format!("{}: {found:?}, not {counted:?}", picture.display()));
        }
    }
    eprintln!("{} photos, {} of them wrong", photos.len(), wrong.len());
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_count_is_read_from_json() {
    let counted: Counted =
        serde_json::from_str(r#"{"documents": 1, "joined": "narrow_margin"}"#).expect("a count");
    let joined = Some(JoinReason::NarrowMargin);
    assert_eq!(
        counted,
        Counted {
            documents: 1,
            joined
        }
    );
}

use docula_core::DocumentSource;
use docula_ingest::{DocumentRouter, PageRoute, RouterConfig};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use rstest::rstest;

/// Assembles in-memory PDFs page by page.
struct PdfBuilder {
    doc: Document,
    pages_id: ObjectId,
    kids: Vec<Object>,
}

impl PdfBuilder {
    fn new() -> Self {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        Self {
            doc,
            pages_id,
            kids: Vec::new(),
        }
    }

    /// Adds a `Type1` Helvetica font object.
    fn helvetica(&mut self) -> ObjectId {
        self.doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        })
    }

    /// Adds an uncompressed `size` x `size` RGB image XObject filled with `fill`.
    fn image(&mut self, size: i64, fill: u8) -> ObjectId {
        let bytes = vec![fill; (size * size * 3) as usize];
        self.doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => size,
                "Height" => size,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
            },
            bytes,
        ))
    }

    /// Appends a page drawing `content` with the given `resources`.
    fn page(&mut self, resources: Dictionary, content: &[u8]) {
        let resources_id = self.doc.add_object(resources);
        let content_id = self
            .doc
            .add_object(Stream::new(dictionary! {}, content.to_vec()));
        let page_id = self.doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => self.pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        self.kids.push(page_id.into());
    }

    fn finish(mut self) -> Vec<u8> {
        let count = self.kids.len() as i64;
        let pages_dict = dictionary! {
            "Type" => "Pages",
            "Kids" => self.kids,
            "Count" => count,
        };
        self.doc
            .set_object(self.pages_id, Object::Dictionary(pages_dict));

        let catalog_id = self.doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => self.pages_id,
        });
        self.doc.trailer.set("Root", catalog_id);

        let mut bytes = Vec::new();
        self.doc.save_to(&mut bytes).expect("save pdf to bytes");
        bytes
    }
}

/// Helper to create a valid single-page born-digital PDF in memory.
fn create_born_digital_pdf(text: &str) -> Vec<u8> {
    let mut pdf = PdfBuilder::new();
    let font_id = pdf.helvetica();
    let content = format!("BT /F1 12 Tf 72 712 Td ({text}) Tj ET");
    pdf.page(
        dictionary! { "Font" => dictionary! { "F1" => font_id } },
        content.as_bytes(),
    );
    pdf.finish()
}

/// Helper to create a scanned PDF (Image XObject only, zero text layer).
fn create_scanned_image_pdf() -> Vec<u8> {
    let mut pdf = PdfBuilder::new();
    let image_id = pdf.image(200, 200);
    pdf.page(
        dictionary! { "XObject" => dictionary! { "Im1" => image_id } },
        b"q 200 0 0 200 50 50 cm /Im1 Do Q",
    );
    pdf.finish()
}

/// Helper to create a PDF with a corrupt `/ToUnicode` stream.
fn create_corrupt_tounicode_pdf() -> Vec<u8> {
    let mut pdf = PdfBuilder::new();

    // Stream marked as ToUnicode, but containing broken garbage with no valid CMap markers
    let corrupt_stream_id = pdf.doc.add_object(Stream::new(
        dictionary! {},
        b"BROKEN_CORRUPTED_STREAM_GARBAGE_NO_CMAP".to_vec(),
    ));
    let font_id = pdf.doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type0",
        "BaseFont" => "CorruptedFont-Identity-H",
        "Encoding" => "Identity-H",
        "ToUnicode" => corrupt_stream_id,
    });
    pdf.page(
        dictionary! { "Font" => dictionary! { "F1" => font_id } },
        b"BT /F1 12 Tf 50 700 Td (Unreadable text due to broken font) Tj ET",
    );
    pdf.finish()
}

/// Helper to create a 2-page hybrid PDF (page 0 digital, page 1 scanned).
fn create_hybrid_pdf() -> Vec<u8> {
    let mut pdf = PdfBuilder::new();

    // Page 1: Digital
    let font_id = pdf.helvetica();
    pdf.page(
        dictionary! { "Font" => dictionary! { "F1" => font_id } },
        b"BT /F1 12 Tf 72 700 Td (Page One Born-Digital Invoice Total $1,250.00) Tj ET",
    );

    // Page 2: Scanned Image
    let image_id = pdf.image(100, 128);
    pdf.page(
        dictionary! { "XObject" => dictionary! { "Im1" => image_id } },
        b"q 100 0 0 100 50 50 cm /Im1 Do Q",
    );
    pdf.finish()
}

#[test]
fn test_route_born_digital_pdf() {
    let pdf_bytes =
        create_born_digital_pdf("Tax Invoice #10423 Subtotal: $450.00 Tax: $45.00 Total: $495.00");
    let router = DocumentRouter::new();

    let report = router
        .route_pdf_bytes(&pdf_bytes)
        .expect("routing succeeded");
    assert_eq!(report.total_pages, 1);
    assert_eq!(report.born_digital_count(), 1);
    assert_eq!(report.needs_ocr_count(), 0);
    assert!(report.is_entirely_digital());

    match &report.routes[0] {
        PageRoute::BornDigital {
            page_index,
            text_layer,
            is_searchable_scan,
            ..
        } => {
            assert!(!is_searchable_scan);
            assert_eq!(*page_index, 0);
            assert!(
                !text_layer.is_empty(),
                "text layer should contain spatial spans"
            );
            let combined_text: String = text_layer
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            assert!(combined_text.contains("Tax Invoice #10423"));
        }
        PageRoute::NeedsOcr { .. } => panic!("Expected BornDigital route, got NeedsOcr"),
    }
}

#[test]
fn test_route_scanned_receipt_pdf() {
    let pdf_bytes = create_scanned_image_pdf();
    let router = DocumentRouter::new();

    let report = router
        .route_pdf_bytes(&pdf_bytes)
        .expect("routing succeeded");
    assert_eq!(report.total_pages, 1);
    assert_eq!(report.born_digital_count(), 0);
    assert_eq!(report.needs_ocr_count(), 1);
    assert!(report.requires_ocr());

    match &report.routes[0] {
        PageRoute::NeedsOcr {
            page_index,
            raster_job,
            ..
        } => {
            assert_eq!(*page_index, 0);
            assert_eq!(raster_job.page_index, 0);
            assert_eq!(raster_job.dpi, 300);
        }
        PageRoute::BornDigital { .. } => {
            panic!("Expected NeedsOcr for scanned PDF, got BornDigital")
        }
    }
}

#[test]
fn test_route_corrupt_tounicode() {
    let pdf_bytes = create_corrupt_tounicode_pdf();
    let router = DocumentRouter::new();

    let report = router
        .route_pdf_bytes(&pdf_bytes)
        .expect("routing succeeded");
    assert_eq!(report.total_pages, 1);
    // Because ToUnicode is corrupted, text extraction cannot reliably decipher glyphs -> must route to OCR
    assert_eq!(report.needs_ocr_count(), 1);
    assert_eq!(report.born_digital_count(), 0);

    match &report.routes[0] {
        PageRoute::NeedsOcr {
            page_index,
            raster_job,
            ..
        } => {
            assert_eq!(*page_index, 0);
            assert_eq!(raster_job.dpi, 300);
        }
        PageRoute::BornDigital { .. } => panic!("Corrupted ToUnicode must route to NeedsOcr"),
    }
}

#[test]
fn test_route_image_document_source() {
    let router = DocumentRouter::with_config(RouterConfig::default().with_default_dpi(150));
    let source = DocumentSource::from_image_bytes(vec![1, 2, 3, 4], Some("png"));

    let report = router.route_source(&source).expect("route image source");
    assert_eq!(report.total_pages, 1);
    assert_eq!(report.needs_ocr_count(), 1);
    match &report.routes[0] {
        PageRoute::NeedsOcr {
            page_index,
            raster_job,
            ..
        } => {
            assert_eq!(*page_index, 0);
            assert_eq!(raster_job.dpi, 150);
        }
        _ => panic!("Expected NeedsOcr for raw image source"),
    }
}

#[test]
fn test_route_empty_payload_fails() {
    let router = DocumentRouter::new();
    let err = router.route_pdf_bytes(&[]).unwrap_err();
    assert_eq!(err.to_string(), "Document payload is empty");
}

#[test]
fn test_route_multi_page_hybrid() {
    let pdf_bytes = create_hybrid_pdf();
    let router = DocumentRouter::new();

    let report = router
        .route_pdf_bytes(&pdf_bytes)
        .expect("route hybrid pdf");
    assert_eq!(report.total_pages, 2);
    assert_eq!(report.born_digital_count(), 1);
    assert_eq!(report.needs_ocr_count(), 1);
    assert!(report.requires_ocr());
    assert!(!report.is_entirely_digital());

    assert!(report.routes[0].is_born_digital());
    assert!(report.routes[1].needs_ocr());
}

/// Where the resources of the test page name its image.
enum ImageIn {
    Page,
    PageTree,
    Form,
    Nowhere,
}

/// A one-page PDF with these page operators; `/X` is an image, or a form that draws one.
fn pdf_with_operators(content: &str, image_in: &ImageIn) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let mut x_object = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1,
            "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
        },
        vec![200],
    ));
    if matches!(image_in, ImageIn::Form) {
        x_object = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 9.into(), 9.into()],
                "Resources" => dictionary! { "XObject" => dictionary! { "X" => x_object } },
            },
            b"/X Do".to_vec(),
        ));
    }
    let font = dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    };
    // Two-byte codes as in embedded subsets: 0003 is the space and 0020 an "A".
    let codes =
        b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapName /X def\n\
        1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n\
        2 beginbfchar\n<0003> <0020>\n<0020> <0041>\nendbfchar\n\
        endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
    let codes = doc.add_object(Stream::new(dictionary! {}, codes.to_vec()));
    let subset = dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "ABCDEF+Arial",
        "Encoding" => "Identity-H", "ToUnicode" => codes,
    };
    let named = dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "ABCDEF+Scan",
        "Encoding" => dictionary! {
            "Type" => "Encoding", "Differences" => vec![1.into(), Object::Name(b"g17".to_vec())],
        },
    };
    let mut resources =
        dictionary! { "Font" => dictionary! { "F1" => font, "F2" => subset, "F3" => named } };
    if !matches!(image_in, ImageIn::Nowhere) {
        resources.set("XObject", dictionary! { "X" => x_object });
    }
    let resources = doc.add_object(resources);
    let content = doc.add_object(Stream::new(dictionary! {}, content.as_bytes().to_vec()));
    let tree = doc.new_object_id();
    let mut page = dictionary! {
        "Type" => "Page", "Parent" => tree, "Contents" => content,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
    };
    let mut pages = dictionary! { "Type" => "Pages", "Count" => 1 };
    let holder = if matches!(image_in, ImageIn::PageTree) {
        &mut pages
    } else {
        &mut page
    };
    holder.set("Resources", resources);
    let page = doc.add_object(page);
    pages.set("Kids", vec![page.into()]);
    doc.set_object(tree, pages);
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).expect("pdf");
    bytes
}

#[rstest]
#[case::invisible(
    "BT /F1 9 Tf 3 Tr (Acme invoice 72.50) Tj ET /X Do",
    ImageIn::Page,
    true
)]
#[case::kerned(
    "BT /F1 9 Tf 3 Tr [(Acme invoice) -9 (72.50)] TJ ET /X Do",
    ImageIn::Page,
    true
)]
#[case::inherited_resources(
    "BT /F1 9 Tf 3 Tr (Acme invoice 72.50) Tj ET /X Do",
    ImageIn::PageTree,
    true
)]
#[case::image_in_a_form(
    "BT /F1 9 Tf 3 Tr (Acme invoice 72.50) Tj ET /X Do",
    ImageIn::Form,
    true
)]
#[case::inline_image(
    "BT /F1 9 Tf 3 Tr (Acme invoice 72.50) Tj ET BI /W 1 /H 1 /CS /G /BPC 8 ID x EI ",
    ImageIn::Nowhere,
    true
)]
#[case::no_image("BT /F1 9 Tf 3 Tr (Acme invoice 72.50) Tj ET", ImageIn::Nowhere, false)]
#[case::visible_with_a_logo("BT /F1 9 Tf (Acme invoice 72.50) Tj ET /X Do", ImageIn::Page, false)]
#[case::mode_restored(
    "q 3 Tr Q BT /F1 9 Tf (Acme invoice 72.50) Tj ET /X Do",
    ImageIn::Page,
    false
)]
#[case::mode_reset(
    "BT /F1 9 Tf 3 Tr 0 Tr (Acme invoice 72.50) Tj ET /X Do",
    ImageIn::Page,
    false
)]
#[case::blanks_beside_a_logo(
    "BT /F1 9 Tf 3 Tr (  ) Tj [( ) -9 (\\240)] TJ 0 Tr (Acme invoice 72.50) Tj ET /X Do",
    ImageIn::Page,
    false
)]
#[case::blanks_then_invisible_text(
    "BT /F1 9 Tf 3 Tr ( ) Tj 1 0 (Acme invoice 72.50) \" ET /X Do",
    ImageIn::Page,
    true
)]
#[case::blank_in_the_code_of_the_font(
    "BT /F2 9 Tf 3 Tr <0003> Tj /F1 9 Tf 0 Tr (Acme invoice 72.50) Tj ET /X Do",
    ImageIn::Page,
    false
)]
#[case::letter_in_the_code_of_the_font(
    "BT /F2 9 Tf 3 Tr <00030020> Tj /F1 9 Tf 0 Tr (Acme invoice 72.50) Tj ET /X Do",
    ImageIn::Page,
    true
)]
#[case::font_restored(
    "BT /F2 9 Tf q /F1 9 Tf Q 3 Tr <0003> Tj /F1 9 Tf 0 Tr (Acme invoice 72.50) Tj ET /X Do",
    ImageIn::Page,
    false
)]
#[case::blanks_and_a_glyph_without_a_known_name(
    "BT /F3 9 Tf 3 Tr ( \\001 ) Tj /F1 9 Tf 0 Tr (Acme invoice 72.50) Tj ET /X Do",
    ImageIn::Page,
    true
)]
#[case::unknown_font(
    "BT /F9 9 Tf 3 Tr (#) Tj /F1 9 Tf 0 Tr (Acme invoice 72.50) Tj ET /X Do",
    ImageIn::Page,
    true
)]
fn a_searchable_scan_has_invisible_text_and_an_image(
    #[case] content: &str,
    #[case] image_in: ImageIn,
    #[case] expected: bool,
) {
    let report = DocumentRouter::new()
        .route_pdf_bytes(&pdf_with_operators(content, &image_in))
        .expect("routing succeeded");
    let PageRoute::BornDigital {
        is_searchable_scan, ..
    } = report.routes[0]
    else {
        panic!("the page has a text layer: {report:?}");
    };
    assert_eq!(is_searchable_scan, expected);
}

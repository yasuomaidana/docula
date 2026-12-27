use crate::error::IngestError;
use crate::image_pages::page_count;
use crate::inspector::PdfInspector;
use crate::loading;
use crate::office::OfficeInspector;
use crate::page::PdfReader;
use crate::types::{DocumentRoutingReport, PageRoute, RasterJob, RouterConfig};
use docula_core::DocumentSource;
use std::fs;

/// Intelligent document routing orchestrator.
///
/// Evaluates incoming document payloads, inspects PDF font mappings and object hierarchies,
/// parses structured office suite documents (Excel, PowerPoint, Word, CSV, ODS, ODP, ODT),
/// and partitions pages into born-digital vector fast-path or computer vision OCR routes.
#[derive(Clone, Debug, Default)]
pub struct DocumentRouter {
    config: RouterConfig,
}

impl DocumentRouter {
    /// Creates a new `DocumentRouter` with default heuristic configuration.
    #[must_use]
    pub fn new() -> Self {
        Self {
            config: RouterConfig::default(),
        }
    }

    /// Creates a router with custom heuristic configuration.
    #[must_use]
    pub const fn with_config(config: RouterConfig) -> Self {
        Self { config }
    }

    /// Returns a reference to the router configuration.
    #[must_use]
    pub const fn config(&self) -> &RouterConfig {
        &self.config
    }

    /// Routes an abstract [`DocumentSource`] into an evaluated [`DocumentRoutingReport`].
    ///
    /// # Errors
    /// Returns [`IngestError`] if reading files fails or the payload is invalid/empty.
    pub fn route_source(
        &self,
        source: &DocumentSource,
    ) -> Result<DocumentRoutingReport, IngestError> {
        match source {
            DocumentSource::PdfBytes(bytes) => self.route_pdf_bytes(bytes),
            DocumentSource::PdfPath(path) => {
                let bytes = fs::read(path)?;
                self.route_pdf_bytes(&bytes)
            }
            DocumentSource::OfficeBytes { .. } | DocumentSource::OfficePath { .. } => {
                OfficeInspector::inspect_source(source)
            }
            DocumentSource::ImageBytes { data, .. } => self.route_image(data),
            DocumentSource::ImagePath(path) => self.route_image(&fs::read(path)?),
            DocumentSource::BatchImages(batch) => self.route_batch(batch.len()),
            DocumentSource::BatchFiles(paths) => self.route_batch(paths.len()),
        }
    }

    /// Routes an image file: every picture in it is a page that needs OCR.
    fn route_image(&self, data: &[u8]) -> Result<DocumentRoutingReport, IngestError> {
        if data.is_empty() {
            return Err(IngestError::EmptyPayload);
        }
        self.route_batch(page_count(data))
    }

    /// Routes a batch of `count` images or files, each page needing OCR.
    fn route_batch(&self, count: usize) -> Result<DocumentRoutingReport, IngestError> {
        if count == 0 {
            return Err(IngestError::EmptyPayload);
        }
        let routes = (0..count)
            .map(|idx| PageRoute::NeedsOcr {
                page_index: idx,
                raster_job: RasterJob::new(idx, self.config.default_dpi),
            })
            .collect();
        Ok(DocumentRoutingReport::new(routes))
    }

    /// Evaluates raw PDF bytes, traversing all pages and classifying routing dispositions.
    ///
    /// # Errors
    /// Returns [`IngestError::EmptyPayload`] if bytes are empty.
    /// Returns [`IngestError::ParseError`] if PDF binary format is invalid.
    /// Returns [`IngestError::UnpacksTooLarge`] if the objects of the PDF would take too much memory.
    pub fn route_pdf_bytes(&self, bytes: &[u8]) -> Result<DocumentRoutingReport, IngestError> {
        if bytes.is_empty() {
            return Err(IngestError::EmptyPayload);
        }

        let doc = loading::load(bytes, self.config.max_unpacked_objects)?;

        let pages = doc.get_pages();
        if pages.is_empty() {
            return Err(IngestError::ParseError(
                "PDF contains zero pages".to_string(),
            ));
        }

        let mut reader = PdfReader::new(&doc);
        let mut routes = Vec::with_capacity(pages.len());

        for (page_idx, (&page_num, &page_id)) in pages.iter().enumerate() {
            let page = (page_num, page_id);
            let inspection =
                PdfInspector::inspect(&mut reader, &doc, page_idx, page, &self.config)?;

            let route = if inspection.is_tounicode_corrupted {
                PageRoute::NeedsOcr {
                    page_index: page_idx,
                    raster_job: RasterJob::new(page_idx, self.config.default_dpi),
                }
            } else if inspection.has_valid_text && !inspection.is_annotated_scan {
                PageRoute::BornDigital {
                    page_index: page_idx,
                    text_layer: inspection.spatial_spans,
                    is_searchable_scan: inspection.is_searchable_scan,
                }
            } else {
                PageRoute::NeedsOcr {
                    page_index: page_idx,
                    raster_job: RasterJob::new(page_idx, self.config.default_dpi),
                }
            };

            routes.push(route);
        }

        Ok(DocumentRoutingReport::new(routes))
    }
}

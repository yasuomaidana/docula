//! Loading user-provided few-shot examples into an [`ExemplarPool`].
//!
//! A pool directory holds pairs `name.json` + `name.png|jpg|jpeg|pdf`: the document and the JSON a model
//! should extract from it. A PDF whose first page has a text layer gives its text directly. An image, or a
//! scanned PDF rendered by `pdf_oxide`, goes through the standard preprocessing and OCR. The layout and the
//! JSON become a [`TemplatePair`].

use super::reading::{SEARCHABLE_SCAN, usable_spans};
use super::{DoculaPipeline, DoculaPipelineError};
use docula_core::{DocumentSource, Doubt, SpatialSpan};
use docula_exemplar::{ExemplarMetadata, ExemplarPool, TemplatePair, compute_layout_fingerprint};
use docula_ingest::PageRoute;
use docula_ocr::SpatialLayoutMap;
use docula_preprocess::PageRasterBuffer;
use std::path::{Path, PathBuf};

/// Document extensions an example may have next to its JSON.
const ARTIFACT_EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "pdf"];

/// The document that belongs to the JSON file `json`, if one sits next to it.
fn artifact_for(json: &Path) -> Option<PathBuf> {
    ARTIFACT_EXTENSIONS
        .iter()
        .map(|ext| json.with_extension(ext))
        .find(|candidate| candidate.is_file())
}

const CENSORED_NUMBER: &str =
    "The model does not see a number that looks like a card number, but may be another number";

impl DoculaPipeline {
    /// Builds a pool from the examples in `dir`; a JSON file without a document next to it is an error.
    /// A missing directory gives an empty pool, so a pipeline stays zero-shot.
    ///
    /// An example that was read with doubt is accepted, see [`DoculaPipeline::exemplar_doubts`].
    ///
    /// # Errors
    /// Returns the I/O, JSON, preprocessing or OCR error of the first example that fails. An example without
    /// any text is an error too: it would show the model a JSON that comes from nothing.
    pub fn load_exemplar_pool(&self, dir: &Path) -> Result<ExemplarPool, DoculaPipelineError> {
        let mut pool = ExemplarPool::new().with_max_injected(self.config.max_injected_exemplars);
        if !dir.is_dir() {
            return Ok(pool);
        }
        let mut jsons: Vec<PathBuf> = std::fs::read_dir(dir)?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .collect();
        jsons.sort();
        for json in jsons {
            let artifact = artifact_for(&json).ok_or_else(|| {
                DoculaPipelineError::ExecutionFailure(format!(
                    "exemplar {} has no .png, .jpg or .pdf next to it",
                    json.display()
                ))
            })?;
            pool.register(self.load_exemplar(&json, artifact)?, None);
        }
        Ok(pool)
    }

    fn load_exemplar(
        &self,
        json: &Path,
        artifact: PathBuf,
    ) -> Result<TemplatePair, DoculaPipelineError> {
        let source = if artifact.extension().is_some_and(|ext| ext == "pdf") {
            DocumentSource::from_pdf_path(artifact.clone())
        } else {
            DocumentSource::from_image_path(artifact.clone())
        };
        // First, because it refuses what would fill the memory.
        let report = self.router.route_source(&source)?;
        let mut buffer = PageRasterBuffer::from_document_source(&source, self.config.dpi)?;
        let mut is_searchable_scan = false;
        let mut layout: fn(Vec<SpatialSpan>, (u32, u32)) -> SpatialLayoutMap =
            SpatialLayoutMap::from_spans;
        let spans = match report.routes.into_iter().next() {
            // Its boxes fit the page as it is, so the picture is not restored either.
            Some(PageRoute::BornDigital {
                text_layer,
                is_searchable_scan: is_scan,
                pictures,
                ..
            }) => {
                is_searchable_scan = is_scan;
                layout = SpatialLayoutMap::from_digital_page;
                let of_pictures = self.read_pictures(&buffer, pictures)?;
                let unread = of_pictures.unread.into_iter();
                let unread = unread.map(|picture| {
                    let mut span =
                        SpatialSpan::with_clamped_confidence("\u{FFFD}", picture.bbox, 0, 1.0);
                    span.distrust(Doubt::UnreadableRegion);
                    span
                });
                [text_layer, of_pictures.spans, unread.collect()].concat()
            }
            route => {
                self.preprocess_buffer(&mut buffer, None)?;
                let mut spans = self.ocr_engine.extract_spans(&buffer.image)?;
                if let Some(PageRoute::NeedsOcr { undrawn_text, .. }) = route {
                    spans.extend(undrawn_text);
                }
                spans
            }
        };
        let spans = usable_spans(spans);
        // U+FFFD stands for a region in which no character was read.
        if spans.iter().all(|span| span.text.trim() == "\u{FFFD}") {
            return Err(DoculaPipelineError::ExecutionFailure(format!(
                "no text was read from exemplar {}",
                artifact.display()
            )));
        }
        let layout = layout(spans, buffer.dimensions());
        let ground_truth_json = serde_json::from_slice(&std::fs::read(json)?)?;
        let name = json
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        Ok(TemplatePair {
            metadata: ExemplarMetadata {
                exemplar_id: name,
                vendor_name: None,
                vendor_tax_id: None,
                document_type: "example".to_string(),
                layout_fingerprint: compute_layout_fingerprint(&layout),
                created_at_unix: 0,
                is_searchable_scan,
            },
            source_artifact_path: Some(artifact),
            spatial_layout: layout,
            ground_truth_json,
        })
    }

    /// The lines of this pipeline's examples that were read with low confidence, the examples whose text is
    /// the text layer of a scan, and those with a number that is censored though it may be no card number. The
    /// model is shown them next to the right JSON, so a person should replace such an example, best by a digital
    /// PDF.
    #[must_use]
    pub fn exemplar_doubts(&self) -> Vec<String> {
        let doubts = |pair: &TemplatePair| {
            let id = &pair.metadata.exemplar_id;
            let lines = self.triage_gate.doubtful_lines(&pair.spatial_layout);
            let scan = pair.metadata.is_searchable_scan;
            let is_doubtful = self.prompt_censor().doubts(pair);
            lines
                .into_iter()
                .chain(scan.then(|| SEARCHABLE_SCAN.to_string()))
                .chain(is_doubtful.then(|| CENSORED_NUMBER.to_string()))
                .map(|line| format!("Example {id}: {line}"))
                .collect::<Vec<_>>()
        };
        self.exemplar_pool.all().iter().flat_map(doubts).collect()
    }

    /// Replaces this pipeline's exemplar pool with the examples of `[exemplars] pool_directory` (see
    /// [`PipelineConfig`](super::PipelineConfig)); without a directory the pool is left as it is.
    ///
    /// # Errors
    /// See [`DoculaPipeline::load_exemplar_pool`].
    pub fn with_configured_exemplars(mut self) -> Result<Self, DoculaPipelineError> {
        if let Some(dir) = self.config.exemplar_directory.clone() {
            self.exemplar_pool = self.load_exemplar_pool(&dir)?;
        }
        Ok(self)
    }
}

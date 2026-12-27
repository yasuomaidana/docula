//! Loading user-provided few-shot examples into an [`ExemplarPool`].
//!
//! A pool directory holds pairs `name.json` + `name.png|jpg|jpeg|pdf`: the document and the JSON a model
//! should extract from it. A PDF whose first page has a text layer gives its text directly. An image, or a
//! scanned PDF rendered by `pdf_oxide`, goes through the standard preprocessing and OCR. The layout and the
//! JSON become a [`TemplatePair`].

use super::{DoculaPipeline, DoculaPipelineError};
use docula_core::DocumentSource;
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

impl DoculaPipeline {
    /// Builds a pool from the examples in `dir`; a JSON file without a document next to it is an error.
    /// A missing directory gives an empty pool, so a pipeline stays zero-shot.
    ///
    /// # Errors
    /// Returns the I/O, JSON, preprocessing or OCR error of the first example that fails.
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
        let mut buffer = PageRasterBuffer::from_document_source(&source, self.config.dpi)?;
        let spans = match self.router.route_source(&source)?.routes.into_iter().next() {
            // Its boxes fit the page as it is, so the picture is not restored either.
            Some(PageRoute::BornDigital { text_layer, .. }) => text_layer,
            _ => {
                self.preprocess_buffer(&mut buffer, None)?;
                self.ocr_engine.extract_spans(&buffer.image)?
            }
        };
        let layout = SpatialLayoutMap::from_spans(spans, buffer.dimensions());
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
            },
            source_artifact_path: Some(artifact),
            spatial_layout: layout,
            ground_truth_json,
        })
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

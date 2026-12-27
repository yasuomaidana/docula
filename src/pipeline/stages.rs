//! Pipeline stages and facade extensions.

use super::{DoculaPipeline, DoculaPipelineError, ExtractionResult};
use docula_composer::{
    DocumentReconstructor, DroppedRegions, MultiDocumentSegmenter, ReconstructedDocument,
    ReconstructionConfig, Segmentation, SegmentationConfig, SubDocumentIdentity,
};
use docula_core::DocumentSource;
use docula_preprocess::PageRasterBuffer;
use docula_preprocess::filter::PreprocessingFilterChain;
use docula_schema::DocuValidate;
use serde::{Serialize, de::DeserializeOwned};

/// Generates the composer-backed stage wrappers: each builds its composer from an optional
/// config (defaulting when absent) and runs one method on the input.
macro_rules! composer_stage {
    ($(
        $(#[$doc:meta])*
        $name:ident($input:ident: $input_ty:ty, $config_ty:ty)
            => $composer:ident::$method:ident -> $output:ty;
    )+) => {$(
        $(#[$doc])*
        pub fn $name(
            &self,
            $input: $input_ty,
            config: Option<$config_ty>,
        ) -> Result<$output, DoculaPipelineError> {
            Ok($composer::new(config.unwrap_or_default()).$method($input)?)
        }
    )+};
}

/// What [`DoculaPipeline::segment_and_extract_batch`] read of one picture.
#[derive(Clone, Debug)]
#[must_use]
pub struct BatchExtraction<T> {
    /// One entry for each document found, in reading order.
    pub results: Vec<(SubDocumentIdentity, ExtractionResult<T>)>,
    /// Regions of the picture that were not read. They do not send the results to review, because most are bright
    /// spots; show [`DroppedRegions::reasons`] to whoever took the picture.
    pub dropped: DroppedRegions,
}

impl DoculaPipeline {
    composer_stage! {
        /// **Stage 1 (Image Merging)**: Merges multiple overlapping page raster buffers into a unified reconstructed canvas.
        merge_document_fragments(fragments: &[PageRasterBuffer], ReconstructionConfig)
            => DocumentReconstructor::reconstruct_from_buffers -> ReconstructedDocument;
        /// **Stage 1 (Image Merging)**: Merges multiple overlapping document sources into a unified reconstructed canvas.
        merge_document_source(sources: &[DocumentSource], ReconstructionConfig)
            => DocumentReconstructor::reconstruct_from_sources -> ReconstructedDocument;
        /// **Stage 2 (Instance Segmentation)**: Detects, segments, perspective-rectifies, and fingerprints multiple sub-documents.
        segment_multi_documents(parent: &PageRasterBuffer, SegmentationConfig)
            => MultiDocumentSegmenter::segment_from_buffer -> Segmentation;
        /// **Stage 2 (Instance Segmentation)**: Detects, segments, perspective-rectifies, and fingerprints multiple sub-documents from source.
        segment_multi_document_source(source: &DocumentSource, SegmentationConfig)
            => MultiDocumentSegmenter::segment_from_source -> Segmentation;
    }

    /// **Stage 3 (Preprocessing)**: Applies a physical restoration filter chain to an in-memory page buffer.
    pub fn preprocess_buffer(
        &self,
        buffer: &mut PageRasterBuffer,
        filter_chain: Option<&PreprocessingFilterChain>,
    ) -> Result<(), DoculaPipelineError> {
        if let Some(chain) = filter_chain {
            chain
                .process(&mut buffer.image)
                .map_err(DoculaPipelineError::Preprocess)?;
        } else {
            let default_chain = PreprocessingFilterChain::bad_shape_reconstruction_pipeline();
            default_chain
                .process(&mut buffer.image)
                .map_err(DoculaPipelineError::Preprocess)?;
        }
        Ok(())
    }

    /// **Scenario 1 Facade**: Reconstructs a large document from multiple camera shots,
    /// applies physical restoration, and extracts structured data `T`. Only the first page of each fragment is
    /// used; a fragment with more pages sends the result to review.
    pub async fn reconstruct_and_extract<T>(
        &self,
        fragments: &[DocumentSource],
        config: Option<ReconstructionConfig>,
    ) -> Result<ExtractionResult<T>, DoculaPipelineError>
    where
        T: DocuValidate + schemars::JsonSchema + DeserializeOwned + Serialize + Send + Sync + Clone,
    {
        let doc_id = fragments
            .first()
            .map(|s| s.infer_document_id())
            .unwrap_or_else(|| "reconstructed-doc".to_string());
        let mut unread = Vec::new();
        for (i, fragment) in fragments.iter().enumerate() {
            let pages = self.unread_pages(fragment)?;
            unread.extend(pages.into_iter().map(|page| match fragments.len() {
                1 => page,
                _ => format!("{page} of fragment {}", i + 1),
            }));
        }
        // The router has refused what would fill the memory, so the fragments can be rendered.
        let merged = self.merge_document_source(fragments, config)?;
        let reading = self.read_buffer(merged.buffer, unread)?;
        self.extract_with_reading(&doc_id, reading).await
    }

    /// **Scenario 2 Facade**: Ingests a single photo containing multiple smaller documents,
    /// identifies each document instance, perspective-rectifies each, and extracts batch schema `T`. Only the first page of
    /// `source` is used; if it has more pages, every result goes to review.
    ///
    /// Regions are dropped by size and shape (see [`SegmentationConfig`]), and only the 32 largest are kept.
    /// [`BatchExtraction::dropped`] says how many were dropped and why.
    ///
    /// Documents are bright regions with something dark between them, so lay them apart on a dark ground:
    /// - Receipts that touch or overlap are one document, unless a dark line, such as a shadow, separates them.
    /// - Receipts on a bright table or sheet of paper are one document together with it. This is also so if each has a
    ///   dark outline, because boxes printed on a form look the same.
    /// - Receipts on a dark mat on a bright table are documents of their own, if the mat is seen around them by more than
    ///   1 % of the picture (the square root of its pixels) and the table is bare. A table that fills the picture is
    ///   counted in [`BatchExtraction::dropped`]. One that does not is a document too, and the receipts on it are read
    ///   twice. A table with 20 or more small dark things on it, such as a dotted cloth, looks like a printed page and is
    ///   one document with all that lies on it.
    /// - Boxes and tables printed on a page belong to it. If the page has hardly any print outside of them, such as a
    ///   blank form, this holds only for lines up to 1 % of the picture, on at least two sides of each table. With wider
    ///   ones the cells are documents. So is a bright field in a dark band that runs up to the edge of the page.
    pub async fn segment_and_extract_batch<T>(
        &self,
        source: &DocumentSource,
        config: Option<SegmentationConfig>,
    ) -> Result<BatchExtraction<T>, DoculaPipelineError>
    where
        T: DocuValidate + schemars::JsonSchema + DeserializeOwned + Serialize + Send + Sync + Clone,
    {
        // First, because it refuses what would fill the memory.
        let unread = self.unread_pages(source)?;
        let Segmentation { documents, dropped } =
            self.segment_multi_document_source(source, config)?;
        let mut results = Vec::with_capacity(documents.len());

        for subdoc in documents {
            let reading = self.read_buffer(subdoc.buffer, unread.clone())?;
            let ext = self
                .extract_with_reading(&subdoc.identity.instance_id, reading)
                .await?;
            results.push((subdoc.identity, ext));
        }

        Ok(BatchExtraction { results, dropped })
    }
}

//! Pipeline stages and facade extensions.

use super::reading::Unread;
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
    /// What of the picture was not read. Text in none of the documents, a document that may be several and more than 32
    /// documents send every result to review ([`DroppedRegions::review_reasons`]). The other regions do not, because
    /// most are bright spots; show [`DroppedRegions::reasons`] to whoever took the picture.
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
    /// used; a fragment with more pages sends the result to review, and so does one with values of form fields or notes
    /// that a picture of the page does not show.
    ///
    /// # Errors
    /// Photos that `StitchMode::PlanarHomography` cannot join are an error that names the pair. No item for review is
    /// made for them, so the caller has to keep the photos.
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
        let mut unread = Unread::default();
        if let [only] = fragments {
            unread = self.unread_beside_picture(only)?;
        } else {
            for (i, fragment) in fragments.iter().enumerate() {
                let name = format!("fragment {}", i + 1);
                unread.add(self.unread_beside_picture(fragment)?, &name);
            }
        }
        // The router has refused what would fill the memory, so the fragments can be rendered.
        let merged = self.merge_document_source(fragments, config)?;
        let reading = self.read_buffer(merged.buffer, unread)?;
        self.extract_with_reading(&doc_id, reading).await
    }

    /// **Scenario 2 Facade**: Ingests a single photo containing multiple smaller documents,
    /// identifies each document instance, perspective-rectifies each, and extracts batch schema `T`. Only the first page of
    /// `source` is used; if it has more pages, or values of form fields or notes that a picture of the page does not show,
    /// every result goes to review.
    ///
    /// Regions are dropped by size and shape (see [`SegmentationConfig`]), and only the 32 largest are kept.
    /// [`BatchExtraction::dropped`] says how many were dropped and why. When text was seen that is in none of the documents,
    /// or a document may be several ones, every result goes to review with the reason.
    ///
    /// **How to take a photo that works:** lay the receipts flat on something plain and dark, such as a black folder or a
    /// dark table, with a finger's width of it around each one, and switch on the light. No receipt touches another one
    /// or reaches over the edge of the folder. Do not line them up exactly: receipts in a straight row look like the fields of
    /// one page.
    ///
    /// Documents are bright regions with something dark between them, and sheets of any brightness with three lines of
    /// legible text whose edge can be seen:
    /// - Receipts that touch or overlap are one document, unless a dark line, such as a shadow, separates them.
    /// - Receipts straight on a bright table are documents of their own if the table has another brightness than they and all
    ///   text is on them. On light wood, stone, a patterned cloth or a sheet of paper they are often one document together
    ///   with it, without a reason. This is also so if each has a dark outline, because boxes printed on a form look the same.
    /// - A page with cards, such as a bill with two shaded fields side by side, looks like receipts on a table. When a line
    ///   stands beside the cards, or the cards are in a row, all is one document, and the results go to
    ///   review because it may be several. Receipts in a row like that are one document too.
    /// - A receipt of dark paper or in the shade is a document too. If its edge cannot be seen, for example on dark wood, or
    ///   if a shadow cuts it in two, its text is reported and the results go to review. What has fewer than three lines of
    ///   legible text is not reported.
    /// - Receipts on a dark mat, folder or tray are documents of their own, on a plain table as well as on wood, stone or a
    ///   patterned cloth and in dim light. The mat has to be seen around them by more than 1 % of the picture (the square
    ///   root of its pixels), and on a table that is not plain, one receipt on it needs a few lines of legible text. Else
    ///   all is one document. A receipt that lies beside the mat is a document if its edge can be seen; else, or
    ///   if it lies half on the mat, its text is reported.
    /// - A table that fills the picture is counted in [`BatchExtraction::dropped`]. One that does not is a document too,
    ///   and the receipts on it are read twice. Dark stripes, joints between boards, strong grain or a deep shadow can
    ///   cut a table into pieces. Long strips of it are left out and counted, because no lines of text are on them; so is a
    ///   long receipt (beyond 1:6) whose text is too faint, small or blurred to see. Pieces of other shapes are returned
    ///   as documents without text.
    /// - Boxes and tables printed on a page belong to it. An exception is a field with a block of text, higher than 9 % of
    ///   the picture (four or five lines), in a dark band wider than 1 %: it looks like a receipt on a mat, and is read
    ///   twice. If the page has hardly any print outside of its boxes, boxes with such wide lines are documents too, except
    ///   for flat rows without text. So is a bright field in a dark band that runs up to the edge of the page.
    pub async fn segment_and_extract_batch<T>(
        &self,
        source: &DocumentSource,
        config: Option<SegmentationConfig>,
    ) -> Result<BatchExtraction<T>, DoculaPipelineError>
    where
        T: DocuValidate + schemars::JsonSchema + DeserializeOwned + Serialize + Send + Sync + Clone,
    {
        // First, because it refuses what would fill the memory.
        let unread = self.unread_beside_picture(source)?;
        let Segmentation { documents, dropped } =
            self.segment_multi_document_source(source, config)?;
        let mut results = Vec::with_capacity(documents.len());

        for subdoc in documents {
            let reading = self
                .read_buffer(subdoc.buffer, unread.clone())?
                .with_missing(dropped.review_reasons());
            let ext = self
                .extract_with_reading(&subdoc.identity.instance_id, reading)
                .await?;
            results.push((subdoc.identity, ext));
        }

        Ok(BatchExtraction { results, dropped })
    }
}

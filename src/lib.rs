//! # docula
//!
//! Sovereign document intelligence engine in Rust.

pub mod pipeline;

pub use docula_compliance as compliance;
pub use docula_composer as composer;
pub use docula_composer::{
    ComposerError, DocumentReconstructor, DroppedRegions, JoinReason, JoinedDocument,
    MultiDocumentSegmenter, PairwiseAlignment, ReconstructedDocument, ReconstructionConfig,
    RegistrationMethod, Segmentation, SegmentationConfig, SegmentedSubDocument, StitchMode,
    SubDocumentIdentity,
};
pub use docula_core::*;
pub use docula_domains as domains;
pub use docula_exemplar as exemplar;
pub use docula_hitl as hitl;
pub use docula_ingest as ingest;
pub use docula_llm as llm;
pub use docula_ocr as ocr;
pub use docula_preprocess as preprocess;
pub use docula_preprocess::{VectorizedRegion, VisualRegion};
pub use docula_rag as rag;
pub use docula_schema as schema;
pub use docula_schema::{
    DocuValidate, ValidationError, ValidationMode, ValidationOutcome, Validator, docula_model,
};
pub use docula_vision_codes as vision_codes;
pub use pipeline::{
    BatchExtraction, DoculaPipeline, DoculaPipelineBuilder, ExtractionResult, PipelineConfig,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_root_reexports() {
        let point = Point::new(0.1, 0.2).expect("valid normalized point");
        assert_eq!(point.x, 0.1);
        assert_eq!(point.y, 0.2);

        let rasterizer = preprocess::TinySkiaRasterizer::new();
        let _ = rasterizer;

        let router = ingest::DocumentRouter::new();
        let _ = router;

        let mock_ocr = ocr::MockOcrEngine::new();
        let _ = mock_ocr;

        let redactor = compliance::ComplianceRedactor::default();
        let _ = redactor;

        let dfa = schema::SchemaDfa::compile_json(r#"{"type":"object"}"#).unwrap();
        assert_eq!(dfa.root_type(), "object");

        let backend = llm::CandleBackend::new("model.gguf");
        let _ = backend;

        let retriever = rag::RagRetriever::default();
        let _ = retriever;

        let exemplar_pool = exemplar::ExemplarPool::new();
        let _ = exemplar_pool;

        let triage_gate = hitl::TriageGate::default();
        let _ = triage_gate;

        let code_detector = vision_codes::OpticalCodeDetector::new();
        let _ = code_detector;

        let invoice_item = domains::LineItem::new("Widget", 2.0, 10.0);
        assert_eq!(invoice_item.total, 20.0);

        let bank_tx = domains::BankTransaction::credit("2026-10-12", "Deposit", 100.0);
        assert_eq!(bank_tx.amount, 100.0);

        let reconstructor =
            composer::DocumentReconstructor::new(composer::ReconstructionConfig::default());
        let _ = reconstructor;

        let segmenter =
            composer::MultiDocumentSegmenter::new(composer::SegmentationConfig::default());
        let _ = segmenter;

        let receipt_item = domains::ReceiptItem::new("Coffee", 4.5);
        assert_eq!(receipt_item.total, 4.5);

        let container = domains::ShippingContainer::new("CSQU3054383");
        assert_eq!(container.container_number, "CSQU3054383");

        let pipeline = DoculaPipeline::new();
        assert_eq!(pipeline.config().dpi, 150);
    }
}

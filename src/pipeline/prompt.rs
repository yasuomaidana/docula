//! Prompt text and the picture handed to reviewers: free functions of the extraction flow.

use super::DoculaPipeline;
use super::censor::ABOUT_MASK;
use super::sanitize::MASK;
use docula_ocr::SpatialLayoutMap;
use docula_rag::DocumentChunk;
use docula_schema::ValidationError;
use docula_vision_codes::OpticalCodeResult;

/// The page as PNG bytes, for the reviewer and the archive; `None` if it cannot be encoded.
pub(super) fn encode_png(page: &image::RgbaImage) -> Option<Vec<u8>> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    page.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    Some(bytes.into_inner())
}

pub(super) fn append_repair_feedback(user_prompt: &mut String, domain_errors: &[ValidationError]) {
    user_prompt.push_str("\n\nINTEGRITY VALIDATION REPAIR REQUIRED:\n");
    for err in domain_errors {
        user_prompt.push_str(&format!("- [{}] {}\n", err.field_path, err.error_message));
    }
    user_prompt.push_str("Please correct these discrepancies and output valid JSON.");
}

pub(super) fn build_prompt_context(
    examples: &str,
    formatted_text: &str,
    codes: &[OpticalCodeResult],
    rag_context: &str,
) -> String {
    let mut context = format!("{examples}DOCUMENT SPATIAL LAYOUT:\n{formatted_text}\n");
    let mut is_censored = examples.contains(MASK) || rag_context.contains(MASK);
    if !rag_context.is_empty() {
        context.push_str("\nRETRIEVAL-AUGMENTED CONTEXT (RAG):\n");
        context.push_str(rag_context);
        context.push('\n');
    }
    if !codes.is_empty() {
        context.push_str("\nDECODED OPTICAL CODES & FINANCIAL PAYLOADS:\n");
        for code in codes {
            is_censored |= code.raw_content.contains(MASK);
            // Quoted and escaped, so that a code stays on its line and cannot write headings of its own.
            context.push_str(&format!(
                "- Format: {:?}, Raw: {:?}\n",
                code.code_type, code.raw_content
            ));
            if let Some(fin) = &code.financial_payload {
                context.push_str(&format!("  Financial: {fin:?}\n"));
            }
        }
    }
    if is_censored {
        context.push('\n');
        context.push_str(ABOUT_MASK);
    }
    context
}

impl DoculaPipeline {
    /// The chunks that fit the query, and their text for the prompt. Both are empty when retrieval is off.
    pub(super) fn retrieve_context(
        &self,
        query: &str,
        layout: &SpatialLayoutMap,
    ) -> (Vec<DocumentChunk>, String) {
        if !self.config.enable_rag {
            return Default::default();
        }
        let mut retriever = self.rag_retriever.clone().unwrap_or_default();
        retriever.index_page(0, layout);
        let mut chunks = retriever.retrieve(query, None);
        if let (true, Some(first_line)) = (chunks.is_empty(), layout.lines.first()) {
            chunks = retriever.retrieve(&first_line.text, None);
        }
        let censor = self.prompt_censor();
        let texts = chunks.iter();
        let context = texts
            .map(|chunk| censor.chunk(&chunk.text, layout) + "\n")
            .collect();
        (chunks, context)
    }
}

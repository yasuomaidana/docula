//! Prompt text and the picture handed to reviewers: free functions of the extraction flow.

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
    if !rag_context.is_empty() {
        context.push_str("\nRETRIEVAL-AUGMENTED CONTEXT (RAG):\n");
        context.push_str(rag_context);
        context.push('\n');
    }
    if !codes.is_empty() {
        context.push_str("\nDECODED OPTICAL CODES & FINANCIAL PAYLOADS:\n");
        for code in codes {
            // Quoted and escaped, so that a code stays on its line and cannot write headings of its own.
            context.push_str(&format!(
                "- Format: {:?}, Raw: {:?}\n",
                code.code_type, code.raw_content
            ));
            if let Some(fin) = &code.financial_payload
                && fin.standard().is_some()
            {
                context.push_str(&format!("  Financial: {fin:?}\n"));
            }
        }
    }
    context
}

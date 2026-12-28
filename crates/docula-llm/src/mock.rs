//! A backend for tests: it answers with the text it was given, whatever the prompt says.
//!
//! Only with the feature `mock`, so that a canned answer is always a decision of the caller. There is no mock
//! without a response: one that makes up values would look like a model that read them.

use crate::backend::LlmBackend;
use crate::error::LlmError;
use async_trait::async_trait;
use docula_schema::{DfaLogitsMasker, SchemaDfa};
use std::sync::{Arc, Mutex};

/// Returns the canned response it was made with and records the prompts. For tests.
#[derive(Clone, Debug)]
pub struct MockLlmBackend {
    canned_response: String,
    bypass_grammar: bool,
    prompts: Arc<Mutex<Vec<(String, String)>>>,
}

impl MockLlmBackend {
    fn new(canned_response: String, bypass_grammar: bool) -> Self {
        Self {
            canned_response,
            bypass_grammar,
            prompts: Arc::default(),
        }
    }

    /// Constructs a mock backend with a fixed canned JSON response validated by the schema DFA.
    #[must_use]
    pub fn with_canned_response(response: impl Into<String>) -> Self {
        Self::new(response.into(), false)
    }

    /// Constructs a mock backend with a raw canned response that bypasses DFA grammar acceptance checks.
    #[must_use]
    pub fn with_raw_response(response: impl Into<String>) -> Self {
        Self::new(response.into(), true)
    }

    /// Every `(system, user)` prompt pair received so far, oldest first.
    #[must_use]
    pub fn prompts(&self) -> Vec<(String, String)> {
        self.prompts.lock().expect("prompt log").clone()
    }

    /// The user prompt of the most recent call, if any.
    #[must_use]
    pub fn last_user_prompt(&self) -> Option<String> {
        self.prompts
            .lock()
            .expect("prompt log")
            .last()
            .map(|(_, user)| user.clone())
    }
}

#[async_trait]
impl LlmBackend for MockLlmBackend {
    fn name(&self) -> &'static str {
        "mock-deterministic-backend"
    }

    async fn generate_constrained(
        &self,
        system_prompt: &str,
        user_prompt: &str,
        schema: &schemars::Schema,
    ) -> Result<String, LlmError> {
        self.prompts
            .lock()
            .expect("prompt log")
            .push((system_prompt.to_string(), user_prompt.to_string()));
        let masker = DfaLogitsMasker::new(SchemaDfa::compile(schema)?);
        if !self.bypass_grammar && !masker.dfa().is_accepted(&self.canned_response) {
            return Err(LlmError::InferenceFailure(
                "Canned response does not conform to the required JSON schema".to_string(),
            ));
        }
        Ok(self.canned_response.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::{fixture, rstest};
    use schemars::JsonSchema;

    #[derive(JsonSchema)]
    #[allow(dead_code)]
    struct SimpleRecord {
        id: u32,
        name: String,
        total: f64,
    }

    const FITS: &str = r#"{"id": 1, "name": "Acme Invoice", "total": 450.0}"#;
    const DOES_NOT_FIT: &str = r#"{"wrong_field": 123}"#;

    #[fixture]
    fn schema() -> schemars::Schema {
        schemars::schema_for!(SimpleRecord)
    }

    #[rstest]
    #[case::canned(MockLlmBackend::with_canned_response(FITS), Some(FITS))]
    #[case::canned_not_fitting(MockLlmBackend::with_canned_response(DOES_NOT_FIT), None)]
    #[case::raw_not_fitting(MockLlmBackend::with_raw_response(DOES_NOT_FIT), Some(DOES_NOT_FIT))]
    #[tokio::test]
    async fn the_answer_is_the_given_text_or_an_error(
        #[case] backend: MockLlmBackend,
        #[case] answer: Option<&str>,
        schema: schemars::Schema,
    ) {
        let result = backend.generate_constrained("System", "User", &schema);
        assert_eq!(result.await.ok().as_deref(), answer);
        assert_eq!(backend.last_user_prompt().as_deref(), Some("User"));
        assert_eq!(backend.prompts(), [("System".into(), "User".into())]);
    }
}

//! A remote model that records what it is sent.

use docula::llm::{LlmBackend, LlmError};
use std::sync::Mutex;

#[derive(Default)]
pub struct RecordingRemote {
    pub requests: Mutex<Vec<String>>,
    pub answer: String,
}

impl RecordingRemote {
    /// Everything that was sent.
    pub fn sent(&self) -> String {
        self.requests.lock().expect("requests").join("\n")
    }
}

#[async_trait::async_trait]
impl LlmBackend for RecordingRemote {
    fn name(&self) -> &'static str {
        "recording-remote"
    }

    fn is_remote(&self) -> bool {
        true
    }

    async fn generate_constrained(
        &self,
        system_prompt: &str,
        user_prompt: &str,
        schema: &schemars::Schema,
    ) -> Result<String, LlmError> {
        let request = format!("{system_prompt}\n{user_prompt}\n{:?}", schema.as_value());
        self.requests.lock().expect("requests").push(request);
        Ok(self.answer.clone())
    }
}

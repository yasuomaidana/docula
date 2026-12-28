use crate::error::LlmError;
use async_trait::async_trait;

/// Sovereign abstraction trait for local embedded and remote LLM inference engines.
#[async_trait]
pub trait LlmBackend: Send + Sync {
    /// Human-readable identifier and version of the backend engine.
    fn name(&self) -> &'static str;

    /// `true` when running the backend sends prompts to another machine. Such a backend must be refused
    /// when `zero_data_egress` is set.
    fn is_remote(&self) -> bool {
        false
    }

    /// Whether the backend could run now. The pipeline asks this before it checks whether data may leave, so that
    /// nobody switches `zero_data_egress` off for a backend that cannot run anyway. Therefore it must not send
    /// anything, not even to find out whether a server answers.
    ///
    /// # Errors
    /// The reason why no generation can succeed, such as [`LlmError::NotImplemented`].
    fn check_ready(&self) -> Result<(), LlmError> {
        Ok(())
    }

    /// Executes autoregressive token generation constrained by a compiled JSON Schema grammar.
    async fn generate_constrained(
        &self,
        system_prompt: &str,
        user_prompt: &str,
        schema: &schemars::Schema,
    ) -> Result<String, LlmError>;
}

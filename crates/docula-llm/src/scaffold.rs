//! What the backends that cannot run a model yet have in common.

/// Implements [`LlmBackend`](crate::LlmBackend) for a local backend without inference: it has a name, and every
/// generation is [`LlmError::NotImplemented`](crate::LlmError::NotImplemented). DOC-1201 replaces each use by a real
/// implementation.
macro_rules! backend_without_inference {
    ($backend:ty, $name:literal) => {
        #[async_trait::async_trait]
        impl $crate::LlmBackend for $backend {
            fn name(&self) -> &'static str {
                $name
            }

            fn check_ready(&self) -> Result<(), $crate::LlmError> {
                Err($crate::LlmError::NotImplemented($name))
            }

            async fn generate_constrained(
                &self,
                _system_prompt: &str,
                _user_prompt: &str,
                _schema: &schemars::Schema,
            ) -> Result<String, $crate::LlmError> {
                Err($crate::LlmError::NotImplemented($name))
            }
        }
    };
}
pub(crate) use backend_without_inference;

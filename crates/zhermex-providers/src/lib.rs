pub mod openai_compat;

use std::sync::Arc;

use zhermex_core::Result;
use zhermex_core::config::{ProviderConfig, ProviderKind};
use zhermex_core::traits::LlmProvider;

pub use openai_compat::OpenAiCompatProvider;

/// Factory creating an `LlmProvider` implementation from YAML provider config.
pub fn build_provider(cfg: &ProviderConfig) -> Result<Arc<dyn LlmProvider>> {
    match cfg.kind {
        ProviderKind::OpenAiCompat => Ok(Arc::new(OpenAiCompatProvider::from_config(cfg)?)),
    }
}

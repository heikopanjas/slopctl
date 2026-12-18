//! LLM provider catalog
//!
//! Everything slopctl knows about a provider comes from this catalog: the API format its chat
//! endpoint speaks, the endpoints, the API key variable, the default model and the request
//! settings. No provider or model is named in code. The registry is loaded
//! from `model-defaults.yml` in the global template cache. There is no
//! compile-time embedded fallback: the catalog is authoritative, matching
//! `templates.yml` and `agent-defaults.yml`, and callers must handle a missing
//! or unparsable cache by pointing the user at `slopctl models --update`, which refreshes an existing
//! catalog (`templates --update` only fetches it when it is missing).

use std::{collections::BTreeMap, path::Path};

use serde::{Deserialize, Serialize};

use crate::Result;

/// File name of the model defaults catalog
pub const MODEL_DEFAULTS_FILE: &str = "model-defaults.yml";

/// Top-level YAML representation of the model defaults catalog
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCatalog
{
    /// Catalog schema version
    #[serde(default = "default_catalog_version")]
    pub version:   u32,
    /// Known provider configurations
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<ProviderEntry>
}

impl ModelCatalog
{
    /// The provider entry called `name`
    ///
    /// # Errors
    ///
    /// Returns an error naming the catalog's providers when none is called `name`
    pub fn provider(&self, name: &str) -> Result<&ProviderEntry>
    {
        self.providers
            .iter()
            .find(|provider| provider.name == name)
            .ok_or_else(|| anyhow::anyhow!("Unknown provider '{}'. Providers in {}: {}", name, MODEL_DEFAULTS_FILE, self.names().join(", ")))
    }

    /// The first provider, in catalog order, whose API key variable `env` finds
    ///
    /// Providers without `api_key_env` are never detected: they need no key, so they would always match.
    pub fn detect_from_env(&self, env: fn(&str) -> Option<String>) -> Option<&ProviderEntry>
    {
        self.providers.iter().find(|provider| provider.api_key_env.as_deref().and_then(env).is_some())
    }

    /// Provider names in catalog order
    pub fn names(&self) -> Vec<&str>
    {
        self.providers.iter().map(|provider| provider.name.as_str()).collect()
    }

    /// API key variables of the providers that have one, in catalog order
    pub fn api_key_envs(&self) -> Vec<&str>
    {
        self.providers.iter().filter_map(|provider| provider.api_key_env.as_deref()).collect()
    }
}

/// Request and stream format a provider's chat endpoint speaks
///
/// A format names a wire protocol, not a provider: any provider whose endpoint speaks it needs only
/// a catalog entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApiFormat
{
    /// Chat Completions: system role in `messages`, server-sent events, bearer authentication
    OpenAi,
    /// Messages: `system` apart from `messages`, typed server-sent events, `x-api-key` authentication
    Anthropic,
    /// Ollama chat: settings under `options`, one JSON object per line, bearer authentication when keyed
    Ollama
}

impl ApiFormat
{
    /// The format's name as written in the catalog
    pub fn name(self) -> &'static str
    {
        match self
        {
            | Self::OpenAi => "openai",
            | Self::Anthropic => "anthropic",
            | Self::Ollama => "ollama"
        }
    }
}

/// YAML representation of a single provider entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderEntry
{
    /// Provider identifier
    pub name:            String,
    /// API format the chat endpoint speaks
    pub api:             ApiFormat,
    /// Environment variable for the API key; absent for providers that need none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_env:     Option<String>,
    /// Chat endpoint URL
    pub endpoint:        String,
    /// Model-listing endpoint URL
    pub models_endpoint: String,
    /// Default model identifier
    pub default_model:   String,
    /// Upper bound of generated tokens per request
    pub max_tokens:      u32,
    /// Fixed headers sent with every request, such as an API version
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers:         BTreeMap<String, String>
}

fn default_catalog_version() -> u32
{
    1
}

/// Load the model defaults catalog from a template cache directory
///
/// # Errors
///
/// Returns an error if `model-defaults.yml` is missing, unreadable, unparsable,
/// or fails validation. Callers should point the user at
/// `slopctl models --update` when this fails.
pub fn load_model_catalog_from_dir(config_dir: &Path) -> Result<ModelCatalog>
{
    crate::utils::load_catalog(config_dir, MODEL_DEFAULTS_FILE, validate_model_catalog)
}

/// Parse and validate a model defaults YAML catalog
///
/// # Errors
///
/// Returns an error if YAML parsing or validation fails.
pub fn parse_model_catalog(content: &str) -> Result<ModelCatalog>
{
    crate::utils::parse_catalog(content, validate_model_catalog)
}

/// Validate model defaults catalog structure
///
/// # Errors
///
/// Returns an error when required fields are empty, names are duplicated,
/// endpoint URLs are missing, or `max_tokens` is 0.
pub fn validate_model_catalog(catalog: &ModelCatalog) -> Result<()>
{
    crate::utils::validate_named_entries(catalog.version, &catalog.names(), &crate::utils::CatalogKind {
        catalog:   "model defaults",
        entry:     "provider",
        duplicate: "provider entry",
        version:   1,
        command:   "models"
    })?;

    for provider in &catalog.providers
    {
        require!(provider.endpoint.trim().is_empty() == false, Err(anyhow::anyhow!("provider '{}' endpoint cannot be empty", provider.name)));
        require!(provider.models_endpoint.trim().is_empty() == false, Err(anyhow::anyhow!("provider '{}' models_endpoint cannot be empty", provider.name)));
        require!(provider.default_model.trim().is_empty() == false, Err(anyhow::anyhow!("provider '{}' default_model cannot be empty", provider.name)));
        require!(provider.max_tokens > 0, Err(anyhow::anyhow!("provider '{}' max_tokens must be greater than 0", provider.name)));
    }

    Ok(())
}

#[cfg(test)] mod tests;

//! Default LLM provider configurations
//!
//! Provides a registry of provider-specific settings: API endpoints, API key
//! environment variables, and default model identifiers. The registry is loaded
//! from `model-defaults.yml` in the global template cache. There is no
//! compile-time embedded fallback: the catalog is authoritative, matching
//! `templates.yml` and `agent-defaults.yml`, and callers must handle a missing
//! or unparsable cache by pointing the user at `slopctl models --update`, which refreshes an existing
//! catalog (`templates --update` only fetches it when it is missing).

use std::path::Path;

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

/// YAML representation of a single provider entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderEntry
{
    /// Provider identifier
    pub name:            String,
    /// Environment variable for the API key (absent for Ollama)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_env:     Option<String>,
    /// Chat-completions endpoint URL
    pub endpoint:        String,
    /// Model-listing endpoint URL
    pub models_endpoint: String,
    /// Default model identifier
    pub default_model:   String
}

fn default_catalog_version() -> u32
{
    1
}

fn get_provider_entry<'a>(catalog: &'a ModelCatalog, provider: &str) -> Option<&'a ProviderEntry>
{
    catalog.providers.iter().find(|p| p.name == provider)
}

/// Get the API key environment variable name for a provider from a specific catalog
///
/// Returns `None` if the provider is not in the catalog or requires no key (Ollama).
pub fn get_api_key_env_from_catalog<'a>(catalog: &'a ModelCatalog, provider: &str) -> Option<&'a str>
{
    get_provider_entry(catalog, provider).and_then(|p| p.api_key_env.as_deref())
}

/// Get the default model for a provider from a specific catalog
pub fn get_default_model_from_catalog<'a>(catalog: &'a ModelCatalog, provider: &str) -> Option<&'a str>
{
    get_provider_entry(catalog, provider).map(|p| p.default_model.as_str())
}

/// Get the chat-completions endpoint URL for a provider from a specific catalog
pub fn get_endpoint_from_catalog<'a>(catalog: &'a ModelCatalog, provider: &str) -> Option<&'a str>
{
    get_provider_entry(catalog, provider).map(|p| p.endpoint.as_str())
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
/// Returns an error when required fields are empty, names are duplicated, or
/// endpoint URLs are missing.
pub fn validate_model_catalog(catalog: &ModelCatalog) -> Result<()>
{
    let names: Vec<&str> = catalog.providers.iter().map(|provider| provider.name.as_str()).collect();
    crate::utils::validate_named_entries(catalog.version, &names, &crate::utils::CatalogKind {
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
    }

    Ok(())
}

#[cfg(test)] mod tests;

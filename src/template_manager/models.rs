//! Model defaults catalog command

use owo_colors::OwoColorize;

use super::{TemplateManager, catalog_file::CatalogFile};
use crate::{
    Result,
    model_defaults::{self, MODEL_DEFAULTS_FILE},
    ui::Mark
};

/// The model defaults catalog in the config directory
const MODEL_CATALOG: CatalogFile = CatalogFile {
    file_name: MODEL_DEFAULTS_FILE,
    command:   "models",
    validate:  |content| {
        model_defaults::parse_model_catalog(content)
            .map(|catalog| format!("version {}, {} provider{}", catalog.version, catalog.providers.len(), crate::utils::plural(catalog.providers.len(), "", "s")))
    }
};

impl TemplateManager
{
    /// Returns true if the global model defaults catalog exists
    pub fn has_model_defaults(&self) -> bool
    {
        self.config_dir.join(MODEL_DEFAULTS_FILE).exists()
    }

    /// Downloads or copies model defaults from a source
    ///
    /// Supports the same source forms as templates: GitHub URL or local path.
    ///
    /// # Errors
    ///
    /// Returns an error if the source cannot be read, copied, downloaded, or parsed.
    pub fn download_or_copy_model_defaults(&self, source: &str) -> Result<()>
    {
        MODEL_CATALOG.install(&self.ui, &self.github, &self.config_dir, source)
    }

    /// List known model defaults from the catalog
    ///
    /// # Errors
    ///
    /// Returns an error if the effective catalog cannot be loaded.
    pub fn list_models_catalog(&self) -> Result<()>
    {
        let catalog = model_defaults::load_model_catalog_from_dir(&self.config_dir)?;
        let source = self.config_dir.join(MODEL_DEFAULTS_FILE).display().to_string();

        self.ui.heading("Model Defaults:");
        self.ui.item(Mark::Info, &format!("Source: {}", source.yellow()));
        self.ui.item(Mark::Info, &format!("Version: {}", catalog.version.to_string().green()));
        self.ui.blank();

        for provider in &catalog.providers
        {
            self.ui.heading(&provider.name);
            self.ui.item(Mark::Info, &format!("default model: {}", provider.default_model.yellow()));
            self.ui.item(Mark::Info, &format!("endpoint: {}", provider.endpoint.yellow()));
            self.ui.item(Mark::Info, &format!("models endpoint: {}", provider.models_endpoint.yellow()));
            if let Some(env_var) = &provider.api_key_env
            {
                self.ui.item(Mark::Info, &format!("api key env: {}", env_var.yellow()));
            }
        }

        Ok(())
    }

    /// Verify local model defaults for YAML validity and source freshness
    ///
    /// # Arguments
    ///
    /// * `source` - URL or local path used as the model defaults source
    ///
    /// # Errors
    ///
    /// Returns an error summarising the number of issues found.
    pub fn verify_models(&self, source: &str) -> Result<()>
    {
        MODEL_CATALOG.verify(&self.ui, &self.github, &self.config_dir, source)
    }
}

#[cfg(test)] mod tests;

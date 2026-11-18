//! Single-file YAML catalogs that live in the config directory
//!
//! `agents --update` and `models --update` install and verify their catalogs the same way, so the
//! source handling, validation and freshness check live here once.

use std::{fs, path::Path};

use owo_colors::OwoColorize;

use crate::{
    Result,
    github::{self, GitHub}
};

/// A YAML catalog stored as one file in the config directory and refreshed from a source
pub(crate) struct CatalogFile
{
    /// File name in the config directory and in the source
    pub file_name: &'static str,
    /// Command that refreshes the catalog, named in the freshness hint
    pub command:   &'static str,
    /// Parses and validates catalog content, returning a one-line summary
    pub validate:  fn(&str) -> Result<String>
}

impl CatalogFile
{
    /// Reads the catalog from a GitHub URL, a catalog file, or a directory containing one
    ///
    /// # Errors
    ///
    /// Returns an error if the URL is not a GitHub URL, the download fails, or the file cannot be read
    pub fn fetch(&self, github: &GitHub, source: &str) -> Result<String>
    {
        if github::is_url(source) == true
        {
            let parsed = github::parse_github_url(source)
                .ok_or_else(|| anyhow::anyhow!("Invalid GitHub URL format. Expected: https://github.com/owner/repo/tree/branch/path"))?;
            return github.download_text(&github.raw_file_url(&parsed, self.file_name)).map_err(|e| anyhow::anyhow!("Failed to download {}: {}", self.file_name, e));
        }

        let source_path = Path::new(source);
        let path = if source_path.is_file() == true
        {
            source_path.to_path_buf()
        }
        else
        {
            source_path.join(self.file_name)
        };
        fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("Cannot read {}: {}", path.display(), e))
    }

    /// Validates the catalog from `source` and writes it into `config_dir`
    ///
    /// # Errors
    ///
    /// Returns an error if the source cannot be fetched, is invalid, or cannot be written
    pub fn install(&self, github: &GitHub, config_dir: &Path, source: &str) -> Result<()>
    {
        println!("{} Fetching {} from {}", "→".blue(), self.file_name.yellow(), source.yellow());
        let content = self.fetch(github, source)?;
        (self.validate)(&content)?;
        fs::create_dir_all(config_dir).and_then(|()| fs::write(config_dir.join(self.file_name), content))?;
        Ok(())
    }

    /// Checks that the installed catalog is valid and matches its source
    ///
    /// # Errors
    ///
    /// Returns an error naming the first issue found
    pub fn verify(&self, github: &GitHub, config_dir: &Path, source: &str) -> Result<()>
    {
        match self.check(github, config_dir, source)
        {
            | Ok(()) =>
            {
                println!("\n{} All checks passed", "✓".green());
                Ok(())
            }
            | Err(issue) =>
            {
                println!("  {} {}", "✗".red(), issue);
                Err(anyhow::anyhow!("Verification failed: {}", issue))
            }
        }
    }

    /// Runs the verification steps, stopping at the first issue
    fn check(&self, github: &GitHub, config_dir: &Path, source: &str) -> std::result::Result<(), String>
    {
        println!("{} {} YAML", "→".blue(), self.file_name);
        let local = fs::read_to_string(config_dir.join(self.file_name)).map_err(|e| format!("cannot read local {}: {}", self.file_name, e))?;
        let summary = (self.validate)(&local).map_err(|e| format!("local {} is invalid: {}", self.file_name, e))?;
        println!("  {} {}", "✓".green(), summary);

        println!("{} Source freshness", "→".blue());
        let remote = self.fetch(github, source).map_err(|e| format!("cannot fetch source {}: {}", self.file_name, e))?;
        (self.validate)(&remote).map_err(|e| format!("source {} is invalid: {}", self.file_name, e))?;
        require!(local == remote, Err(format!("local {} differs from source; run slopctl {} --update", self.file_name, self.command)));
        println!("  {} local catalog matches source", "✓".green());
        Ok(())
    }
}

#[cfg(test)] mod tests;

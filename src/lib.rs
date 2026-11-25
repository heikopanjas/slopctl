#![allow(clippy::bool_comparison)]
// All user-facing output goes through `ui::Ui`, so tests can capture it.
#![deny(clippy::print_stdout, clippy::print_stderr)]

//! slopctl - A manager for coding agent instruction files
//!
//! This library provides functionality to manage, organize, and maintain
//! initialization prompts and instruction files for AI coding assistants.

/// Early-return guard macro for precondition checks
///
/// Returns the given expression when the condition is false.
/// Works with any return type: `Result`, `Option`, or bare values.
///
/// # Examples
///
/// ```rust,ignore
/// require!(path.exists() == true, Err(anyhow::anyhow!("File not found")));
/// require!(count > 0, None);
/// require!(input.is_empty() == false, Ok(()));
/// ```
#[macro_export]
macro_rules! require {
    ($cond:expr, $ret:expr) => {
        if ($cond) == false
        {
            return $ret;
        }
    };
}

pub mod agent_defaults;
mod agent_overlay;
pub mod app;
mod bom;
pub mod cli;
mod config;
mod decision;
mod download_manager;
mod file_tracker;
mod git;
pub mod github;
mod http;
pub mod llm;
pub mod model_defaults;
mod template_engine;
mod template_layer;
mod template_manager;
#[cfg(test)] mod test_support;
pub mod ui;
mod utils;

pub use anyhow::Result;
pub use bom::BillOfMaterials;
pub use config::{BaselineSource, Config, ConfigScope, EffectiveConfig};
pub use download_manager::DownloadManager;
pub use file_tracker::{AGENT_ALL, FileMetadata, FileStatus, FileTracker, LANG_NONE, SLOPCTL_DIR, legacy_tracker_path};
pub use template_engine::{PartialSelectors, ResolvedContent, ResolvedFile, ResolvedFiles, TemplateContext, TemplateEngine, UpdateOptions};
pub use template_manager::{CatalogSource, MergeOptions, TemplateManager};
pub use utils::{collect_files_recursive, copy_dir_all, copy_file_with_mkdir, normalize_path, remove_file_and_cleanup_parents};

#[cfg(test)]
#[path = "lib/tests.rs"]
mod tests;

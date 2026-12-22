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

mod agent_defaults;
mod agent_overlay;
pub mod app;
mod bom;
mod cli;
mod config;
mod decision;
mod file_tracker;
mod git;
mod github;
mod http;
mod llm;
mod model_defaults;
mod parts;
mod placement;
mod starter;
mod template_engine;
mod template_layer;
mod template_manager;
#[cfg(test)] mod test_support;
mod ui;
mod utils;

pub use anyhow::Result;
pub(crate) use config::{Config, EffectiveConfig};
pub(crate) use template_engine::UpdateOptions;
pub(crate) use template_manager::{CatalogSource, MergeOptions, PartialHandling, TemplateManager};

#[cfg(test)]
#[path = "lib/tests.rs"]
mod tests;

//! Skill placement: every skill copy a workspace needs, as a pure function of the catalog and the installed set
//!
//! `docs/SPEC.md` section 10.2. Top-level and language skills go to the shared directory set,
//! agent skills to their agent's `skill_dir`, and a skill with an explicit target to that path.
//! Commands reconcile the tracked copies against the result instead of deciding by flags,
//! owners or location.

use std::path::{Path, PathBuf};

use crate::{
    agent_defaults::{self, AgentCatalog},
    bom::{self, SkillDefinition, TemplateConfig},
    file_tracker::Provenance
};

/// One skill copy the workspace needs
#[derive(Debug, Clone)]
pub(crate) struct PlacedSkill
{
    /// The catalog entry the copy comes from
    pub skill:  SkillDefinition,
    /// Base directory; the copy lives in `<dir>/<skill name>/`
    pub dir:    PathBuf,
    /// Who needs the copy: requiring languages, the requiring agent, and the installed agents
    /// that read `dir`. Informational; recorded on the copies, never used to decide deletion.
    pub owners: Provenance
}

/// The languages and agents placement covers
pub(crate) struct Installed<'a>
{
    /// Installed languages; one the catalog no longer has contributes nothing
    pub languages: &'a [String],
    /// Installed agents
    pub agents:    &'a [String]
}

/// Computes every skill copy the workspace needs for `installed`
///
/// The shared directory set of a skill is `.agents/skills/` when no agent is installed or an
/// installed cross-client reader uses the shared copy, plus the `skill_dir` of every installed
/// native-only agent. An agent whose own skill list has a skill of the same name overrides it
/// (SPEC-27): it gets its variant and stops counting as a reader of the shared copy. Entries with
/// the same skill and directory are merged, unioning their owners.
pub(crate) fn placement(config: &TemplateConfig, catalog: &AgentCatalog, installed: &Installed, workspace: &Path) -> Vec<PlacedSkill>
{
    let shared = SharedDirs {
        config,
        catalog,
        agents: installed.agents,
        cross_client: agent_defaults::resolve_placeholder_path(agent_defaults::CROSS_CLIENT_SKILL_DIR, workspace),
        workspace
    };
    let mut placed: Vec<PlacedSkill> = Vec::new();

    for skill in &config.skills
    {
        shared.place(skill, &[], &mut placed);
    }
    for lang in installed.languages
    {
        for skill in bom::resolve_language_skills(lang, config).unwrap_or_default()
        {
            shared.place(&skill, std::slice::from_ref(lang), &mut placed);
        }
    }
    for agent in installed.agents
    {
        let own_dir = agent_defaults::get_skill_dir_from_catalog(catalog, agent).map(|raw| agent_defaults::resolve_placeholder_path(raw, workspace));
        for skill in config.agents.get(agent).into_iter().flat_map(|agent_config| &agent_config.skills)
        {
            let dir = explicit_target(skill, workspace).or_else(|| own_dir.clone());
            let owners = Provenance { lang: Vec::new(), agent: vec![agent.clone()], category: "skill".to_string(), origin: None };
            push_merged(&mut placed, skill, dir, owners);
        }
    }
    placed
}

/// The directory an explicit skill target names; `None` for placement (no target or bare `$workspace`)
fn explicit_target(skill: &SkillDefinition, workspace: &Path) -> Option<PathBuf>
{
    skill.target.as_deref().filter(|target| *target != agent_defaults::PLACEHOLDER_WORKSPACE).map(|target| agent_defaults::resolve_placeholder_path(target, workspace))
}

/// Adds a copy, or unions its owners into an existing copy of the same skill in the same directory
///
/// A copy without a directory (an agent the agent catalog does not know) is dropped. Copies with a
/// different source for the same directory stay separate, so the install preflight reports the clash.
fn push_merged(placed: &mut Vec<PlacedSkill>, skill: &SkillDefinition, dir: Option<PathBuf>, owners: Provenance)
{
    let Some(dir) = dir
    else
    {
        return;
    };
    match placed.iter_mut().find(|existing| existing.dir == dir && existing.skill.source == skill.source)
    {
        | Some(existing) =>
        {
            for (mine, theirs) in [(&mut existing.owners.lang, owners.lang), (&mut existing.owners.agent, owners.agent)]
            {
                for owner in theirs
                {
                    if mine.contains(&owner) == false
                    {
                        mine.push(owner);
                    }
                }
            }
        }
        | None => placed.push(PlacedSkill { skill: skill.clone(), dir, owners })
    }
}

/// Computes the shared directory set and its readers for one installed set
struct SharedDirs<'a>
{
    config:       &'a TemplateConfig,
    catalog:      &'a AgentCatalog,
    agents:       &'a [String],
    cross_client: PathBuf,
    workspace:    &'a Path
}

impl SharedDirs<'_>
{
    /// Places a top-level or language skill (requiring languages in `langs`) into its directories
    fn place(&self, skill: &SkillDefinition, langs: &[String], placed: &mut Vec<PlacedSkill>)
    {
        let name = skill.derive_name();
        let dirs = match explicit_target(skill, self.workspace)
        {
            | Some(dir) => vec![dir],
            | None => self.dirs_for(name)
        };
        for dir in dirs
        {
            let owners = Provenance { lang: langs.to_vec(), agent: self.readers(&dir, name), category: "skill".to_string(), origin: None };
            push_merged(placed, skill, Some(dir), owners);
        }
    }

    /// True when `agent` ships its own variant of the skill `name` (SPEC-27)
    fn overrides(&self, agent: &str, name: &str) -> bool
    {
        self.config.agents.get(agent).is_some_and(|agent_config| agent_config.skills.iter().any(|skill| skill.derive_name() == name))
    }

    /// The installed agents that use the shared copy of `name`, i.e. do not override it
    fn users<'s>(&'s self, name: &'s str) -> impl Iterator<Item = &'s String> + 's
    {
        self.agents.iter().filter(move |agent| self.overrides(agent, name) == false)
    }

    /// The shared directory set for the skill `name`
    fn dirs_for(&self, name: &str) -> Vec<PathBuf>
    {
        let mut dirs = Vec::new();
        if self.agents.is_empty() == true || self.users(name).any(|agent| agent_defaults::reads_cross_client_skills_from_catalog(self.catalog, agent) == true) == true
        {
            dirs.push(self.cross_client.clone());
        }
        for dir in self
            .users(name)
            .filter(|agent| agent_defaults::reads_cross_client_skills_from_catalog(self.catalog, agent) == false)
            .filter_map(|agent| agent_defaults::get_skill_dir_from_catalog(self.catalog, agent))
            .map(|raw| agent_defaults::resolve_placeholder_path(raw, self.workspace))
        {
            if dirs.contains(&dir) == false
            {
                dirs.push(dir);
            }
        }
        dirs
    }

    /// The installed agents that read the shared copy of `name` in `dir`
    fn readers(&self, dir: &Path, name: &str) -> Vec<String>
    {
        self.users(name)
            .filter(|agent| {
                (dir == self.cross_client && agent_defaults::reads_cross_client_skills_from_catalog(self.catalog, agent) == true) ||
                    agent_defaults::get_skill_dir_from_catalog(self.catalog, agent)
                        .is_some_and(|raw| agent_defaults::resolve_placeholder_path(raw, self.workspace) == dir)
            })
            .cloned()
            .collect()
    }
}

#[cfg(test)] mod tests;

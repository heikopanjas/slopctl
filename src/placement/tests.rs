use super::*;

/// `native` reads only its own skill dir, `cross` reads `.agents/skills`, `shared` uses `.agents/skills` as its own dir
const AGENTS: &str = "version: 2\nagents:\n  - name: native\n    markers: [.native]\n    skill_dir: '$workspace/.native/skills'\n    reads_cross_client_skills: \
                      false\n  - name: cross\n    markers: [.cross]\n    skill_dir: '$workspace/.cross/skills'\n    reads_cross_client_skills: true\n  - name: \
                      shared\n    markers: [.shared]\n    skill_dir: '$workspace/.agents/skills'\n    reads_cross_client_skills: true\n  - name: twin\n    markers: \
                      [.twin]\n    skill_dir: '$workspace/.native/skills'\n    reads_cross_client_skills: false\n";

const CATALOG: &str = "version: 5\nagents:\n  native:\n    skills:\n      - source: skills/native-only\n  cross:\n    skills:\n      - source: agents/cross/top\n  \
                       shared: {}\n  ghost:\n    skills:\n      - source: skills/ghost-skill\nlanguages:\n  Rust++:\n    skills:\n      - source: skills/rpp\n      \
                       - source: skills/top\n  CppScript:\n    skills:\n      - source: skills/rpp\n      - source: skills/pinned\n        target: \
                       '$workspace/.pinned'\nskills:\n  - source: skills/top\n";

/// One placed copy: directory relative to the workspace, skill name, lang owners, agent owners
type Placed = (String, String, Vec<String>, Vec<String>);

/// The placement of the test catalog, sorted
fn place(languages: &[&str], agents: &[&str]) -> anyhow::Result<Vec<Placed>>
{
    let config: TemplateConfig = serde_yaml::from_str(CATALOG)?;
    let catalog = agent_defaults::parse_agent_catalog(AGENTS)?;
    let workspace = Path::new("/ws");
    let languages: Vec<String> = languages.iter().map(|name| name.to_string()).collect();
    let agents: Vec<String> = agents.iter().map(|name| name.to_string()).collect();
    let mut placed: Vec<Placed> = placement(&config, &catalog, &Installed { languages: &languages, agents: &agents }, workspace)
        .into_iter()
        .map(|placed| {
            let dir = placed.dir.strip_prefix(workspace).unwrap_or(&placed.dir).to_string_lossy().into_owned();
            (dir, placed.skill.derive_name().to_string(), placed.owners.lang, placed.owners.agent)
        })
        .collect();
    placed.sort();
    Ok(placed)
}

fn entry(dir: &str, name: &str, lang: &[&str], agent: &[&str]) -> Placed
{
    (dir.to_string(), name.to_string(), lang.iter().map(|s| s.to_string()).collect(), agent.iter().map(|s| s.to_string()).collect())
}

#[test]
fn test_placement_without_agents_uses_the_shared_directory()
{
    assert_eq!(
        place(&["Rust++"], &[]).ok(),
        Some(vec![entry(".agents/skills", "rpp", &["Rust++"], &[]), entry(".agents/skills", "top", &["Rust++"], &[])]),
        "a language listing a top-level skill merges into one copy owned by the language"
    );
}

#[test]
fn test_placement_routes_shared_skills_to_cross_client_and_native_readers()
{
    let placed = place(&["Rust++"], &["native", "shared"]).unwrap_or_default();
    assert!(placed.contains(&entry(".agents/skills", "rpp", &["Rust++"], &["shared"])) == true, "{:?}", placed);
    assert!(placed.contains(&entry(".native/skills", "rpp", &["Rust++"], &["native"])) == true, "{:?}", placed);
    assert!(placed.contains(&entry(".native/skills", "native-only", &[], &["native"])) == true, "agent skills go to the agent's own dir: {:?}", placed);
    assert_eq!(placed.iter().filter(|(dir, ..)| dir == ".cross/skills").count(), 0, "an agent that is not installed gets nothing");
}

#[test]
fn test_placement_merges_languages_and_keeps_explicit_targets()
{
    let placed = place(&["Rust++", "CppScript"], &["native"]).unwrap_or_default();
    assert!(placed.contains(&entry(".native/skills", "rpp", &["Rust++", "CppScript"], &["native"])) == true, "two requirers share one copy: {:?}", placed);
    assert!(placed.contains(&entry(".pinned", "pinned", &["CppScript"], &[])) == true, "an explicit target is kept: {:?}", placed);
    assert_eq!(placed.iter().filter(|(dir, ..)| dir == ".agents/skills").count(), 0, "a native-only agent alone does not read .agents/skills");
}

#[test]
fn test_placement_lets_an_agent_override_a_shared_skill()
{
    // cross ships its own 'top' (SPEC-27): it gets the variant and stops reading the shared copy.
    let only_cross = place(&[], &["cross"]).unwrap_or_default();
    assert_eq!(only_cross, vec![entry(".cross/skills", "top", &[], &["cross"])], "no other reader needs the shared copy");

    let with_shared = place(&[], &["cross", "shared"]).unwrap_or_default();
    assert!(with_shared.contains(&entry(".agents/skills", "top", &[], &["shared"])) == true, "shared still reads it, cross does not: {:?}", with_shared);
    assert!(with_shared.contains(&entry(".cross/skills", "top", &[], &["cross"])) == true, "{:?}", with_shared);
}

#[test]
fn test_placement_skips_unknown_languages_and_agents_without_a_skill_dir()
{
    // ghost has skills in templates.yml but no agent-defaults entry, so no directory to place them in;
    // as an unknown agent it counts as a cross-client reader.
    let placed = place(&["Cobol"], &["ghost"]).unwrap_or_default();
    assert_eq!(placed, vec![entry(".agents/skills", "top", &[], &["ghost"])]);
}

#[test]
fn test_placement_puts_one_copy_into_a_directory_two_agents_share()
{
    assert_eq!(
        place(&[], &["native", "twin"]).ok(),
        Some(vec![entry(".native/skills", "native-only", &[], &["native"]), entry(".native/skills", "top", &[], &["native", "twin"])])
    );
}

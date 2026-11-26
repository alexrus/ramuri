//! Maps compose containers to registered repos.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use super::inspect::RawContainer;
use super::model::{
    classify, counts_as_running, group_tone, ComposeGroup, ContainerInfo, ContainerState,
};
use crate::ids::RepoId;

/// Deepest repo root that contains `dir`. Roots are canonical; `dir` is canonicalized here.
fn owning_repo(dir: &Path, repos: &[(RepoId, PathBuf)]) -> Option<RepoId> {
    let dir = std::fs::canonicalize(dir).ok()?;
    repos
        .iter()
        .filter(|(_, root)| dir.starts_with(root))
        .max_by_key(|(_, root)| root.components().count())
        .map(|(id, _)| *id)
}

/// Groups compose containers by (repo, project). One-off containers and containers whose
/// working dir matches no repo are dropped.
pub fn assign_groups(
    raw: &[RawContainer],
    repos: &[(RepoId, PathBuf)],
    saw_stop: &dyn Fn(&str) -> bool,
) -> BTreeMap<RepoId, Vec<ComposeGroup>> {
    let mut by_group: BTreeMap<(RepoId, &str), Vec<&RawContainer>> = BTreeMap::new();
    for c in raw.iter().filter(|c| !c.oneoff) {
        if let Some(repo) = owning_repo(&c.working_dir, repos) {
            by_group
                .entry((repo, c.key.project.as_str()))
                .or_default()
                .push(c);
        }
    }

    let mut out: BTreeMap<RepoId, Vec<ComposeGroup>> = BTreeMap::new();
    // BTreeMap order gives groups sorted by project within each repo.
    for ((repo_id, project), mut members) in by_group {
        members.sort_by(|a, b| (&a.key.service, a.key.number).cmp(&(&b.key.service, b.key.number)));
        let mut per_service: HashMap<&str, usize> = HashMap::new();
        for m in &members {
            *per_service.entry(m.key.service.as_str()).or_default() += 1;
        }
        let containers: Vec<ContainerInfo> = members
            .iter()
            .map(|m| {
                let display = if per_service[m.key.service.as_str()] > 1 {
                    format!("{}-{}", m.key.service, m.key.number)
                } else {
                    m.key.service.clone()
                };
                ContainerInfo {
                    key: m.key.clone(),
                    id: m.id.clone(),
                    name: m.name.clone(),
                    display,
                    state: classify(&m.state, saw_stop(&m.id)),
                    exit_code: (m.state.status == "exited").then_some(m.state.exit_code),
                    health: m.state.health.clone(),
                    image: m.image.clone(),
                    started_at: m.started_at,
                    finished_at: m.finished_at,
                    first_port: m.ports.first().map(|p| p.host_port),
                }
            })
            .collect();
        let states: Vec<ContainerState> = containers.iter().map(|c| c.state).collect();
        let first = members[0];
        out.entry(repo_id).or_default().push(ComposeGroup {
            repo_id,
            project: project.to_string(),
            working_dir: first.working_dir.clone(),
            config_files: first.config_files.clone(),
            config_files_missing: first.config_files.iter().find(|p| !p.is_file()).cloned(),
            running: states.iter().filter(|s| counts_as_running(**s)).count() as u32,
            tone: group_tone(states),
            containers,
        });
    }
    out
}

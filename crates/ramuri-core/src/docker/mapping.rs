//! Maps compose containers to registered repos.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use time::OffsetDateTime;

use super::discover::Discovered;
use super::inspect::RawContainer;
use super::model::{
    classify, counts_as_running, group_tone, ComposeGroup, ContainerInfo, ContainerState, GroupTone,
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

/// Inspect `Created` of a container; `None` when absent or unparsable.
fn created(c: &RawContainer) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(
        c.details["Created"].as_str()?,
        &time::format_description::well_known::Rfc3339,
    )
    .ok()
}

/// One container per (service, number), sorted by that key: a recreate
/// creates the replacement (same labels) before removing the old one, so a
/// list can hold both. The one that counts as running wins, then the newer by
/// `Created`; on a tie the first listed stays.
fn dedupe<'a>(
    members: Vec<&'a RawContainer>,
    saw_stop: &dyn Fn(&str) -> bool,
) -> Vec<&'a RawContainer> {
    let rank = |c: &RawContainer| {
        (
            counts_as_running(classify(&c.state, saw_stop(&c.id))),
            created(c),
        )
    };
    let mut best: BTreeMap<(&str, u32), &RawContainer> = BTreeMap::new();
    for m in members {
        match best.entry((m.key.service.as_str(), m.key.number)) {
            Entry::Vacant(e) => {
                e.insert(m);
            }
            Entry::Occupied(mut e) => {
                if rank(m) > rank(e.get()) {
                    e.insert(m);
                }
            }
        }
    }
    best.into_values().collect()
}

/// Groups compose containers by (repo, project). One-off containers and containers whose
/// working dir matches no repo are dropped; see [`dedupe`] for containers sharing a key.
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
    for ((repo_id, project), members) in by_group {
        let members = dedupe(members, saw_stop);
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
            declared_services: vec![],
            not_created: false,
            config_error: None,
        });
    }
    out
}

/// Compose's default project name for a folder: lowercase, only
/// `[a-z0-9_-]`, starting with `[a-z0-9]`; `default` when nothing is left.
fn default_project_name(folder: &str) -> String {
    let name: String = folder
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_' || *c == '-')
        .collect();
    let name = name.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
    if name.is_empty() {
        "default".to_string()
    } else {
        name.to_string()
    }
}

/// Adds a not-created group for every discovered project that no real group
/// covers (same project name, or sharing a compose file). A failed `config`
/// keeps its full trimmed stderr and is named after its folder. Sorted by
/// `(repo_id, project)`.
pub fn merge_discovered(real: Vec<ComposeGroup>, discovered: &[Discovered]) -> Vec<ComposeGroup> {
    let canon = |p: &PathBuf| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
    let mut out = real;
    let mut by_name: BTreeMap<(RepoId, String), &Discovered> = BTreeMap::new();
    for d in discovered {
        let name = match &d.result {
            Ok(c) => c.name.clone(),
            Err(_) => default_project_name(
                &d.dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ),
        };
        match by_name.entry((d.repo_id, name)) {
            Entry::Vacant(e) => {
                e.insert(d);
            }
            Entry::Occupied(mut e) => {
                if d.dir < e.get().dir {
                    e.insert(d);
                }
            }
        }
    }
    let covered: Vec<(RepoId, &str, Vec<PathBuf>)> = out
        .iter()
        .map(|g| {
            (
                g.repo_id,
                g.project.as_str(),
                g.config_files.iter().map(canon).collect(),
            )
        })
        .collect();
    let mut extra = Vec::new();
    for ((repo_id, project), d) in by_name {
        let dropped = covered.iter().any(|(rid, name, files)| {
            *rid == repo_id && (*name == project || d.files.iter().any(|f| files.contains(f)))
        });
        if dropped {
            continue;
        }
        let (declared_services, config_error) = match &d.result {
            Ok(c) => (c.services.clone(), None),
            Err(e) => (vec![], Some(e.trim().to_string())),
        };
        extra.push(ComposeGroup {
            repo_id,
            project,
            working_dir: d.dir.clone(),
            config_files: d.files.clone(),
            config_files_missing: None,
            containers: vec![],
            running: 0,
            tone: GroupTone::Grey,
            declared_services,
            not_created: true,
            config_error,
        });
    }
    out.extend(extra);
    out.sort_by(|a, b| (a.repo_id, &a.project).cmp(&(b.repo_id, &b.project)));
    out
}

#[cfg(test)]
mod tests {
    use super::default_project_name;

    #[test]
    fn default_project_name_like_compose() {
        assert_eq!(default_project_name("My App!"), "myapp");
        assert_eq!(default_project_name("Backend"), "backend");
        assert_eq!(default_project_name("_x-1"), "x-1");
        assert_eq!(default_project_name("--"), "default");
        assert_eq!(default_project_name(""), "default");
    }
}

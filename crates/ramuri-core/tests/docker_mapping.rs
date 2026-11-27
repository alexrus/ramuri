use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ramuri_core::docker::{
    assign_groups, merge_discovered, parse_inspect, ComposeConfig, ComposeGroup, ContainerState,
    Discovered, GroupTone, RawContainer,
};
use ramuri_core::ids::RepoId;

const FIXTURE: &str = include_str!("fixtures/docker/inspect.json");

/// Parses the fixture with `__ROOT__` replaced by `root`.
fn parse_at(root: &Path) -> Vec<RawContainer> {
    let json = FIXTURE.replace("__ROOT__", root.to_str().unwrap());
    parse_inspect(json.as_bytes()).unwrap()
}

fn canonical_tmp() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(tmp.path()).unwrap();
    (tmp, root)
}

fn no_stop(_: &str) -> bool {
    false
}

fn group<'a>(
    map: &'a BTreeMap<RepoId, Vec<ComposeGroup>>,
    id: u64,
    project: &str,
) -> &'a ComposeGroup {
    map[&RepoId(id)]
        .iter()
        .find(|g| g.project == project)
        .unwrap()
}

#[test]
fn parses_fixture() {
    let raw = parse_at(Path::new("/x"));
    assert_eq!(raw.len(), 5);
    assert_eq!(raw.iter().filter(|r| r.oneoff).count(), 1);
    let exited = raw.iter().find(|r| r.key.service == "migrate").unwrap();
    assert_eq!(exited.state.exit_code, 1);
    assert_eq!(exited.state.status, "exited");
    assert_eq!(exited.name, "shop-api-migrate-1");
    assert_eq!(exited.config_files.len(), 2);
    assert!(exited.started_at.is_some());
    assert!(exited.finished_at.is_some());

    let api = raw
        .iter()
        .find(|r| r.key.service == "api" && !r.oneoff)
        .unwrap();
    assert_eq!(api.state.health.as_deref(), Some("healthy"));
    assert_eq!(api.image, "shop/api:dev");
    assert_eq!(api.ports.len(), 1);
    assert_eq!(api.ports[0].container, "8080/tcp");
    assert_eq!(api.ports[0].host_port, 8080);
    // Docker's zero time means "never".
    assert!(api.finished_at.is_none());
    assert_eq!(
        api.details["Config"]["Healthcheck"]["Test"][1],
        "curl -f /health"
    );
}

#[test]
fn skips_objects_without_compose_labels() {
    let json =
        br#"[{"Id":"abc","Name":"/plain","Config":{"Labels":{}},"State":{"Status":"running"}}]"#;
    assert!(parse_inspect(json).unwrap().is_empty());
}

#[test]
fn tolerates_missing_optional_fields() {
    let json = br#"[{"Id":"abc","Name":"/x","Config":{"Labels":{
        "com.docker.compose.project":"p","com.docker.compose.service":"s",
        "com.docker.compose.project.working_dir":"/w"}}}]"#;
    let raw = parse_inspect(json).unwrap();
    assert_eq!(raw.len(), 1);
    assert_eq!(raw[0].key.number, 1);
    assert!(raw[0].ports.is_empty());
    assert!(raw[0].config_files.is_empty());
    assert!(raw[0].started_at.is_none());
}

#[test]
fn invalid_json_is_an_error() {
    assert!(parse_inspect(b"not json").is_err());
}

#[test]
fn oneoff_skipped() {
    let (_t, root) = canonical_tmp();
    let map = assign_groups(&parse_at(&root), &[(RepoId(1), root.clone())], &no_stop);
    let g = group(&map, 1, "shop-api");
    // api + migrate; the one-off `api` run is dropped.
    assert_eq!(g.containers.len(), 2);
    assert_eq!(
        g.containers
            .iter()
            .filter(|c| c.key.service == "api")
            .count(),
        1
    );
}

#[test]
fn subfolder_maps_to_repo() {
    let (_t, root) = canonical_tmp();
    std::fs::create_dir(root.join("local_docker")).unwrap();
    let map = assign_groups(&parse_at(&root), &[(RepoId(1), root.clone())], &no_stop);
    let g = group(&map, 1, "jobs");
    assert_eq!(g.working_dir, root.join("local_docker"));
    assert_eq!(g.config_files, vec![root.join("local_docker/compose.yml")]);
}

#[test]
fn deepest_root_wins() {
    let (_t, root) = canonical_tmp();
    let inner = root.join("b");
    std::fs::create_dir_all(inner.join("local_docker")).unwrap();
    let repos = [(RepoId(1), root.clone()), (RepoId(2), inner.clone())];
    let map = assign_groups(&parse_at(&inner), &repos, &no_stop);
    assert!(!map.contains_key(&RepoId(1)));
    assert_eq!(map[&RepoId(2)].len(), 2);
}

#[test]
fn unknown_or_missing_dir_ignored() {
    let (_t, root) = canonical_tmp();
    let (_t2, other) = canonical_tmp();
    // Outside every root.
    let map = assign_groups(&parse_at(&other), &[(RepoId(1), root.clone())], &no_stop);
    assert!(map.is_empty());
    // Inside the root but deleted.
    let gone = root.join("gone");
    let map = assign_groups(&parse_at(&gone), &[(RepoId(1), root.clone())], &no_stop);
    assert!(map.is_empty());
}

#[test]
fn replicas_get_suffix() {
    let (_t, root) = canonical_tmp();
    std::fs::create_dir(root.join("local_docker")).unwrap();
    let map = assign_groups(&parse_at(&root), &[(RepoId(1), root.clone())], &no_stop);
    let jobs = group(&map, 1, "jobs");
    let names: Vec<_> = jobs.containers.iter().map(|c| c.display.as_str()).collect();
    assert_eq!(names, ["worker-1", "worker-2"]);
    let shop = group(&map, 1, "shop-api");
    let names: Vec<_> = shop.containers.iter().map(|c| c.display.as_str()).collect();
    assert_eq!(names, ["api", "migrate"]);
    assert_eq!(shop.containers[0].first_port, Some(8080));
    assert_eq!(shop.containers[0].id, "a1".repeat(32));
}

#[test]
fn running_and_tone() {
    let (_t, root) = canonical_tmp();
    let map = assign_groups(&parse_at(&root), &[(RepoId(1), root.clone())], &no_stop);
    let g = group(&map, 1, "shop-api");
    assert_eq!(g.running, 1);
    assert_eq!(g.tone, GroupTone::Red);
    let migrate = g
        .containers
        .iter()
        .find(|c| c.key.service == "migrate")
        .unwrap();
    assert_eq!(migrate.state, ContainerState::Error);
    assert_eq!(migrate.exit_code, Some(1));
}

#[test]
fn saw_stop_downgrades_error() {
    let (_t, root) = canonical_tmp();
    let stopped = "b2".repeat(32);
    let saw = |id: &str| id == stopped;
    let map = assign_groups(&parse_at(&root), &[(RepoId(1), root.clone())], &saw);
    assert_eq!(group(&map, 1, "shop-api").tone, GroupTone::Green);
}

#[test]
fn missing_config_file_reported() {
    let (_t, root) = canonical_tmp();
    std::fs::write(root.join("docker-compose.yml"), "").unwrap();
    let map = assign_groups(&parse_at(&root), &[(RepoId(1), root.clone())], &no_stop);
    assert_eq!(
        group(&map, 1, "shop-api").config_files_missing,
        Some(root.join("docker-compose.override.yml"))
    );
    std::fs::write(root.join("docker-compose.override.yml"), "").unwrap();
    let map = assign_groups(&parse_at(&root), &[(RepoId(1), root.clone())], &no_stop);
    assert_eq!(group(&map, 1, "shop-api").config_files_missing, None);
}

#[cfg(unix)]
#[test]
fn symlinked_root_matches() {
    let (_t, root) = canonical_tmp();
    let real = root.join("real");
    std::fs::create_dir_all(real.join("local_docker")).unwrap();
    let link = root.join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let map = assign_groups(&parse_at(&link), &[(RepoId(1), real.clone())], &no_stop);
    assert_eq!(map[&RepoId(1)].len(), 2);
}

/// The fixture's api container cloned under `id`, with `status` and `created`.
fn api_copy(raw: &[RawContainer], id: &str, status: &str, created: &str) -> RawContainer {
    let mut c = raw
        .iter()
        .find(|r| r.key.service == "api" && !r.oneoff)
        .unwrap()
        .clone();
    c.id = id.to_string();
    c.state.status = status.to_string();
    c.state.health = None;
    c.details["Created"] = created.into();
    c
}

fn api_rows(map: &BTreeMap<RepoId, Vec<ComposeGroup>>) -> Vec<(&str, &str)> {
    group(map, 1, "shop-api")
        .containers
        .iter()
        .filter(|c| c.key.service == "api")
        .map(|c| (c.id.as_str(), c.display.as_str()))
        .collect()
}

#[test]
fn recreate_keeps_one_container_per_key_preferring_running() {
    let (_t, root) = canonical_tmp();
    let mut raw = parse_at(&root);
    let old = "a1".repeat(32);
    // compose creates the replacement (same labels) before removing the old one.
    raw.push(api_copy(&raw, "new", "created", "2026-11-25T10:00:00Z"));
    let map = assign_groups(&raw, &[(RepoId(1), root.clone())], &no_stop);
    assert_eq!(api_rows(&map), [(old.as_str(), "api")]);
    let g = group(&map, 1, "shop-api");
    assert_eq!(g.containers.len(), 2);
    assert_eq!(g.running, 1);
}

#[test]
fn recreate_prefers_newest_when_both_or_neither_run() {
    let (_t, root) = canonical_tmp();
    let base = parse_at(&root);
    let repos = [(RepoId(1), root.clone())];
    // Neither runs: the newer one wins, whatever the input order.
    let older = api_copy(&base, "older", "exited", "2026-11-25T09:00:00Z");
    let newer = api_copy(&base, "newer", "created", "2026-11-25T10:00:00Z");
    for pair in [
        [older.clone(), newer.clone()],
        [newer.clone(), older.clone()],
    ] {
        let raw: Vec<RawContainer> = base
            .iter()
            .filter(|r| r.key.service != "api")
            .cloned()
            .chain(pair)
            .collect();
        let map = assign_groups(&raw, &repos, &no_stop);
        assert_eq!(api_rows(&map), [("newer", "api")]);
        assert_eq!(group(&map, 1, "shop-api").running, 0);
    }
    // Both run: the newer one wins.
    let older = api_copy(&base, "older", "running", "2026-11-25T09:00:00Z");
    let newer = api_copy(&base, "newer", "running", "2026-11-25T10:00:00Z");
    let raw: Vec<RawContainer> = base
        .iter()
        .filter(|r| r.key.service != "api")
        .cloned()
        .chain([newer, older])
        .collect();
    let map = assign_groups(&raw, &repos, &no_stop);
    assert_eq!(api_rows(&map), [("newer", "api")]);
    assert_eq!(group(&map, 1, "shop-api").running, 1);
}

fn disc(repo: u64, dir: &str, name: &str, services: &[&str]) -> Discovered {
    Discovered {
        repo_id: RepoId(repo),
        dir: PathBuf::from(dir),
        files: vec![PathBuf::from(dir).join("compose.yml")],
        result: Ok(ComposeConfig {
            name: name.into(),
            services: services.iter().map(|s| s.to_string()).collect(),
        }),
    }
}

fn real(repo: u64, project: &str, files: &[&str]) -> ComposeGroup {
    ComposeGroup {
        repo_id: RepoId(repo),
        project: project.into(),
        working_dir: "/w".into(),
        config_files: files.iter().map(PathBuf::from).collect(),
        config_files_missing: None,
        containers: vec![],
        running: 0,
        tone: GroupTone::Green,
        declared_services: vec![],
        not_created: false,
        config_error: None,
    }
}

#[test]
fn merge_adds_not_created_group() {
    let out = merge_discovered(vec![], &[disc(1, "/r/shop", "shop", &["api", "db"])]);
    assert_eq!(out.len(), 1);
    let g = &out[0];
    assert_eq!(g.repo_id, RepoId(1));
    assert_eq!(g.project, "shop");
    assert_eq!(g.working_dir, PathBuf::from("/r/shop"));
    assert_eq!(g.config_files, vec![PathBuf::from("/r/shop/compose.yml")]);
    assert_eq!(g.declared_services, vec!["api", "db"]);
    assert!(g.not_created);
    assert_eq!(g.config_error, None);
    assert_eq!(g.config_files_missing, None);
    assert!(g.containers.is_empty());
    assert_eq!(g.running, 0);
    assert_eq!(g.tone, GroupTone::Grey);
}

#[test]
fn merge_drops_on_same_name() {
    let out = merge_discovered(
        vec![real(1, "shop", &["/elsewhere/c.yml"])],
        &[disc(1, "/r/shop", "shop", &["api"])],
    );
    assert_eq!(out.len(), 1);
    assert!(!out[0].not_created);
    // Same name in another repo is kept.
    let out = merge_discovered(
        vec![real(2, "shop", &[])],
        &[disc(1, "/r/shop", "shop", &["api"])],
    );
    assert_eq!(out.len(), 2);
}

#[test]
fn merge_drops_on_shared_config_file() {
    let (_tmp, root) = canonical_tmp();
    let dir = root.join("app");
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("compose.yml");
    std::fs::write(&file, "services: {}").unwrap();
    // Real side reaches the file through a non-canonical path.
    let raw = dir.join("..").join("app").join("compose.yml");
    let d = Discovered {
        repo_id: RepoId(1),
        dir: dir.clone(),
        files: vec![file],
        result: Ok(ComposeConfig {
            name: "other".into(),
            services: vec![],
        }),
    };
    let out = merge_discovered(vec![real(1, "shop", &[raw.to_str().unwrap()])], &[d]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].project, "shop");
}

#[test]
fn merge_same_name_keeps_first_folder() {
    let out = merge_discovered(
        vec![],
        &[
            disc(1, "/r/b", "shop", &["b"]),
            disc(1, "/r/a", "shop", &["a"]),
        ],
    );
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].working_dir, PathBuf::from("/r/a"));
    assert_eq!(out[0].declared_services, vec!["a"]);
}

#[test]
fn merge_error_uses_folder_name() {
    let mut d = disc(1, "/r/infra", "x", &[]);
    d.result = Err("yaml: line 3: bad\nmore\n".into());
    let out = merge_discovered(vec![], &[d]);
    assert_eq!(out[0].project, "infra");
    // The full stderr, trimmed: the panel shows all of it.
    assert_eq!(
        out[0].config_error.as_deref(),
        Some("yaml: line 3: bad\nmore")
    );
    assert!(out[0].declared_services.is_empty());
    assert!(out[0].not_created);
}

#[test]
fn merge_error_keeps_warning_lines() {
    let mut d = disc(1, "/r/infra", "x", &[]);
    let stderr = "WARN[0000] /r/infra/compose.yaml: the attribute `version` is obsolete\n\
                  services.api.image must be a string\n";
    d.result = Err(stderr.into());
    let out = merge_discovered(vec![], &[d]);
    assert_eq!(
        out[0].config_error.as_deref(),
        Some(stderr.trim_end()),
        "{:?}",
        out[0].config_error
    );
}

#[test]
fn merge_error_normalizes_folder_name() {
    let mut a = disc(1, "/r/My App!", "x", &[]);
    a.result = Err("bad".into());
    let mut b = disc(1, "/r/Backend", "x", &[]);
    b.result = Err("bad".into());
    let mut c = disc(1, "/r/__", "x", &[]);
    c.result = Err("bad".into());
    let out = merge_discovered(vec![], &[a, b, c]);
    let names: Vec<&str> = out.iter().map(|g| g.project.as_str()).collect();
    assert_eq!(names, ["backend", "default", "myapp"]);
}

#[test]
fn merge_keeps_order() {
    let out = merge_discovered(
        vec![real(1, "b", &[])],
        &[disc(1, "/r/c", "c", &[]), disc(1, "/r/a", "a", &[])],
    );
    let names: Vec<&str> = out.iter().map(|g| g.project.as_str()).collect();
    assert_eq!(names, ["a", "b", "c"]);
}

mod support;

use std::os::unix::fs::PermissionsExt;

use branchkite_core::env::resolve_login_env;
use support::TestRepo;

#[test]
fn login_env_finds_git() {
    let env = resolve_login_env().unwrap();
    let meta = std::fs::metadata(&env.git).expect("git path exists");
    assert!(meta.is_file(), "git is not a file: {}", env.git.display());
    assert!(meta.permissions().mode() & 0o111 != 0, "git not executable");
}

#[test]
fn login_env_path_contains_usr_bin() {
    let env = resolve_login_env().unwrap();
    assert!(
        std::env::split_paths(&env.path).any(|p| p == std::path::Path::new("/usr/bin")),
        "PATH lacks /usr/bin: {:?}",
        env.path
    );
}

#[test]
fn git_read_sets_no_optional_locks() {
    let repo = TestRepo::new();
    let env = resolve_login_env().unwrap();
    let mut cmd = env.git_read(repo.path());
    cmd.args(["config", "--get", "core.x"]);

    let args: Vec<_> = cmd.get_args().collect();
    assert_eq!(
        args.first().map(|a| a.to_str().unwrap()),
        Some("--no-optional-locks")
    );

    // Missing key: git config exits 1 (not 128/129, which would mean a bad invocation).
    let status = cmd.status().expect("git spawns");
    assert_eq!(status.code(), Some(1));
}

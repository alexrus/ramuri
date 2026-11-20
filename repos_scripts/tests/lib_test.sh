#!/bin/bash
# Tests for repos_scripts/lib.sh and generate.sh. Run: bash repos_scripts/tests/lib_test.sh
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
SCRIPTS="$(cd "$HERE/.." && pwd)"
TMP="$(mktemp -d)"
FAILS=0
trap 'chmod -R u+w "$TMP" 2>/dev/null; rm -rf "$TMP"' EXIT

# Isolate from the caller's environment.
unset REPOS_DIR

eq() { [ "$1" = "$2" ] || { echo "expected '$2' got '$1' ($3)"; exit 1; }; }
contains() { case "$1" in *"$2"*) ;; *) echo "output lacks '$2' ($3): $1"; exit 1 ;; esac; }

run_test() {
  local name=$1 out rc
  out=$( set -e; "$name" 2>&1 )
  rc=$?
  if [ "$rc" -eq 0 ]; then
    echo "PASS $name"
  else
    echo "FAIL $name"
    echo "$out" | sed 's/^/    /'
    FAILS=$((FAILS + 1))
  fi
}

# Builds a fixture project: $1/repos_scripts with generate.sh, lib.sh, three scripts.
make_fixture() {
  local fix=$1 d="$1/repos_scripts" n
  mkdir -p "$d"
  cp "$SCRIPTS/generate.sh" "$SCRIPTS/lib.sh" "$d/"
  for n in 01-ok 03-ok; do
    printf '#!/usr/bin/env bash\nset -euo pipefail\n. "$(dirname "$0")/lib.sh"\nbk_start %s "ok scenario"\nbk_done\n' "$n" > "$d/$n.sh"
  done
  printf '#!/usr/bin/env bash\necho boom\nexit 1\n' > "$d/02-fail.sh"
  printf '01-ok\n02-fail\n03-ok\n' > "$d/SCENARIOS.md"
}

test_init_creates_repo_on_main() {
  export REPOS_DIR="$TMP/init/repos"; . "$SCRIPTS/lib.sh"
  bk_init t1
  eq "$(pwd -P)" "$(cd "$REPOS_DIR/t1" && pwd -P)" cwd
  eq "$(git symbolic-ref --short HEAD)" main branch
  [ -n "$(git config user.email)" ] || { echo "no user.email"; exit 1; }
}

test_start_readme_committed_clean() {
  export REPOS_DIR="$TMP/start/repos"; . "$SCRIPTS/lib.sh"
  bk_start t2 "scenario text"
  eq "$(git status --porcelain)" "" status
  eq "$(git log --oneline | wc -l | tr -d ' ')" 1 commits
  contains "$(cat README.md)" "# t2" title
  contains "$(cat README.md)" "**Scenario:** scenario text" scenario
}

test_clock_is_monotonic_and_deterministic() {
  export REPOS_DIR="$TMP/clock/repos"; . "$SCRIPTS/lib.sh"
  bk_start t3 s
  bk_write f.txt x; bk_commit second
  local newest older
  newest=$(git log -1 --format=%at); older=$(git log -1 --format=%at HEAD~1)
  [ "$newest" -gt "$older" ] || { echo "dates not increasing: $older $newest"; exit 1; }
  local h1 h2
  h1=$( export REPOS_DIR="$TMP/det1/repos"; . "$SCRIPTS/lib.sh"; bk_start t3 s >/dev/null; git rev-parse HEAD )
  h2=$( export REPOS_DIR="$TMP/det2/repos"; . "$SCRIPTS/lib.sh"; bk_start t3 s >/dev/null; git rev-parse HEAD )
  eq "$h1" "$h2" "same sha in two dirs"
}

test_remote_advance_makes_behind() {
  export REPOS_DIR="$TMP/remote/repos"; . "$SCRIPTS/lib.sh"
  bk_start t4 s
  bk_remote_add origin
  git push -q -u origin main
  bk_remote_advance origin main m
  git fetch -q origin
  eq "$(bk_ahead_behind main)" "0 1" "ahead behind"
  [ -d "$(bk_remote_path origin)" ] || { echo "no bare remote"; exit 1; }
}

test_conflict_branches_conflict() {
  export REPOS_DIR="$TMP/conflict/repos"; . "$SCRIPTS/lib.sh"
  bk_start t5 s
  bk_conflict_branches a b
  eq "$(git symbolic-ref --short HEAD)" main "branch restored"
  git merge -q --no-edit a
  if git merge --no-edit b >/dev/null 2>&1; then echo "merge b should conflict"; exit 1; fi
  eq "$(git diff --name-only --diff-filter=U)" conflict.txt unmerged
}

test_assert_fails_on_mismatch() {
  export REPOS_DIR="$TMP/assert/repos"; . "$SCRIPTS/lib.sh"
  bk_init t6
  local err rc
  rc=0; err=$( ( bk_assert label 1 2 ) 2>&1 ) || rc=$?
  eq "$rc" 1 "exit code"
  contains "$err" FAIL stderr
}

test_hostile_global_config_ignored() {
  local home="$TMP/hostile-home"; mkdir -p "$home"
  printf '[commit]\n\tgpgsign = true\n[init]\n\tdefaultBranch = trunk\n[user]\n\tname = Evil\n\temail = evil@example.com\n' > "$home/.gitconfig"
  export HOME="$home" REPOS_DIR="$TMP/hostile/repos"; . "$SCRIPTS/lib.sh"
  bk_start t7 s
  eq "$(git symbolic-ref --short HEAD)" main branch
  eq "$(git log -1 --format=%an)" "$(git config user.name)" author
  [ "$(git log -1 --format=%an)" != Evil ] || { echo "author leaked"; exit 1; }
}

test_repos_dir_with_spaces() {
  export REPOS_DIR="$TMP/with space/repos"; . "$SCRIPTS/lib.sh"
  bk_start t8 s
  bk_remote_add origin
  git push -q -u origin main
  [ -d "$TMP/with space/repos/remotes/t8.git" ] || { echo "remote missing"; exit 1; }
}

test_generate_runs_scripts_and_reports_failures() {
  local fix="$TMP/gen1"; make_fixture "$fix"
  local out rc
  rc=0; out=$( cd / && /bin/bash "$fix/repos_scripts/generate.sh" 2>&1 ) || rc=$?
  [ "$rc" -ne 0 ] || { echo "expected non-zero exit"; exit 1; }
  contains "$out" "02-fail" "failure named"
  [ -d "$fix/repos/01-ok" ] && [ -d "$fix/repos/03-ok" ] || { echo "01-ok/03-ok missing"; exit 1; }
}

test_generate_prefix_filter_and_no_match() {
  local fix="$TMP/gen2"; make_fixture "$fix"
  ( cd / && /bin/bash "$fix/repos_scripts/generate.sh" 03 >/dev/null 2>&1 )
  [ -d "$fix/repos/03-ok" ] || { echo "03-ok missing"; exit 1; }
  [ ! -d "$fix/repos/01-ok" ] || { echo "01-ok should not exist"; exit 1; }
  local out rc
  rc=0; out=$( /bin/bash "$fix/repos_scripts/generate.sh" 99 2>&1 ) || rc=$?
  [ "$rc" -ne 0 ] || { echo "expected non-zero for no match"; exit 1; }
  contains "$out" "no scripts match" message
}

test_generate_rerun_wipes_populated_tree() {
  local fix="$TMP/gen3"; make_fixture "$fix"
  rm "$fix/repos_scripts/02-fail.sh"
  /bin/bash "$fix/repos_scripts/generate.sh" >/dev/null 2>&1
  mkdir -p "$fix/repos/01-ok--wt-x"; echo x > "$fix/repos/01-ok--wt-x/f"
  echo ro > "$fix/repos/01-ok/readonly.txt"; chmod 444 "$fix/repos/01-ok/readonly.txt"
  touch "$fix/repos/01-ok/.git/index.lock"
  /bin/bash "$fix/repos_scripts/generate.sh" >/dev/null 2>&1 || { echo "rerun failed"; exit 1; }
  [ ! -e "$fix/repos/01-ok--wt-x" ] || { echo "wt sibling survived"; exit 1; }
  [ ! -e "$fix/repos/01-ok/.git/index.lock" ] || { echo "index.lock survived"; exit 1; }
  [ ! -e "$fix/repos/01-ok/readonly.txt" ] || { echo "readonly file survived"; exit 1; }
  [ -d "$fix/repos/01-ok" ] || { echo "01-ok missing"; exit 1; }
}

test_generate_warns_missing_from_scenarios() {
  local fix="$TMP/gen4"; make_fixture "$fix"
  printf '02-fail\n03-ok\n' > "$fix/repos_scripts/SCENARIOS.md"
  local out
  out=$( /bin/bash "$fix/repos_scripts/generate.sh" 01 2>&1 )
  contains "$out" "01-ok not in SCENARIOS.md" warning
}

test_remote_init_tracks_main_and_sets_head() {
  export REPOS_DIR="$TMP/rinit/repos"; . "$SCRIPTS/lib.sh"
  bk_start t9 s
  bk_remote_init github
  eq "$(bk_ahead_behind main)" "0 0" "ahead behind"
  eq "$(git rev-parse --abbrev-ref main@{upstream})" github/main upstream
  eq "$(git rev-parse --abbrev-ref github/HEAD)" github/main "remote HEAD"
  [ -d "$REPOS_DIR/remotes/t9--github.git" ] || { echo "bare remote missing"; exit 1; }
}

test_remote_advance_custom_file() {
  export REPOS_DIR="$TMP/radv/repos"; . "$SCRIPTS/lib.sh"
  bk_start t10 s
  bk_write conflict.txt base; bk_commit "Add conflict.txt"
  bk_remote_init origin
  bk_remote_advance origin main "remote change" conflict.txt
  git fetch -q origin
  eq "$(git show origin/main:conflict.txt)" "remote change" "file content on remote"
}

test_sub_remote_creates_bare_repo_with_commit() {
  export REPOS_DIR="$TMP/subr/repos"; . "$SCRIPTS/lib.sh"
  bk_start t11 s
  local p
  p=$(bk_sub_remote)
  eq "$p" "$REPOS_DIR/remotes/t11--sub.git" path
  eq "$(git --git-dir="$p" rev-list --count main)" 1 commits
}

test_reclone_replaces_repo_with_shallow_clone() {
  export REPOS_DIR="$TMP/reclone/repos"; . "$SCRIPTS/lib.sh"
  bk_start t12 s
  bk_write a.txt 1; bk_commit two
  bk_write a.txt 2; bk_commit three
  bk_remote_init origin
  bk_reclone --depth 1
  eq "$(pwd -P)" "$(cd "$REPOS_DIR/t12" && pwd -P)" cwd
  eq "$(git rev-parse --is-shallow-repository)" true shallow
  eq "$(git rev-list --count HEAD)" 1 commits
  eq "$(bk_ahead_behind main)" "0 0" "ahead behind"
}

test_generate_full_wipe_only_removes_generated_entries() {
  local fix="$TMP/gen5"; make_fixture "$fix"
  rm "$fix/repos_scripts/02-fail.sh"
  mkdir -p "$fix/repos/keepdir" "$fix/repos/99-stale" "$fix/repos/remotes"
  echo keep > "$fix/repos/keep.txt"; echo keep > "$fix/repos/keepdir/f"
  /bin/bash "$fix/repos_scripts/generate.sh" >/dev/null 2>&1 || { echo "generate failed"; exit 1; }
  [ -f "$fix/repos/keep.txt" ] && [ -f "$fix/repos/keepdir/f" ] || { echo "unrelated entries were deleted"; exit 1; }
  [ ! -e "$fix/repos/99-stale" ] || { echo "stale generated dir survived"; exit 1; }
  [ -d "$fix/repos/01-ok" ] || { echo "01-ok missing"; exit 1; }
}

test_start_in_nests_repo_under_wrapper() {
  export REPOS_DIR="$TMP/startin/repos"; . "$SCRIPTS/lib.sh"
  bk_start_in w1 project "nested scenario"
  eq "$(basename "$PWD")" project "repo dir name"
  eq "$(basename "$(dirname "$PWD")")" w1 "wrapper dir name"
  eq "$(git status --porcelain)" "" status
  eq "$(git log --oneline | wc -l | tr -d ' ')" 1 commits
  contains "$(cat README.md)" "# w1/project" title
  contains "$(cat README.md)" "**Scenario:** nested scenario" scenario
  bk_start_in w1 project "again"
  eq "$(git log --oneline | wc -l | tr -d ' ')" 1 "rerun wipes the wrapper"
}

test_all_scripts_parse_in_bin_bash() {
  local f
  for f in "$SCRIPTS"/*.sh "$SCRIPTS"/tests/*.sh; do
    /bin/bash -n "$f" || { echo "syntax error: $f"; exit 1; }
  done
}

for t in \
  test_init_creates_repo_on_main \
  test_start_readme_committed_clean \
  test_clock_is_monotonic_and_deterministic \
  test_remote_advance_makes_behind \
  test_conflict_branches_conflict \
  test_remote_init_tracks_main_and_sets_head \
  test_remote_advance_custom_file \
  test_sub_remote_creates_bare_repo_with_commit \
  test_reclone_replaces_repo_with_shallow_clone \
  test_start_in_nests_repo_under_wrapper \
  test_assert_fails_on_mismatch \
  test_hostile_global_config_ignored \
  test_repos_dir_with_spaces \
  test_generate_runs_scripts_and_reports_failures \
  test_generate_prefix_filter_and_no_match \
  test_generate_rerun_wipes_populated_tree \
  test_generate_warns_missing_from_scenarios \
  test_generate_full_wipe_only_removes_generated_entries \
  test_all_scripts_parse_in_bin_bash
do
  run_test "$t"
done

if [ "$FAILS" -ne 0 ]; then echo "$FAILS test(s) failed"; exit 1; fi
echo "all tests passed"

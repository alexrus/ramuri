# Shared helpers for the test-repo scripts. Source it; do not execute it.
# Works in macOS system bash 3.2. Callers decide their own `set -e`.

BK_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
: "${REPOS_DIR:=$BK_ROOT/repos}"
case "$REPOS_DIR" in /*) ;; *) REPOS_DIR="$PWD/$REPOS_DIR" ;; esac
REMOTES_DIR="$REPOS_DIR/remotes"
export BK_ROOT REPOS_DIR REMOTES_DIR

# --- Deterministic, isolated git environment -------------------------------
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0
export GIT_AUTHOR_NAME="BranchKite Test" GIT_AUTHOR_EMAIL="test@branchkite.invalid"
export GIT_COMMITTER_NAME="$GIT_AUTHOR_NAME" GIT_COMMITTER_EMAIL="$GIT_AUTHOR_EMAIL"

BK_CFGN=0
bk_cfg() {
  export "GIT_CONFIG_KEY_$BK_CFGN=$1" "GIT_CONFIG_VALUE_$BK_CFGN=$2"
  BK_CFGN=$((BK_CFGN + 1))
  export GIT_CONFIG_COUNT=$BK_CFGN
}
bk_cfg init.defaultBranch main
bk_cfg user.name "$GIT_AUTHOR_NAME"
bk_cfg user.email "$GIT_AUTHOR_EMAIL"
bk_cfg commit.gpgsign false
bk_cfg tag.gpgsign false
bk_cfg core.hooksPath /dev/null
bk_cfg core.excludesFile /dev/null
bk_cfg core.attributesFile /dev/null
bk_cfg advice.detachedHead false
bk_cfg gc.auto 0
bk_cfg maintenance.auto false

# Fake clock: epoch seconds, starts 2026-01-01T09:00:00Z, +1 h per tick.
export BK_CLOCK=1767258000
bk_tick() {
  BK_CLOCK=$((BK_CLOCK + 3600))
  export GIT_AUTHOR_DATE="$BK_CLOCK +0000" GIT_COMMITTER_DATE="$BK_CLOCK +0000"
}
export GIT_AUTHOR_DATE="$BK_CLOCK +0000" GIT_COMMITTER_DATE="$BK_CLOCK +0000"

# --- Repo lifecycle ---------------------------------------------------------

# bk_wipe_repo <name>: remove the repo, its --wt- siblings and its bare remotes.
bk_wipe_repo() {
  local n=$1 p
  for p in "$REPOS_DIR/$n" "$REPOS_DIR/$n"--wt-* "$REMOTES_DIR/$n.git" "$REMOTES_DIR/$n"--*.git; do
    if [ -e "$p" ] || [ -L "$p" ]; then
      chmod -R u+w "$p" 2>/dev/null || true
      rm -rf "$p"
    fi
  done
}

# bk_init <name>: fresh repo on main, cwd = the repo.
bk_init() {
  BK_NAME=$1
  bk_wipe_repo "$BK_NAME"
  mkdir -p "$REPOS_DIR/$BK_NAME" "$REMOTES_DIR"
  cd "$REPOS_DIR/$BK_NAME" || return 1
  git init -q -b main
}

# bk_readme <scenario> [details]: write README.md in cwd.
bk_readme() {
  {
    printf '# %s\n\n**Scenario:** %s\n' "$BK_NAME" "$1"
    if [ -n "${2:-}" ]; then printf '\n%s\n' "$2"; fi
  } > README.md
}

# bk_write <path> <content>: write a file (parents created), no git add.
bk_write() {
  mkdir -p "$(dirname "$1")"
  printf '%s\n' "$2" > "$1"
}

# bk_commit <message>: stage everything and commit on the next clock tick.
bk_commit() {
  bk_tick
  git add -A
  git commit -q -m "$1"
}

# bk_start <name> <scenario> [details]: repo with README in the first commit.
bk_start() {
  bk_init "$1"
  bk_readme "$2" "${3:-}"
  bk_commit "Initial commit"
}

# bk_start_in <wrapper> <subdir> <scenario> [details]: like bk_start, but the repo lives in
# $REPOS_DIR/<wrapper>/<subdir>. BK_NAME becomes "<wrapper>/<subdir>" (not usable with remotes).
bk_start_in() {
  local wrapper=$1 sub=$2
  shift 2
  bk_wipe_repo "$wrapper"
  BK_NAME="$wrapper/$sub"
  mkdir -p "$REPOS_DIR/$BK_NAME" "$REMOTES_DIR"
  cd "$REPOS_DIR/$BK_NAME" || return 1
  git init -q -b main
  bk_readme "$@"
  bk_commit "Initial commit"
}

# --- Remotes ----------------------------------------------------------------

bk_remote_path() {
  if [ "$1" = origin ]; then
    echo "$REMOTES_DIR/$BK_NAME.git"
  else
    echo "$REMOTES_DIR/$BK_NAME--$1.git"
  fi
}

# bk_remote_add <remote>: create the bare repo and register it; no push.
bk_remote_add() {
  local p
  p=$(bk_remote_path "$1")
  mkdir -p "$REMOTES_DIR"
  git init -q --bare -b main "$p"
  git remote add "$1" "$p"
}

# bk_remote_init <remote>: bk_remote_add, push main with upstream, set <remote>/HEAD (like a clone).
bk_remote_init() {
  bk_remote_add "$1"
  git push -q -u "$1" main
  git remote set-head "$1" main
}

# bk_remote_advance <remote> <branch> <message> [file]: commit on the remote via a temp clone.
# Writes <message> into [file] (default: a new remote-<clock>.txt).
bk_remote_advance() {
  local p tmp
  p=$(bk_remote_path "$1")
  tmp=$(mktemp -d)
  bk_tick
  git clone -q "$p" "$tmp/c" 2>/dev/null
  (
    cd "$tmp/c"
    git checkout -q "$2" 2>/dev/null || git checkout -q -b "$2"
    printf '%s\n' "$3" > "${4:-remote-$BK_CLOCK.txt}"
    git add -A
    git commit -q -m "$3"
    git push -q origin "$2"
  )
  chmod -R u+w "$tmp"
  rm -rf "$tmp"
}

# --- Scenario helpers -------------------------------------------------------

# bk_sub_remote: create bare repo $REMOTES_DIR/<BK_NAME>--sub.git with one commit; echo its path.
bk_sub_remote() {
  local p="$REMOTES_DIR/$BK_NAME--sub.git" tmp
  tmp=$(mktemp -d)
  mkdir -p "$REMOTES_DIR"
  bk_tick
  git init -q -b main "$tmp/s"
  (
    cd "$tmp/s"
    printf 'library\n' > lib.txt
    git add -A
    git commit -q -m "Library initial commit"
  )
  git clone -q --bare "$tmp/s" "$p"
  chmod -R u+w "$tmp"
  rm -rf "$tmp"
  echo "$p"
}

# bk_reclone [git clone options]: replace the current repo dir with a fresh clone of origin
# (file:// URL, so --depth works); cwd = the new clone.
bk_reclone() {
  local url
  url="file://$(bk_remote_path origin)"
  cd "$REPOS_DIR"
  chmod -R u+w "$BK_NAME"
  rm -rf "$BK_NAME"
  git clone -q "$@" "$url" "$BK_NAME"
  cd "$BK_NAME"
}

# bk_conflict_branches <a> <b> [file]: two branches changing <file> differently.
# Ensures <file> is tracked first (extra commit on the current branch if not).
bk_conflict_branches() {
  local f="${3:-conflict.txt}" cur
  cur=$(git symbolic-ref --short HEAD)
  if [ -z "$(git ls-files -- "$f")" ]; then
    bk_write "$f" "base"
    bk_commit "Add $f"
  fi
  git checkout -q -b "$1"
  bk_write "$f" "change from $1"
  bk_commit "Change $f on $1"
  git checkout -q "$cur"
  git checkout -q -b "$2"
  bk_write "$f" "change from $2"
  bk_commit "Change $f on $2"
  git checkout -q "$cur"
}

# bk_ahead_behind <branch>: "<ahead> <behind>" against its upstream.
bk_ahead_behind() {
  local counts ahead behind
  counts=$(git rev-list --left-right --count "$1...$1@{upstream}")
  read -r ahead behind <<EOF
$counts
EOF
  echo "$ahead $behind"
}

# bk_wt_path <suffix>: sibling dir for a linked worktree.
bk_wt_path() {
  echo "$REPOS_DIR/$BK_NAME--wt-$1"
}

# --- Checks -----------------------------------------------------------------

# bk_assert <label> <actual> <expected>
bk_assert() {
  if [ "$2" != "$3" ]; then
    echo "FAIL ${BK_NAME:-?}: $1: got '$2' want '$3'" >&2
    exit 1
  fi
}

# bk_done: final README check, then the success marker.
bk_done() {
  if [ "${BK_NO_README_CHECK:-0}" != 1 ]; then
    grep -qxF "# $BK_NAME" README.md || { echo "FAIL $BK_NAME: README.md missing title" >&2; exit 1; }
  fi
  echo "ok $BK_NAME"
}

# Ramuri roadmap

Ramuri is a free macOS Git desktop client focused on **branch control**: many branches in flight
across many repos, all visible at a glance, with their state (local changes, ahead/behind, GitHub
checks) and fast switching between them.

**Why:** existing clients are either paid (Fork, Tower) or conceptually different (GitButler's
virtual branches don't give this kind of plain branch control).

**For whom:** a developer working on several repos and several branches at once, who also runs dev
servers, shells and coding agents per repo.

## Principles

- No Git "magic" the user didn't ask for (no auto-stash, no hidden branch rewrites).
- Never lose user changes silently: every destructive action is confirmed.
- A quiet sidebar: no empty-state messages, no subtitles for empty lists.
- Light, dark and system themes, designed together.

## Built (v1)

- **Sidebar:** active and inactive repos (activity rule over the last N days, running terminals,
  running containers), base / active / in-progress branches, grouping by `prefix/`, CI colors,
  ahead/behind counts, inline new branch, rename and delete.
- **Branch view:** Changes (file-level staging, user-defined file groups, commit, amend, discard),
  optional commit message generator through the user's own `claude` or `codex` CLI, History with CI
  dots and push state, a read-only Tree graph, a diff viewer with syntax highlighting.
- **Remote & merge:** fetch (auto for active repos), pull (merge or rebase), push, merge into the
  active branch, conflict handling with an external editor, stash list.
- **GitHub:** PR and check status per branch and per commit, merged-PR detection, open PRs per repo
  with merge readiness. Auth comes from `gh` only.
- **Terminals:** real PTY terminals per repo, foreground process names in the sidebar, exit-code
  markers through shell integration.
- **Repo details & All branches:** remotes, stats, pull requests, stashes, per-repo settings, a
  searchable table of every local and remote branch.
- **Docker:** Compose groups and containers per repo, logs, inspect, start / stop / restart, a shell
  in a container.
- **Worktrees:** existing worktrees shown as child repos, new worktrees from a branch.
- **Coding agents:** Claude Code sessions per repo (working, needs permission, asks a question,
  done), with an optional hook install for exact states, and an info panel (model, context fill, tokens).

## Out of scope for v1

- Hosts other than GitHub (GitLab, Bitbucket).
- Rebase (other than pull with rebase), cherry-pick, revert, clone from URL.
- Hunk- or line-level staging.
- An in-app conflict editor.
- Terminal persistence across restarts.
- Windows and Linux.
- Signed binary releases (build from source for now).

## Known gaps

- Test coverage gaps: a few timing-based tests may flake on slow machines; some edge cases of
  GitHub polling and terminal output have no tests yet.
- Shell integration: bash ≥ 5.1 array `PROMPT_COMMAND` and fish are not verified on real setups;
  bash is not a true login shell.

## Ideas

Suggestions are welcome as issues. Anything larger than a fix starts with a short design discussion.

- **Question notifications:** notify when a coding agent asks a question.
- **Font size:** let the user change the font size.
- **Line wrapping:** add line wrapping, toggled with Option+Z.
- **File browser:** browse the files of a repo.
- **Collapsible sections:** agents, worktrees and in-progress branches get collapse support in the sidebar.
- **Codex sessions:** support Codex coding agent sessions.
- **Pi sessions:** support Pi coding agent sessions.
- **OpenCode sessions:** support OpenCode coding agent sessions.
- **Better settings page:** rework the settings page.
- **History view refactor:** too many columns; simplify the layout.

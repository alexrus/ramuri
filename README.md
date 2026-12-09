# ![Ramuri](src-tauri/icons/64x64.png) Ramuri

**A free, native macOS Git client for people who juggle many repos and many branches at once.**

![Ramuri: several repositories in the sidebar, the checked-out branch's changes grouped by file type on the right](docs/images/hero-dark.png)

Ramuri keeps every repo you work on in one sidebar. Each repo shows its branches, sync state, pull requests, CI, terminals, worktrees, Docker containers and Claude Code agents. Repos you stop touching move to *Inactive* on their own, so the list stays short without any upkeep.

It is built with Rust (core), Tauri 2 (shell) and Svelte 5 (UI). It uses `gix` and the `git` CLI (every write goes through `git`), and talks to GitHub through your existing `gh` login.

**Website and live demo:** [alexrus.github.io/ramuri](https://alexrus.github.io/ramuri/)

---

## Contents

- [Why Ramuri](#why-ramuri)
- [Many repos at a glance](#many-repos-at-a-glance)
- [Branch control](#branch-control)
- [Changes and file groups](#changes-and-file-groups)
- [Files](#files)
- [History and Tree](#history-and-tree)
- [GitHub: pull requests and CI](#github-pull-requests-and-ci)
- [Fetch, pull, push, merge](#fetch-pull-push-merge)
- [Terminals](#terminals)
- [Worktrees](#worktrees)
- [Docker](#docker)
- [Claude Code agents](#claude-code-agents)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Settings reference](#settings-reference)
- [Install and build](#install-and-build)
- [Status and roadmap](#status-and-roadmap)

## Why Ramuri

Most Git clients show one repository at a time. Many developers have several repos open, a few branches in flight in each, a dev server running and an AI agent working in a worktree. Ramuri is built for that setup:

- **Everything active, in one place.** Every repo you are working on, with its branches and their state, is visible without switching windows.
- **No bookkeeping.** Ramuri decides which repos are active from what you actually do.
- **Plain Git.** No virtual branches, no hidden rewrites, no auto-stash. Every destructive action asks first.
- **Free.**

## Many repos at a glance

![Active repositories collapsed to one line each, with three inactive repositories listed below](docs/images/repos-activity-dark.png)

The sidebar has two parts:

- **Active repositories** at the top, one card per repo.
- **Inactive repositories** at the bottom, as a compact list with an *Activate* button per repo.

**A repo is active** while any of these is true:

- It had activity in the last *N* days (the **Activity window**, 2 days by default). Activity means changes to working-tree files or local Git actions such as commit, checkout or creating a branch. Ramuri reads these from the reflog, so work done outside Ramuri counts too.
- One of its terminals is running a process.
- One of its Docker containers is running.
- One of its Claude Code agents is working or waiting for you.
- You activated it by hand. This lasts one activity window.

New commits from teammates do **not** activate a repo. A repo you stop using drops to *Inactive* by itself once the window passes. The power button on a card deactivates the repo by hand. That holds until you work in the repo again.

Add repos with the `+` button or by dropping one or more folders from Finder onto the window. Folders that are not Git repos are rejected with a message.

Each card can be **collapsed** to a single line showing the checked-out branch, as in the screenshot above. Collapsed state is remembered across restarts.

## Branch control

![The acme-web card: base branch, checked-out branch with ahead/behind, agents, worktrees and in-progress branches grouped by prefix](docs/images/branch-card-dark.png)

A repo card shows, top to bottom:

- **Base branch** (`main`, `master` or the remote default; can be overridden per repo).
- **Checked-out branch**, with `+N −N` lines changed, `↑ ↓` against its upstream, and a CI marker.
- **Terminals, Docker, Agents and Worktrees** of the repo (see below).
- **In progress · N**: local branches not yet merged into base. A branch whose GitHub PR was merged leaves this list too, even after a squash merge.
- **All branches · N**: opens the All branches window.

Branch icons are colored by CI: green passed, pulsing yellow running, red failed. With **grouping** on, `feat/…`, `fix/…` and other prefixes fold into folders. A collapsed folder shows the worst state inside it.

What you can do from the card:

- **Click** a branch to see its history. **Double-click** to switch to it. If you have uncommitted changes, Ramuri asks whether to stash them, bring them along or cancel.
- **New branch** (`⌘⇧N`, the branch button, or *New branch from this* on any branch) opens an inline field with prefix suggestions and live name validation.
- **Right-click** a branch for switch, merge into the checked-out branch, rename, delete, create PR, or check it out in a new worktree.

![All branches window: local and remote branches with last commit, author, ahead/behind, PR state and worktree badges](docs/images/all-branches-dark.png)

**All branches** lists local and remote-only branches with search, sync filters, last commit, author, `↑↓` and PR state. From there you can switch, delete, or check out a remote-only branch.

## Changes and file groups

![Changes of the checked-out branch split into Unit tests, E2E tests, Config, Docs and a collapsed Source group, with staged files below](docs/images/changes-file-groups-dark.png)

The **Changes** tab of the checked-out branch lists modified files, staged files and the diff of the selected file:

- **File groups** split the list by what files *are*: unit tests, end-to-end tests, config, docs and source. The groups are defined in Settings with a name and glob patterns. The last group, *Source*, catches everything else.
- Groups with more files than the **auto-collapse** threshold (10 by default) start collapsed, so a large refactor doesn't bury the three files you care about.
- Stage or unstage a file with its checkbox, or a whole group with the group's checkbox. Staging is file-level.
- The Staged list can sit below or above Changes (setting).
- Commit or amend. Right-click a file to discard its changes; Ramuri asks first.
- **Generate** writes a commit message from the staged diff using your own `claude` or `codex` CLI. It runs only when you click. The staged diff is sent to that CLI and, through it, to its model provider. The CLI runs in an empty temporary folder, so a repository's own agent settings and hooks are not loaded. The text goes into the message box for you to edit, and Ramuri never commits on its own.

## Files

The **Files** row in a repo card (below *All branches*) opens the files on disk of the main checkout or of one of its worktrees, picked from the dropdown in the header:

- The tree lists tracked and untracked files, without ignored ones. Files show their git status (`M`, `A`, `D`, `U`) and folders with changes get a dot. **All** / **Changed** filters the tree to changed files only. The tree follows the disk, so new, deleted and changed files show up without a refresh.
- Click a file to open it in a preview tab (italic), which the next click replaces. Double-click pins it as a regular tab. `⌘P` opens any file by name.
- Files open in an editor with syntax highlighting, line numbers, undo, find and replace. Gutter bars mark lines changed since `HEAD`: blue for modified, green for added. The footer shows the last commit that touched the file. **Diff** opens the file in the Changes tab, and **Open in editor** opens it in your editor.
- Edits are saved only with `⌘S` or **Save**; there is no autosave. A tab with unsaved edits shows a dot. Leaving the view, closing the tab or quitting asks first. If the file changed on disk while you were editing it (an agent, another editor), Ramuri never overwrites it silently: it shows **Changed on disk** with **Reload** and **Keep mine**.
- Binary files, files over 1 MB and files that are not valid UTF-8 are not editable. Creating, renaming and deleting files is out of scope.

## History and Tree

![History of main: every commit with its CI state dot; one failed commit in red](docs/images/history-dark.png)

**History** shows a branch's own commits, grouped into *Not pushed*, *Not pulled* and *Pushed*. Each commit has a CI dot, and an open PR shows as `#N open ↗` above the first pushed commit. Click a commit to see its diff.

![Tree: commit graph with lanes, branch and tag pills, PR pills and CI dots](docs/images/tree-dark.png)

**Tree** is the repository's commit graph. It shows lanes, branch, tag and HEAD pills, `#N open` PR pills and CI dots. You can filter it to all, local or this branch, and focus on one branch. It is read-only.

## GitHub: pull requests and CI

![Repo details: stats, pull requests waiting for your review with status badges, remotes, stashes and per-repo settings](docs/images/pull-requests-dark.png)

Ramuri uses the token of your GitHub CLI (`gh auth login`). There is no separate login, and the token is never stored by Ramuri.

- **Per branch:** the PR number and state, plus combined CI checks. These drive the sidebar colors, the History dots and the Tree pills.
- **Merged PRs** remove their branch from *In progress*, including squash merges.
- **Repo details** (click the repo name) lists open PRs with three filters: *Review requested*, *Mine* and *All*. Each PR has a readiness badge: draft, conflicts, CI failed, CI running, changes requested, awaiting review or ready to merge. Click a PR to open it on GitHub.
- **Create PR** opens GitHub's compare page for the branch.

Repo details also shows stats (commits, contributors, branches, size on disk), remotes and stashes (apply or drop). It has per-repo settings for the base branch and auto-fetch, and *Remove repository*, which leaves the files on disk untouched.

## Fetch, pull, push, merge

![A merge in progress: two conflicted files, conflict markers in the diff, Open in editor and Abort merge](docs/images/merge-conflict-dark.png)

- **Fetch, Pull and Push** sit in the branch header. Pull, Push and Publish are also in a branch's right-click menu.
- **Auto-fetch** runs for active repos only, every 5 minutes by default. It can be turned off per repo.
- **Pull** merges by default. It can be set to rebase (`git pull --rebase`) in Settings.
- **Merge** another branch into the checked-out one from its context menu.
- **Conflicts** show as a banner with the conflicted files. *Open in editor* opens a file in your external editor. *Abort merge* (or *Abort rebase*) undoes the operation. Ramuri has no built-in conflict editor.
- Authentication uses your normal Git setup (SSH keys, credential helpers).

## Terminals

![A terminal running npm run dev inside the acme-web card, shown in the right panel](docs/images/terminals-dark.png)

Each repo can have real terminals, started in the repo root from the card's `>_` button:

- The sidebar row shows what is running (`npm run dev`), or the shell name when idle.
- A terminal running a process keeps its repo **active**.
- Close a terminal with the `✕` on its row. Ramuri asks first if a process is still running.
- Terminals close with the app. They are not restored on restart.

## Worktrees

![A worktree of acme-web selected: its own changes, branch, PR and path under .worktrees/](docs/images/worktrees-dark.png)

Git worktrees, including ones made by coding agents (for example in `.claude/worktrees/`), appear in a **Worktrees · N** section of their repo's card. Each worktree shows its branch and status. Select one to see its changes, history and PR like any branch.

**Create a worktree** from Ramuri:

- **New worktree** in the card header opens the inline branch field and creates a new branch from the base branch.
- *Check out in new worktree* in a branch's right-click menu works for local and remote branches.

New worktrees go to `<repo>/.worktrees/<name>`. That folder is excluded locally in `.git/info/exclude`, so it never shows up as untracked files in the main checkout. The new worktree is selected right away.

## Docker

![The acme-api Compose project: three running services with images, ports, uptime, actions and combined logs](docs/images/docker-dark.png)

Docker Compose projects are shown under the repo whose folder they run from:

- The sidebar shows each project with `running / total`, and its services underneath. Colors show state: running, starting, unhealthy, exited, error.
- **Project panel:** the services with image, uptime and published port (clickable), plus Start all, Restart all, Stop all and combined logs.
- **Container panel:** live logs with search and timestamps, *Inspect*, Restart, Stop, and *Shell*, which opens a Ramuri terminal.
- Compose files that have never run can be listed too, marked *not created* (setting).
- A running container keeps its repo active. Deactivating a repo asks first, then stops its running terminals and containers.

This needs the `docker` CLI on `PATH`. The `docker compose` plugin and standalone `docker-compose` both work.

![Logs of the db service, live, with search and timestamps](docs/images/docker-logs-dark.png)

## Claude Code agents

![Agents section of acme-web: one agent working, one that may need you; the panel shows the prompt and its activity](docs/images/agents-dark.png)

Ramuri reads Claude Code session transcripts and shows the sessions running in each repo or worktree in an **Agents · N** section:

- **States:** working, needs permission, asks a question, may need you, done.
- **Prompt-cache timer:** a flame with the minutes left before the cache goes cold, so you know when continuing a session is still cheap. An optional macOS notification fires when a waiting agent's 1-hour cache has 10 minutes left.
- **Question notifications:** an optional macOS notification each time an agent asks a question or needs permission.
- **Agent panel:** the prompt and the agent's recent activity (tool calls and messages), with subagents.
- A working or waiting agent keeps its repo active.
- Optional **Claude Code hooks**, installed from Settings, give an exact *needs permission* state and make questions show up reliably. Without them Ramuri infers both from the transcript. See [Claude Code hooks](#claude-code-hooks).

### Claude Code hooks

Optional. Without them Ramuri only reads session transcripts. A pending permission prompt is never written to the transcript, so Ramuri can only guess it (*may need you*). The hooks make it exact.

Install them per Claude Code folder from **Settings → Agents → Claude Code hooks**. **Install…** first shows exactly what will be added; nothing is written until you confirm. Claude Code reads hooks when a session starts, so sessions already open keep the transcript-only behavior until you restart them.

Install changes two files in the folder (e.g. `~/.claude`):

**1. `settings.json`: five hooks.** Each event gets one entry with the same shell command. The command saves the JSON Claude Code sends on stdin as a file in `~/Library/Application Support/Ramuri/agent-events/`, then exits 0:

```sh
d='/Users/you/Library/Application Support/Ramuri/agent-events'; mkdir -p "$d" && t="$d/.$$.tmp" && cat > "$t" && mv "$t" "$d/$$-$(date +%s).json"; exit 0 # ramuri-agent-hook v1
```

It has a 5-second timeout, never blocks or changes what Claude Code does, and makes no network calls. Ramuri reads each file, then deletes it; files older than one hour are ignored.

| Event | What Ramuri does with it |
|---|---|
| `UserPromptSubmit` | The agent is *working* (a new prompt also reopens a closed session). |
| `Notification` | A permission prompt makes the agent *needs permission*, with the tool and its input. The prompt Claude Code fires for an `AskUserQuestion` dialog keeps the agent at *asks a question*. Other notifications are ignored. |
| `PreToolUse` | A tool is about to run. Claude Code writes the call to the transcript only once it resolves, so this is how Ramuri shows an `AskUserQuestion` question (*asks a question*) and names the tool behind a permission prompt. |
| `PostToolUse` | A tool finished, so the agent is *working* again (clears *needs permission* once you approve). |
| `Stop` | The turn ended: *done*, unless a question is pending or background subagents still run. |
| `SessionEnd` | The session closed. |

**2. `CLAUDE.md`: one short section.** It tells Claude to ask questions through a tool instead of plain text. Ramuri can show a question asked with `AskUserQuestion` (or `wrap_up` in the Claude desktop app) as *asks a question*, with the question itself. A question written as plain text at the end of a turn looks like a finished turn, so it would show as *done*. The section, added verbatim between its markers:

```markdown
<!-- ramuri:begin v1 — managed by Ramuri, removed on Remove -->
## Asking the user

When you need a decision, approval or answer from the user, ask it with the AskUserQuestion tool (or the `ask` field of `wrap_up` in the Claude desktop app). Never end a turn with a question written only as plain text: Ramuri shows the session as waiting only when the question goes through a tool.
<!-- ramuri:end -->
```

**What stays safe:**

- Your own settings, hooks and `CLAUDE.md` text are kept. Ramuri touches only hook entries whose command contains `ramuri-agent-hook`, and only the text between its markers.
- Before the first write, the old file is copied to `settings.json.bak` or `CLAUDE.md.bak`; later writes keep that first backup. The write is atomic and keeps the file's permissions. Symlinked files are followed.
- If `settings.json` is not plain JSON (e.g. it has comments), Ramuri leaves it unchanged and shows an error.
- Each folder shows its status: *Installed*, *Outdated* (an older version; **Update…** replaces it) or *Not installed*.
- **Remove** deletes only Ramuri's hook entries (and `hooks` keys they leave empty) and the marked `CLAUDE.md` section.

## Keyboard shortcuts

| Shortcut | Where | What it does |
| --- | --- | --- |
| `⌘⇧N` | Anywhere, when a repo is selected | New branch: opens the inline field on the repo's card. Does nothing in an inactive repo or on a detached HEAD. |
| `⌘T` | Anywhere, when a repo is selected | New terminal in the selected repo (File → New Terminal). |
| `⌘W` | Anywhere | Closes the selected terminal (asks first if a process is running); otherwise hides the window (File → Close). |
| `⌘Q` | Anywhere | Quits Ramuri; asks first if terminals or containers are still running. |
| `⌥Z` | Anywhere except text fields and terminals | Toggles line wrapping in diffs and conflicts until you quit. The **Line wrapping** setting is not changed. |
| `⌘P` | Files | Go to file: open any file of the current source by name. |
| `⌘S` | Files | Saves the active file. |
| `⌘A` | Diffs, commit messages, logs | Selects only the area you last clicked in, never the whole window. Text fields keep their native behavior. |
| `⌘K` | Terminal | Clears the terminal. |
| `⌘C` | Terminal | Copies the selection. With no selection it does nothing. |
| `⌘A` | Terminal | Selects all terminal output. |
| `Enter` / `Esc` | New branch field | Create the branch / cancel. |
| `Enter` / `⇧Enter` | Container log search | Next match / previous match. |
| `Esc` | Container log search | Clears the search. |

Without `⌘`, every key in a terminal goes to the shell. The standard macOS Edit and Window shortcuts (undo, cut, copy, paste, hide, minimize, full screen) work as usual. Settings has no shortcut; open it from the app menu.

## Settings reference

Settings opens from the app menu (**Ramuri → Settings…**). There is no keyboard shortcut. Everything is saved immediately.

![Settings: General and File groups](docs/images/settings-general-dark.png)

<sub>The screenshots use demo values (Light theme, 7-day activity window); the defaults are in the table.</sub>

| Section | Setting | What it does | Default |
| --- | --- | --- | --- |
| General | **Theme** | System (follows macOS), Light or Dark. | System |
| General | **Sidebar style** | *List*: a plain source list. *Blocks*: one soft block per repo. | List |
| General | **Activity window** | Days a repo stays active after your last change or Git action (1–30). | 2 days |
| General | **Line wrapping** | Wrap long lines in diffs and conflicts. `⌥Z` flips it until you quit, without changing this setting. | On |
| General | **Staged files** | Show the Staged list below or above Changes. | Below changes |
| File groups | **Auto-collapse** | Groups with more files than this start collapsed in Changes and Staged (1–999). | 10 files |
| File groups | **Groups** | Name and glob patterns per group, e.g. `*.test.*`, `e2e/`. Drag to reorder; the first match wins. *Source* is always last and catches the rest. | Unit tests, E2E tests, Config, Docs, Source |
| Fetch & pull | **Auto-fetch interval** | How often active repos fetch: off, 1, 5, 10, 15 or 30 min. Can be turned off per repo in repo details. | 5 min |
| Fetch & pull | **Pull** | *Merge* (`git pull --no-rebase`) or *Rebase* (`git pull --rebase`, your local commits go on top). | Merge |
| GitHub | **Account** | Shows the `gh` account in use. Sign in or out with `gh auth login` / `gh auth logout`. | — |
| Tools | **External editor** | Used for *Open in editor* (conflicts, files): VS Code, Cursor, Zed, Sublime Text, none, or a custom command. Editors not installed are greyed out. | Not set |
| Tools | **Commit message generator** | None, Claude CLI or Codex CLI. Runs only when you click *Generate*, with your own CLI login. | None |
| Tools | **Model** | Passed as `--model` to `claude` or `-m` to `codex`. Empty uses the CLI's default. | CLI default |
| Docker | **Show compose files** | List every compose project in your repos, even before it runs. Off: only projects Docker already has containers for. | On |
| Agents | **Show finished and waiting agents** | Keep a non-working agent listed: while its prompt cache is warm; while it is still open in a terminal or editor; while it is active in Claude Desktop. Working agents always show. | On, on, off |
| Agents | **Show cache timer** | Flame and minutes left until the prompt cache goes cold, on rows and in the panel. | On |
| Agents | **Notify when a waiting agent's cache has 10 minutes left** | One macOS notification per wait, only for sessions with a 1-hour cache. | On |
| Agents | **Notify me when an agent asks a question** | One macOS notification each time an agent needs your attention or permission. | Off |
| Agents | **Claude Code folders** | Extra Claude Code config folders to watch (their `CLAUDE_CONFIG_DIR`), besides the default `~/.claude`. | Default only |
| Agents | **Claude Code hooks** | Per folder: adds five hooks to `settings.json` and a short *Asking the user* section to `CLAUDE.md`, for an exact *needs permission* state and reliable questions. **Install…** previews both; **Remove** takes both out. Details: [Claude Code hooks](#claude-code-hooks). | Not installed |

![Settings: Docker and Agents](docs/images/settings-docker-agents-dark.png)

Per-repo settings (base branch, auto-fetch on/off) live in **repo details**, not in this window.

Ramuri keeps its data in `~/Library/Application Support/Ramuri/`: settings, the repo list and per-repo cache. Your repositories on disk are never changed by removing them from Ramuri.

## Install and build

Ramuri is not distributed as a binary yet; build it from source.

**Requirements:** macOS with Xcode Command Line Tools, Node.js and npm, Rust (via Homebrew's `rustup`), and `git` on `PATH`. Optional: `gh` for GitHub, `docker` for containers, `claude` or `codex` for commit messages.

```sh
npm ci
npm run build                                   # once, before any cargo command
export PATH=/opt/homebrew/opt/rustup/bin:$PATH
npm run tauri dev                               # run in development
npm run tauri build                             # .app / .dmg in target/release/bundle/
```

Development setup, tests, checks and project conventions are in **[CONTRIBUTING.md](CONTRIBUTING.md)**.

## Status and roadmap

Ramuri is in active development. GitHub is the only supported host. Hunk-level staging, rebase and cherry-pick, an in-app conflict editor, and Windows/Linux are out of scope for v1.

See the [roadmap](docs/ROADMAP.md) for what is built and what is out of scope.

<sub>Screenshots show demo data (fictional company and people).</sub>

## License

Ramuri is released under the [MIT License](LICENSE).

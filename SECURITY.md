# Security policy

## Reporting a vulnerability

Please report security issues privately through GitHub: open the repository's **Security** tab and choose **Report a vulnerability**. Do not open a public issue for them.

Include what you found, how to reproduce it, and which commit you tested. You should get an answer within a week.

## Supported versions

Ramuri has no binary releases yet. Fixes land on `main`; build from the latest `main`.

## What to look at

Ramuri is a local desktop app. The areas where a bug has the most impact:

- **Claude Code hooks.** Settings → Agents can install hooks into a Claude Code `settings.json` and a section into `CLAUDE.md` (see the README). Ramuri only touches its own entries and keeps a backup.
- **GitHub token.** Ramuri reads a token with `gh auth token` and keeps it in memory. It sends it only to `https://api.github.com/graphql`. It never stores it on disk.
- **Commit message generator.** When you click *Generate*, the staged diff goes to your own `claude` or `codex` CLI, which runs in an empty temporary folder.
- **Opening untrusted repositories.** Ramuri runs `git` (and `docker compose`) in every repository you add. Git honors the repository's own `.git/config`, so treat a repository you did not clone yourself with the same care as running `git status` in it.
- **The webview.** The UI runs under a restrictive Content Security Policy and talks to the Rust core over Tauri IPC only.

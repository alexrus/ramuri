# Contributing to Ramuri

Ramuri is a macOS desktop app made of three parts:

- `crates/ramuri-core`: the Rust core.
- `src-tauri`: the Tauri 2 shell.
- `src/`: the Svelte 5 UI.

## Prerequisites

- macOS with Xcode Command Line Tools (`xcode-select --install`).
- Node.js and npm (developed with Node 26).
- Rust via Homebrew's rustup. It is keg-only, so put it on `PATH` in every shell that runs cargo or Tauri:

  ```sh
  brew install rustup
  rustup default stable
  export PATH=/opt/homebrew/opt/rustup/bin:$PATH
  ```

- `git` on `PATH` (the app runs the git CLI for every write and for many reads; the rest use `gix`).

## First setup (fresh clone or new worktree)

```sh
npm ci            # install the exact npm dependencies from package-lock.json
npm run build     # build the UI into dist/ — needed once before any cargo command
```

`src-tauri` embeds `dist/` at compile time, so cargo fails on a fresh checkout until `npm run build` has run once.

## Run the app (development)

```sh
export PATH=/opt/homebrew/opt/rustup/bin:$PATH
npm run tauri dev
```

This starts the Vite dev server on `http://localhost:1420` and opens the Ramuri window with hot reload for the UI. Rust changes trigger a rebuild. The first run compiles all Rust dependencies and takes a few minutes.

To stop it, press `Ctrl+C` in that terminal. This also stops the Vite server. Check that nothing is left on port 1420 (`lsof -i :1420`).

- Add repositories by dropping Git folders on the window or with the `+` next to "Active repositories".
- Settings opens only from the app menu (Ramuri → Settings…); there is no keyboard shortcut.

## Build a release bundle

```sh
export PATH=/opt/homebrew/opt/rustup/bin:$PATH
npm run tauri build
```

The `.app` / `.dmg` land in `target/release/bundle/`.

## Tests and checks

```sh
export PATH=/opt/homebrew/opt/rustup/bin:$PATH
cargo test --workspace                    # Rust core + app
cargo clippy --workspace -- -D warnings   # lint, must be clean
cargo fmt --check                         # formatting
npm test                                  # Vitest UI tests
npm run check                             # svelte-check / TypeScript
```

Every pull request runs `.github/workflows/pr-check.yml` on Linux: `cargo fmt --check` plus the full UI checks (`npm run check`, `npm test`, `npm run build`). `ramuri-core` uses macOS-only libc APIs, so Rust clippy and tests do not run in CI. Run them locally before opening a PR.

## Generated TypeScript types

Rust types shared with the UI are exported with ts-rs into `src/lib/generated/`. After changing an exported Rust type (Settings, RepoState, events, command payloads), run:

```sh
npm run gen:types   # runs cargo test -p ramuri-core --features ts
```

Commit the regenerated files. Running it on an unchanged tree must leave `git status` clean.

## Where the app keeps its data

The app keeps its data in `~/Library/Application Support/Ramuri/`. On first start it is migrated once from `BranchKite/`. The folder holds:

- `settings.json`: theme, activity window, sidebar order, and other settings.
- `registry.json`: the repo list.
- Per repo: `state.json` and `snapshot.json`.

A corrupt `settings.json` is moved to `settings.json.bak` and the defaults are used. To start from scratch, quit the app and delete that folder. Your repositories on disk are never touched.

## Feature flags

Features whose spec is not built yet are hidden behind flags in `src/lib/features.ts`. Each spec flips its own flag when it is wired in.

## Screenshots

The README screenshots come from the real app running on demo data. The tooling lives on the **`demo-mode`** branch, which is never merged. It adds:

- an isolated data folder (`RAMURI_DATA_DIR`);
- a fake GitHub GraphQL server (`RAMURI_GITHUB_API_URL`);
- fake Claude Code sessions;
- a stage driver that the capture script uses to set up each shot.

To regenerate the screenshots:

```sh
git switch demo-mode && git rebase main   # keep it current
npm run build
scripts/demo/seed.sh          # demo repos, remotes, Docker stack, app data in /Users/Shared/RamuriDemo
scripts/demo/run.sh up        # fake GitHub + Ramuri in dev mode on the demo data
scripts/demo/capture.sh       # every shot in scripts/demo/shots.json → /Users/Shared/RamuriDemo/shots
scripts/demo/run.sh down      # stops everything and removes the demo containers
```

Capturing needs the Screen Recording permission for your terminal. Review every shot before copying it to `docs/images/` on your docs branch. Downscale the images to 1600 px wide.

## Docs

Plans, specs and mocks live in `docs/superpowers/`. Start with `docs/superpowers/ROADMAP.md`.

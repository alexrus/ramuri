# Ramuri
A modern rust based git UI client

macOS desktop app: Rust core (`crates/ramuri-core`), Tauri 2 shell (`src-tauri`), Svelte 5 UI (`src/`).

## Prerequisites

- macOS with Xcode Command Line Tools (`xcode-select --install`).
- Node.js and npm (developed with Node 26).
- Rust via Homebrew's rustup. It is keg-only, so put it on `PATH` in every shell that runs cargo or Tauri:

  ```sh
  brew install rustup
  rustup default stable
  export PATH=/opt/homebrew/opt/rustup/bin:$PATH
  ```

- `git` on `PATH` (the app runs the git CLI for every read and write).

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

This starts the Vite dev server on `http://localhost:1420` and opens the Ramuri window with hot reload for the UI; Rust changes trigger a rebuild. The first run compiles all Rust dependencies and takes a few minutes.

Stop it with `Ctrl+C` in that terminal. This also stops the Vite server; check that nothing is left on port 1420 (`lsof -i :1420`).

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

## Generated TypeScript types

Rust types shared with the UI are exported with ts-rs into `src/lib/generated/`. After changing an exported Rust type (Settings, RepoState, events, command payloads):

```sh
npm run gen:types   # runs cargo test -p ramuri-core --features ts
```

Commit the regenerated files; `git status` must stay clean after running it on an unchanged tree.

## Where the app keeps its data

`~/Library/Application Support/Ramuri/` (migrated once from `BranchKite/` on first start): `settings.json` (theme, activity window, sidebar order, …), `registry.json` (the repo list), and per-repo `state.json` / `snapshot.json`. A corrupt `settings.json` is moved to `settings.json.bak` and defaults are used. To start from scratch, quit the app and delete that folder; your repositories on disk are never touched.

## Feature status

Features of specs not built yet are hidden behind flags in `src/lib/features.ts` (`remote`, `github`, `terminals`, `allBranchesModal`, `docker`). Each spec flips its own flag when it is wired in; `docker` is on, so Docker containers per repo (Compose groups and standalone containers in the sidebar, with logs, inspect and actions) are visible. They need the `docker` CLI on `PATH`.

## Docs

Plans, specs and mocks live in `docs/superpowers/` (start with `docs/superpowers/ROADMAP.md`).


## Bugs
- pin repos
- cand faci drag & drop la un repo, trebuie sa poti selecta pozitia
- trebuie sa avem stage/unstage group
- cand inchizi un terminal ceva text nu se vede bine in dark mode
- sa nu existe butoane in sidebar pt pull si push, doar new branch new terminal deactivate
- repo details sus sa aiba buton de github
- la all branches sa avem si local only
- app sa aiba 750/1750 by default
- nu avem scroll in stanga
- ctrl+a selects text
- manual de utilizare
- pagina de website pe git
- readme frumos
- click dreapta sa fie ca de app, nu de browser
- sa nu se paota selecta textul
- bottom statusbar in care sa se scrie toate actiunile de git
- pr check github actions
- settings ca sa iti apara automat docker_conposurile
- testat manual worktrees
# pengj-templates

> English | [简体中文](README.zh-CN.md)

Layered template generation and sync tool: repository templates are organized into "layers", you pick the layers you need and get a new repository out of it; once a template updates, one command syncs it to every project built on top of it.

## Core idea: layers

Template content is split into layers by applicability. Layers compose freely at generation time, and a later layer overrides same-named files from an earlier one:

| Layer | Content | Applies to |
| --- | --- | --- |
| `common` | Shared by every repository: `.gitignore`, `.pengj-templates/scripts/doctor.d/` custom environment-check extension point | All repositories |
| `just` | The single root `justfile` entry point: managed framework block + project-owned area outside the block, importing language/queue recipes per layer; provides the `doctor` entry point | Repositories that want one unified task entry point |
| `bque` | Windows global build queueing, as a declaration only: pulls in the `bque` skill and makes `doctor` probe the local install; ships no recipe, because a `just` wrapper cannot carry bque's own `--cwd` / `--observer` / `--priority` — heavy commands call `bque run --` directly | Repositories that need cross-worktree queueing and clean benchmarks |
| `gate` | Commit gate: `.pengj-templates/gate.toml` config + `.githooks/*` hooks (conventional-commit validation, code language guard, rustfmt); pure Rust, zero third-party dependencies; implies the `ci` layer, which runs the same rules server-side | Repositories that want Git hooks |
| `ci` | Server-side gate: GitHub Actions validates commit subjects and the code language on pull requests, merge queue and main pushes, plus a required-status-check ruleset and a pull request checklist | Repositories hosted on GitHub |
| `agent` | AI coding assistant standards (`AGENTS.md`), downstream migration watermark config (`.pengj-templates/migrations.toml`), and skills (`dependency-migrate`, `go`, etc.) per the selected layers and options | Repositories where an agent should follow the standards |
| `vscode` | VS Code workspace configuration: recommended extensions, clippy for the Rust checks under Chinese programming | Repositories developed in VS Code |
| `rust` | Rust single-crate baseline: four-tier `Cargo.toml` profiles (`dev`/`test`/`release`/`rel-diag`/`dist`), Windows 8 MiB main-thread stack (`/STACK:8388608`), `.config/nextest.toml`, clippy/rustfmt, optional sccache/lld, `.pengj-templates/just/rust.just` | Single-crate Rust projects |
| `rust-workspace` | Rust multi-crate workspace baseline: four-tier workspace `Cargo.toml` profiles (including `test` `debug=0` PDB guard and fast local `release` O1/O3 split), `.config/hakari.toml` + `just hakari` recipes, `.config/nextest.toml` GPU/headless skeleton, optional sccache/lld, `.pengj-templates/just/rust-workspace.just` | Multi-crate Rust workspaces & desktop apps |
| `rust-ci` | Partitioned Rust CI & local affected testing: `.pengj-templates/test-partitions.toml`, dynamic GitHub Actions matrix with `rust-cache` + `sccache`, weekly PR cache cleanup, and `just test-part` / `just test-affected` recipes | Rust projects on GitHub Actions |
| `ci-worker` | Declarative Worker Manifest (`.pengj-templates/ci-worker.toml`) for private repositories paired with a zero-diff same-org fork of `pengjiaxusz/ci-worker`, plus offline `doctor` schema validation | Private GitHub repositories using public CI Workers |
| `release` | Declarative open-source release layer: `.pengj-templates/release.toml` (`cli` / `desktop` / `library` modes, `update_ignore` + managed header) and a thin `.github/workflows/release.yml` delegating to `release-manual-reusable.yml@main` | Open-source repositories needing automated releases |
| `delta-release` | Track-agnostic incremental release infrastructure (`common` + `just`): `.pengj-templates/delta-release.toml`, `just delta-pack` / `delta-verify` recipes, and the `delta-release` skill | Open-source or private repositories shipping incremental delta updates |
| `auto-release` | Scheduled auto-release sentinel: `.pengj-templates/auto-release.toml` and `.github/workflows/scheduled-auto-release.yml`, routing public repos to `release.yml` and `ci-worker` private repos to `release-run.yml` | Repositories enabling unattended scheduled releases |
| `subrepo` | Sub-repository registry: machine-readable `.pengj-templates/subrepo.toml` (name, relative path, dependency mode, upstream branch, owns-a-workspace flag) plus `.pengj-templates/just/subrepo.just`; ships the `subrepo-sync` skill | Projects that consume external repositories (submodules, FetchContent, sibling directories) |
| `worktree` | Parallel worktrees **and** a shared build directory: `.pengj-templates/just/worktree.just` (`wt-target` / `wt-check` / `wt-fix` / `wt-create`), `CARGO_TARGET_DIR` derived per machine and injected by the build recipes, submodules filled in on creation; ships the `worktree` skill | Projects that run several git worktrees in parallel |
| `visual-delivery` | Declarative visual delivery & persistent galleries: `.github/visual-manifest.toml` (`single-board` / `hub-and-boards`, low-bandwidth WebP `<= 1 MiB` & H.264 MP4 `<= 4 MiB` rules, server-side `gate.yml` visual check); auto-wires `qa-accept` and the layer-owned `visual-boards` skill (`scripts/sync-visual-board.mjs`) | GUI / desktop repositories needing async visual acceptance and persistent visual boards |
| `unbound-ui` | Optional UI framework layer (explicit opt-in, never hard-wired into generic archetypes): ships `unbound-ui-design` and `unbound-ui-visual` semantic-tree capture skills on top of `visual-delivery` | Desktop repositories built on the `unbound-ui` framework |
| ... | Extend as needed (just add a directory + `layer.toml`) | ... |

Template files support minijinja placeholders (`{{ project_name }}`, `{{ project_slug }}`, `{{ year }}`).

## Project archetype presets (`--archetype` × `--visibility`)

Across the **17 universal atomic layers** (plus optional framework layers such as `unbound-ui`), Rust projects can be assembled in one shot by combining a first-class **Project Archetype Preset** with a **Visibility Track** (`public` / `private`) instead of hand-picking a static layer list. Every Rust archetype automatically includes the 6 base layers (`common, just, gate, ci, agent, vscode`) plus `worktree` and `bque` as standard defaults, records the archetype in `.pengj-templates/manifest.json` for downstream `doctor` drift checks, and still allows explicit overlay layers via `--layers` (or full custom `--layers` when `--archetype` is omitted):

| Archetype | `public` Track Layers | `private` Track Layers | Default Options |
| --- | --- | --- | --- |
| `rust-cli` | base + `worktree, bque, rust, rust-ci, release, auto-release` | base + `worktree, bque, rust, ci-worker, auto-release` | `desktop_app=false`, public: `release_mode="cli"` |
| `rust-lib-workspace` | base + `worktree, bque, rust-workspace, rust-ci, release` | base + `worktree, bque, rust-workspace, ci-worker` | `desktop_app=false`, public: `release_mode="library"` |
| `rust-desktop-app` | base + `worktree, bque, rust-workspace, visual-delivery, delta-release, rust-ci, release, auto-release` | base + `worktree, bque, rust-workspace, visual-delivery, delta-release, ci-worker, auto-release` | `desktop_app=true`, public: `release_mode="desktop"` (`unbound-ui` stays opt-in via `--layers unbound-ui`) |

### Rust compile, memory & test baselines

- **Cargo local config (`.cargo/config.toml`)**: manages `rust-lld` / `cc -fuse-ld=lld`, parallel frontend (`-Z threads=4`), large PDB pages (`/pdbpagesize:16384`), `embed-metadata = false`, and an **8 MiB Windows MSVC main-thread stack** (`/STACK:8388608`) to match Unix defaults.
- **Four-tier compile profiles (`Cargo.toml`)**:
  - `dev` & `test`: external dependencies share `opt-level = 2, debug = 0` so Cargo reuses one compiled dependency graph; single-crate `test` keeps `line-tables-only`, while multi-crate workspace `test` defaults to `debug = 0` to avoid the 4 GiB Windows PDB limit.
  - `release` (fast local build): workspace builds use `opt-level = 1, codegen-units = 32, lto = "off", incremental = true, debug = 0` while keeping third-party dependencies at `opt-level = 3`.
  - `rel-diag`: inherits `release` and restores `debug = "line-tables-only"` for local crash backtraces.
  - `dist` (production release): enables `opt-level = 3, lto = "thin", codegen-units = 16, incremental = false`; desktop archetypes keep `debug = "line-tables-only", strip = false` for separate symbol archiving, while lightweight CLIs default to `debug = 0, strip = true`.
- **Feature unification & test runner**: `rust-workspace` ships an `update_ignore`-protected `.config/hakari.toml` template with a managed header plus `just hakari` / `hakari-check` / `hakari-verify` recipes; `.config/nextest.toml` codifies `gpu-timing` mutex groups and headless Linux filter profiles (enabled out of the box for `rust-desktop-app`).

## Tech stack

- **Engine**: Rust (`crates/core`) — layer merge, rendering, diff and update logic; templates are loaded from a runtime directory (`PENGJ_TEMPLATES` > `templates/` in the current directory > `templates/` next to the executable > `templates/` two levels above the executable > platform data directory `pengj-templates/templates/`)
- **MCP installer**: Rust (`crates/mcp`) — recipe catalog, client adapters and real handshake checks; machine-level (cross-project) configuration
- **Repository bootstrap**: Rust (`crates/core/src/repo.rs`, CLI entry `repo init/status`) — agent-client workspace links, repo-level Git config and submodule fill; called by `just doctor --fix` and independent of template layers
- **Commit gate**: Rust (`crates/gate`) — conventional-commit validation, code language guard, staged-file rustfmt; zero third-party dependencies, now an internal library reached only through `pengj-templates-cli gate`
- **CLI**: clap (`crates/cli`, command `pengj-templates-cli`), the single entry point of the whole repository; built-in `doctor`, `repo` and `gate` subcommands

## Usage

### One-liner install (recommended)

One command on a fresh machine installs the **template CLI + commit gate** (the same binary) — there is no separate `gate` to install:

```powershell
irm https://github.com/pengjiaxusz/pengj-templates/releases/latest/download/install.ps1 | iex   # Windows
```

```bash
curl -fsSL https://github.com/pengjiaxusz/pengj-templates/releases/latest/download/install.sh | sh   # Linux / macOS
```

The installer pulls the bundle matching your "os-arch" from the latest Release (the `pengj-templates-cli.exe` executable plus the accompanying `templates/` tree), drops it into the platform data directory (Windows `%LOCALAPPDATA%\pengj-templates`, Unix `${XDG_DATA_HOME:-~/.local/share}/pengj-templates`) and puts `bin/` on `PATH`. The installer is a standalone script rather than a rendered template, so its messages follow the **system language**: Chinese on a Chinese UI / locale (`zh-*`), English otherwise. (The generated project is a separate matter — its language follows `--repo-lang`.) Once installed:

```bash
pengj-templates-cli --version
pengj-templates-cli gate --help          # the gate ships with the CLI
pengj-templates-cli create my-app --layers rust
```

> An older install is replaced in place; the template tree and the binary are upgraded together, so you never end up with a new CLI against stale templates. To point at a different template root temporarily, set the `PENGJ_TEMPLATES` environment variable.

Upgrading later does not need the installer again:

```bash
pengj-templates-cli self update                            # latest release; binary + templates replaced together
pengj-templates-cli self update --version 0.79.0 --force   # roll back to a pinned version
pengj-templates-cli self update --from-source --dry-run    # preview where a local build would land
pengj-templates-cli self update --from-source              # inside the repo: cargo build --release, then install
```

`self update` replaces **the program installed on this machine**; the managed artifacts inside a project are a separate layer — run `pengj-templates-cli update --dir .` in that project to follow. Other copies on `PATH` (scoop, `~/.cargo/bin`, …) are refreshed too, so "upgraded but the command still runs the old version" cannot happen.

### CLI

The examples below use `cargo run` (development mode). If you installed the CLI, just write `pengj-templates-cli`.

> The CLI's own messages are written in Chinese by design (they follow the `repo_lang=zh` axis of this repository). The generated project is language-neutral: `--repo-lang en` makes every generated file, log line, commit message, and CI workflow English.

```bash
cargo run -p pengj-templates-cli -- list-layers                          # list all available atomic layers
cargo run -p pengj-templates-cli -- list-archetypes                      # list Rust project archetype presets (add --json for scripts)
cargo run -p pengj-templates-cli -- create my-app --archetype rust-cli --visibility public
cargo run -p pengj-templates-cli -- create my-desktop --archetype rust-desktop-app --visibility public --layers unbound-ui,subrepo
cargo run -p pengj-templates-cli -- create my-app --layers rust          # explicit custom layers without an archetype
cargo run -p pengj-templates-cli -- create my-app --archetype rust-cli --visibility public --repo-lang en  # all-English project: zero Han characters
cargo run -p pengj-templates-cli -- adopt --dir ./my-app --archetype rust-lib-workspace --visibility public
cargo run -p pengj-templates-cli -- update --dir ./my-app                # sync template updates
cargo run -p pengj-templates-cli -- add-layer --dir ./my-app --layers just,bque  # add layers to an existing project
cargo run -p pengj-templates-cli -- audit --dir ./my-app                 # audit half-wired setups and managed-block drift
cargo run -p pengj-templates-cli -- check-lang --dir ./my-app           # audit docs follow the language axis (en: no Han; zh: Chinese copy)
cargo run -p pengj-templates-cli -- doctor --dir ./my-app               # environment, archetype missing-layer & Cargo baseline drift check (add --fix to repair safely)
cargo run -p pengj-templates-cli -- repo status --dir ./my-app          # check workspace links, Git config and submodules
cargo run -p pengj-templates-cli -- repo init --dir ./my-app            # create missing workspace links (idempotent, never overwrites)
cargo run -p pengj-templates-cli -- subrepo list --dir ./my-app         # render the machine-readable subrepo registry as a list
cargo run -p pengj-templates-cli -- subrepo check --dir ./my-app        # subrepo health check (exit 0 pass / 1 fail / 2 warnings only)
cargo run -p pengj-templates-cli -- migration check --dir ./my-app      # check downstream dependency migration watermarks (exit 0 pass / 1 fail / 2 warnings only)
cargo run -p pengj-templates-cli -- worktree target-dir --dir ./my-app  # print the shared build directory derived for this machine
cargo run -p pengj-templates-cli -- worktree check --dir ./my-app --fix # verify (and create) the shared build directory
cargo run -p pengj-templates-cli -- worktree create feature-a --dir ./my-app  # new worktree: branch + sibling dir + shared build dir + submodules
cargo run -p pengj-templates-cli -- check-update                       # is there a newer CLI release?
```

**just / bque assembly**: the root `justfile` is produced by the `just` layer; its framework area lives in the `# PENGJ_TEMPLATE_START/END` managed block (`set shell`, `default`, conditional `import` per layer), while the project-owned area outside the block belongs to the user and `update` only replaces the block. The `gate` / `rust` / `rust-workspace` / `subrepo` / `worktree` layers produce `.pengj-templates/just/gate.just`, `rust.just`, `rust-workspace.just`, `subrepo.just` and `worktree.just` and depend on `just`; the `bque` layer intentionally produces no recipe — it only declares the queue (skill + doctor probe), because a `just` wrapper can forward the command but never bque's own `--cwd` / `--observer` / `--priority`, so heavy commands call `bque run -- <cmd>` straight from project recipes. `options["just_recipes"] = "none"` turns off the language recipe imports so that older projects with a custom orchestration only pick up the queueing infrastructure. Selecting a layer also pulls in the skills it declares in `layer.toml` (`skills = [...]`), so a layer never lands without its documentation: `just` → `write-just`, `bque` → `bque`, `subrepo` → `subrepo-sync`, `worktree` → `worktree`, `visual-delivery` → `qa-accept` + `visual-boards`; `audit` flags projects that are half-wired or missing the justfile managed block. bque is a Windows global lock; on Unix and in CI the same recipes run straight through. See [`templates/README.md`](templates/README.md).

**Subrepos and worktrees**: the `subrepo` layer ships one machine-readable registry (`.pengj-templates/subrepo.toml`, managed doc block + project-owned `[[subrepo]]` entries) that the skill, the recipes and the health check all read, so they can never disagree about which external repositories exist. The `worktree` layer injects `CARGO_TARGET_DIR` into the build recipes, pointing at a directory derived per machine (platform data dir + a hash of the repository's git common-dir) — one derivation, read by both the recipes and `just wt-check`. Only intermediate artifacts are shared: final binaries keep a fixed path inside that directory, so parallel worktrees overwrite each other and isolating run artifacts stays the project's job. Neither layer writes `target-dir` into `.cargo/config.toml` on purpose: that file is merged structurally, and a duplicate table header would make the whole file skip writing.

`create` options for Rust (only effective with the `rust` / `rust-workspace` layers): `--edition 2015|2018|2021|2024` (default `2024`), `--channel stable|beta|nightly|<version>` (default `nightly-2026-12-15`), `--sccache` to enable the compile cache (off by default), `--no-lld` to disable the lld linker, `--chinese` to enable Chinese programming (allows Chinese identifiers, disables the related naming lints). The choices (including the chosen `archetype` and `visibility`) are frozen into `.pengj-templates/manifest.json` at generation time, and `update` re-renders with the options each project recorded back then.

Options for the `agent` layer (only effective when the agent layer is selected): `--skills git-workflow,caveman,grill-me,write-docs,template-sync,subrepo-sync,write-a-skill` selects which skills to generate (comma separated, all of them by default), `--repo-lang zh|en` picks the unified primary repository language (default zh, driving docs, commit subjects, and the CI workflow language gate; legacy `--skill-lang`/`--no-commit-zh` remain accepted for compatibility), and `--commit-and-push` asks the agent to commit and push to the remote whenever a phase of work finishes (off by default). `dagu`, `mcp-bootstrap`, `patch-handoff`, `six-thinking-hats`, and `verify-routing` are baseline skills: they are always included whenever the agent layer is present (unless an explicitly empty skill list is passed), so a project always ships remote verification/Dagu routing, MCP validation, offline patch handoff, and the Six Thinking Hats multi-perspective advisory board. Skills are generated to `.agents/skills/<name>/SKILL.md`: `go` (fully autonomous end-to-end orchestrator from pain point to merged default branch and downstream repo cascade), `repo-create` (archetype-first repository creation & bootstrap guide powered by `scripts/create-repo.py`), `six-thinking-hats` (Edward de Bono parallel-thinking advisory board with flexible real-user/specialist personas and live GitHub Issue meeting room), `git-workflow` (conventional commits and branch syncing), `template-sync` (template sync / adoption), `subrepo-sync` (subrepository sync and upgrade), `dependency-migrate` (domain-agnostic cross-repo migration ledger engine covering `submodule`, `cargo-git`, and `release-pin` upstreams), `bque` (build queueing), `write-just` (authoring justfile and `.just` layer recipes, keeping heavy commands under bque; auto-injected with the `just` layer), `caveman` (ultra-compressed communication), `grill-me` / `grilling` (design grilling), `write-docs` (general documentation writing and updates, rules decided by the project itself), `write-a-skill` (adding a skill), `patch-handoff` (verifying and landing an offline patch handoff package: replay with `git am`, repair, fold fixes back, normalize authorship, push, push the issues the package carries up to GitHub and keep the patch-to-issue mapping, close each mapped ticket out after landing, then delete the unpacked temp content; the bundled `issue-pull.ps1` / `issue-push.ps1` also export a backlog to a portable Markdown bundle or push issue files back with sub-issue and blocked-by wiring), `mcp-bootstrap` (in-project MCP install and handshake validation), plus the imported `engineering` (20 skills: `tdd`, `code-review`, `codebase-design`, `diagnosing-bugs`, `domain-modeling`, `grill-with-docs`, `implement`, `implement-spec`, `improve-codebase-architecture`, `pr`, `prototype`, `research`, `retro`, `setup-matt-pocock-skills`, `to-spec`, `to-tickets`, `triage`, `wayfinder`, `wizard`, `ask-matt`) and `productivity` (`grilling`, `handoff`, `teach`, `to-questionnaire`, `wait-what`, `writing-for-agents`) suites — adding a skill only requires a new directory under `templates/agent/.agents/skills/` (layer-specific skills may also live under their own layer, e.g. `templates/worktree/.agents/skills/worktree/` or `templates/visual-delivery/.agents/skills/visual-boards/` with its pure-ASCII `scripts/sync-visual-board.mjs` sync helper for full-expanded WebP/H.264 MP4 galleries and 6-point Capture-as-QA gates, so they only ship when that layer is selected). When the template drops a skill, the leftover skill names in an existing project's manifest are cleaned up during `update` / `add-layer` (a `[清理]` line is printed), so the manifest never drifts from what is actually on disk. Two language options remain orthogonal: **Chinese programming** (code identifiers, `chinese_programming`) and **repository primary language** (`repo_lang`, unifying comments, error messages, logs, skill docs, commit subject language, and the CI workflow language gate `gate check-ci-lang`); skill scripts are always English and have no option. A fully English project only needs `--repo-lang en`, after which every generated text file contains zero Chinese characters (covered by an end-to-end test).

**Skill extension**: every skill = managed framework + project-owned area. Inside the `PENGJ_TEMPLATE_START/END` block of `SKILL.md` sits the template framework (replaced in place on `update`); everything outside belongs to the project and is never overwritten — the definitions of pre-commit checks, domain decision tables and red lines all live outside the block, and the form of the executable gate (a script in any language / a task runner / a plain checklist) is decided by the project and declared outside the block; the framework prescribes no implementation. Fully custom legacy skills are taken over automatically when adopted: the template page (including the description) replaces them outright and the original body moves down into a "takeover transition zone" for the user to merge.

### Update notices (the CLI's own version)

The CLI checks GitHub for a newer release at most once a day and, when there is one, prints the upgrade command `pengj-templates-cli self update` after the command finishes — the binary and the template tree are replaced together, never "new CLI, stale templates". The notice only appears when stderr is a terminal, so CI and pipelines stay quiet; `--no-update-check` / `PENGJ_NO_UPDATE_CHECK=1` turns it off entirely.

```bash
pengj-templates-cli check-update          # check now (blocking); the exit code never depends on the answer
pengj-templates-cli check-update --json   # for scripts: current / latest / updateAvailable
```

- **Never slows a command down**: startup only reads a local cache file. When a check is actually due, the work is handed to a detached hidden child process (`__update-check`); the parent carries on immediately, the child holds no terminal, outlives the parent, and writes the result into `update-check.json` (Windows `%LOCALAPPDATA%\pengj-templates\`, Unix `${XDG_DATA_HOME:-~/.local/share}/pengj-templates/`) for the next run to report.
- **Never nags**: the network check runs once every 24 hours by default (`PENGJ_UPDATE_CHECK_INTERVAL=3600` / `12h` / `1d`, or `off`), and the notice itself appears at most once a day; a version newer than the one already announced is reported immediately.
- **Stays quiet**: the notice goes to stderr and only when stderr is a terminal — pipes, scripts and AI agents see no noise; `gate` runs inside git hooks and never checks; `CI` environments are skipped automatically.
- **Turn it off**: `--no-update-check` (a global flag) or `PENGJ_NO_UPDATE_CHECK=1`.
- **Point it elsewhere**: `PENGJ_UPDATE_API` overrides the query URL with a mirror or a self-hosted endpoint returning GitHub-shaped `releases/latest` JSON.

### MCP install and doctor (`mcp` subcommand)

Templates manage "the files inside a repository"; MCP manages "each client's configuration on the machine" — the same MCP server usually has to be registered once per editor and CLI, and many clients only support global configuration. The `mcp` subcommand is the entry point for that layer: one recipe, written to every client.

```bash
cargo run -p pengj-templates-cli -- mcp list                      # recipes + local install state
cargo run -p pengj-templates-cli -- mcp add renderdoc --dry-run    # rehearsal: print the plan only
cargo run -p pengj-templates-cli -- mcp add renderdoc              # install the payload and register with every client
cargo run -p pengj-templates-cli -- mcp add renderdoc --clients workbuddy,opencode
cargo run -p pengj-templates-cli -- mcp add renderdoc --with-side --enable-app   # extensions are shallow-cloned into the managed cache
cargo run -p pengj-templates-cli -- mcp add renderdoc --with-side --source-root <existing checkout>
cargo run -p pengj-templates-cli -- mcp doctor                     # static dead-link scan + real stdio handshake
cargo run -p pengj-templates-cli -- mcp doctor --fix               # clean up dead links in place
cargo run -p pengj-templates-cli -- mcp print renderdoc --client trae   # emit a snippet for manual pasting
cargo run -p pengj-templates-cli -- mcp remove renderdoc [--purge]      # unregister / also drop payload and source cache
```

Built-in client adapters (the values accepted by `--clients`):

| id | Config location | Structural difference |
|----|-----------------|-----------------------|
| `workbuddy` | `~/.workbuddy/mcp.json` | `mcpServers`; you have to click "trust" once in the GUI afterwards |
| `opencode` | `~/.config/opencode/opencode.json` | `mcp.servers`; `command` is an **array** |
| `claude-code` | `~/.claude.json` | top-level `mcpServers` (the file holds a lot of unrelated state, kept as is) |
| `agy` | `~/.gemini/config/mcp_config.json` | `mcpServers`; remote uses `serverUrl` (`url` is not supported) |
| `trae` | `%APPDATA%\Trae CN\User\mcp.json` | `mcpServers`; `command` **must not contain spaces** |

Key points:

- **Back up before writing, keep unknown keys, stay idempotent**: only the target entry changes, other fields and key order stay untouched; a `.pengj-mcp.bak` is left behind before the first rewrite; running it again produces no change.
- **Commands are written as absolute paths**: GUI clients often spawn subprocesses with an incomplete PATH and a bare command name then fails; `add` resolves the path to an absolute one before writing.
- **Registered ≠ effective**: most clients need a restart or a confirmation click, so `add` lists every "manual action pending" and `doctor` rechecks afterwards.
- **Recipes can be externalized**: the built-in recipes are compiled into the binary, and `~/.pengj-mcp/catalog/*.toml` (or `PENGJ_MCP_CATALOG`) overrides them by name, so changing a recipe needs no recompilation. See `crates/mcp/catalog/renderdoc.toml` for the recipe fields.
- **Only three on-disk locations**: the payload lives in the `uv tool` install directory (`uv tool uninstall` removes it), source caches live in `~/.pengj-mcp/src/<name>` (only needed for projects whose "wheels do not ship side artifacts"; `remove --purge` deletes them too), and state lives in `~/.pengj-mcp/manifest.json`; nothing is written into the working directory and no temporary venv is created.
- **Installed state**: `~/.pengj-mcp/manifest.json` records where the payload came from and which clients were written, and `remove` / `doctor` use it to decide.

## CI / Release
- **CI** (`.github/workflows/ci.yml`):
  - Changes to Rust / templates / build configuration → `cargo fmt --check`, `clippy -D warnings`, build, `cargo test --workspace`; a documentation-only change skips the whole job.
  - **Documentation-only changes are skipped automatically** (root `*.md`, `docs/**`, `.agents/**`), so they cost no CI quota; consecutive pushes on the same branch/PR cancel the previous unfinished run.
  - Caching: the Rust build cache (rust-cache, failures included).
- **Dual-Track Release & Reusable Pipeline** (`.github/workflows/release.yml` → `.github/workflows/release-manual-reusable.yml` for open-source repos; `.pengj-templates/ci-worker.toml` → `release-run.yml` for private repos):
  - Open-source repositories using the `release` layer declare `.pengj-templates/release.toml` (`cli` / `desktop` / `library` modes) and delegate to `release-manual-reusable.yml@main` via a thin `.github/workflows/release.yml` shell; private repositories remain 100% backward-compatible on the `ci-worker` proxy track; both tracks share `delta-release` and `auto-release`.
  - Releases are triggered via `workflow_dispatch` with an explicit `tag_name` (or scheduled sentinel `auto-release`, no Release PRs); tags containing `-` (or `prerelease: true`) are automatically marked as GitHub **Prerelease**.
  - **Cross-platform matrix, post-build smoke tests & multi-track packaging**: builds Windows x64/arm64, Linux x86_64/arm64, and macOS arm64/x86_64, supports post-build smoke verification, produces versioned portable bundles (`<prefix>_<version>_<os>-<arch>_portable.{zip,tar.gz}`), fixed-name alias archives, installers via `package_cmd` / `extra_asset_globs`, curated release notes, and `SHA256SUMS.txt` (plus lightweight semantic tag/registry flow for `library` mode).
  - **Separate debug symbol archiving**: when enabled (default for desktop `[profile.dist]` with `debug = "line-tables-only"` and `strip = false`), debug symbols (`.pdb` / `.dwp` / `.dSYM`) are collected into standalone symbol archive artifacts uploaded to the Release and are strictly excluded from end-user portable bundles and installers.
  - **Draft → Preview → Latest lifecycle & Dry-Run**: non-`dry_run` runs always create a `--draft` Release first (never publishing an empty shell); once each platform finishes uploading primary + delta assets, it idempotently promotes the release to Preview (`--draft=false --prerelease`) for immediate Preview-channel updates; after all platforms succeed and `SHA256SUMS.txt` is uploaded, `finalize-release` promotes it to Latest (`--prerelease=false --latest`). Optional `draft: true` keeps it as a draft; optional `dry_run: true` skips remote Tags/Releases and uploads a dry-run artifact (`release-dry-run-<tag>`).
  - **Optional Delta Manifests (`delta_enabled: true`, default `false`)**: uses `tools/release_delta.py` and `pengj-updater pack-manifest` / `verify-manifest` with a sliding window (`delta_window`, default `K=3`) to emit `update-manifest-<target>.json`, `.pjdelta`, and `.pjlz` assets alongside `SHA256SUMS.txt`.

`src/main.rs` of the `rust` layer is on the `update_ignore` blacklist: it is written on the first generation only and belongs to the user afterwards, so template updates skip it (no overwrite, no conflict, no deletion report). If the template holds other "seed files that later belong to the user", list them in the `update_ignore` of the corresponding `layer.toml`. The blacklist freezes **values, not prose**: the `PENGJ_TEMPLATE_START/END` doc block inside such a file is still refreshed from the template (replaced in place when present, prepended and flagged `needs_review` for block-less legacy files), because documentation frozen in the user's hands cannot follow a semantic change — it just keeps misinforming. A blacklisted file with no managed block stays frozen end to end.

`.cargo/config.toml` goes through **structured managed merging in TOML**: tables inside the managed block are unioned with the user's configuration at table level and de-duplicated at key level — an equivalent key the user already has is de-duplicated automatically (avoiding duplicate table definitions that break cargo), and tables the template adds enter the managed block; a different value for the same key, or the need to add a new key into a table the user already has, is reported as a conflict and the write is skipped so you can align it by hand and rerun. Text files (AGENTS.md, skill SKILL.md) go through **managed-block injection**: if the file on disk already has a managed block it is replaced in place; a legacy file without one gets the block appended at the end and is counted in `needs_review` to prompt a human review. The blacklist of files is declared with `update_ignore` in `layer.toml` — `.pengj-templates/gate.toml` of the `gate` layer is on that blacklist: after the first generation it belongs to the project and template updates skip it, so your scope whitelist is never overwritten (only the doc block at the top of the file is refreshed — the three-state scope policy introduced in 0.67 is documented there). When an update crosses a breaking change, the notes from `crates/core/src/migrations.rs` for the version range are printed as migration hints, so you never have to dig through the CHANGELOG.

The template configuration for `.vscode/settings.json` is merged into the `settings` node of the workspace file when the project root already has a `*.code-workspace` file (no separate settings file is created); only when there is no workspace file are `.vscode/settings.json` created / maintained.

Using the gate layer: the gate is a pure Rust implementation with no Node dependency, and it now lives inside `pengj-templates-cli` — installing one binary gives you the template engine, the MCP installer and the commit gate at the same time. After generating a project, run `git init` first, then run `just doctor --fix` once (or `pengj-templates-cli doctor --fix` without just; `pengj-templates-cli gate hooks install` to activate hooks alone) — it checks the toolchain and points `core.hooksPath` at `.githooks` in-process. The installers no longer write a global hook path. There is one implementation only: without the CLI the hooks block the commit and print the install command, so there is no local fallback rule set. The gate layer implies the `ci` layer, which runs the same binary. `core.hooksPath` lives in `.git/config` and never travels with a clone, so run the doctor once after a fresh clone too.

Scope policy: an absent `commit.scopes` key or an empty list now **rejects every `(scope)`** (fail-closed); the old "empty means accept any" behaviour is gone. Set `commit.scopes = ["*"]` to accept any scope, or list crate names to pin a whitelist. Existing projects generated before this change carry `commit.scopes = []` and will start rejecting scoped headers once the CLI is upgraded — add `["*"]` to `.pengj-templates/gate.toml` to restore the old behaviour.

The hooks do one thing: locate the CLI and hand over (`pengj-templates-cli gate hook pre-commit` / `gate hook commit-msg <msgfile>` / `gate hook pre-push`); when the CLI is missing they block the commit or the push and print the install command. `pre-push` exists because `git am`, `git cherry-pick` and `git rebase` fire neither `pre-commit` nor `commit-msg` — only `git commit` does — so a patch series would reach CI with no formatting or language check at all: the push-time stage runs `cargo fmt --check`, the language guard over the whole tree, and every command listed in `prepush.commands`. The template ships no fallback script, so local and CI always run the same rule set. The old multi-level probing (the `$PENGJ_GATE` environment variable, the standalone `gate` binary and the repository-URL branch) and the shell fallback are both gone.

### Without the CLI

The gate has a single implementation — the rules live in `pengj-templates-cli` and the template ships no second script. So without the CLI:

- **Locally**: `commit-msg`, `pre-commit` and `pre-push` block the commit or the push and exit with the install command — no pass-through, and no weaker shell rule set standing in.
- **On the server**: the `gate` job of the `ci` layer runs the same binary, and `.github/rulesets/gate.json` makes it a required status check, so a pull request still cannot land. When a run fails the workflow writes an actionable summary into `GITHUB_STEP_SUMMARY`, so the pull request page says what to change.

To install the CLI: `irm https://github.com/pengjiaxusz/pengj-templates/releases/latest/download/install.ps1 | iex` on Windows, `curl -fsSL https://github.com/pengjiaxusz/pengj-templates/releases/latest/download/install.sh | sh` on Unix. Once installed, run `just doctor --fix` (or `pengj-templates-cli doctor --fix` / `pengj-templates-cli gate hooks install`) to point `core.hooksPath` at `.githooks` and record the executable bit in-process.

The environment check itself is built into `pengj-templates-cli doctor` (`--dir`, `--fix`, `--lang zh|en`, `--json`): it checks only the tools and capabilities the selected layers use (including `cargo-hakari` for workspace/desktop archetypes), detects missing archetype layers with one-command `add-layer` hints, and audits `Cargo.toml` four-tier profile baseline drift with additive-only `--fix` repair that never overwrites user-defined hotspot overrides, custom test groups, or private proxy configs. Add project-specific checks by dropping `*.sh` (Unix) or `*.ps1` (Windows) into `.pengj-templates/scripts/doctor.d/`; a non-zero exit is reported as a failure, and `--fix` sets `DOCTOR_FIX=1` so a custom check can repair its own tool.

The ruleset takes effect after a maintainer applies it once:

```bash
gh api -X POST "repos/$(gh repo view --json nameWithOwner -q .nameWithOwner)/rulesets" \
  --input .github/rulesets/gate.json
```

It makes `gate` a required status check on the default branch, so a red pull request cannot be merged — the CI turns from a reference into a gate.

A private repository on the free plan cannot get that: GitHub asks for GitHub Pro before it enables rulesets or branch protection. The CI still goes red, it just cannot block a merge — `.github/rulesets/gate.json` stays in the repository, ready to be applied with one command once the plan is upgraded or the repository goes public.

`.pengj-templates/gate.toml` is the gate's single configuration surface, a flat TOML subset: `repo_lang` (`zh`/`en`, driving commit subject language and the CI workflow language gate `check-ci-lang`; legacy `commit.subject_lang` remains supported as fallback, and legacy `mode` / `lang.*` / `disabled = ["lang-guard"]` are tolerated and ignored), `commit.types` (type whitelist), `commit.scopes` (three-state scope policy: `["*"]` recommended default with format validation, `[]`/absent rejects all scopes, or an explicit whitelist), `commit.subject_min_han` (minimum number of Han characters in a Chinese subject), `commit.max_header` (maximum header length), `comment.allow_files` (path exemptions for `gate check-comments`), `project.disabled` (the checks the project opts out of), and optional `[migration]` (`watch_paths` / `doc_dir`, enforced alongside downstream `.pengj-templates/migrations.toml` watermarks via `pengj-templates-cli gate check-migration` in `pre-push` and `gate.yml`).

The forbidden-comment guard (`pengj-templates-cli gate check-comments`, also run in `pre-push`, `gate audit`, and CI) scans Rust source files across the repository and rejects explanatory/doc comments (`//`, `/* */`, `///`, `//!`), allowing only four whitelisted markers (`// SAFETY:` with same-indent `//` continuations, `// ui-copy-ok:`, `// PENGJ_TEMPLATE_START` / `// PENGJ_TEMPLATE_END`, and `// SPDX-License-Identifier:`). The full audit runs `just gate-check` (or `pengj-templates-cli gate check`).

Generating a project writes the `.pengj-templates/manifest.json` manifest (recording the layers and the hashes of the template-managed files), and `update` uses it to touch only the template-managed files: files that were not changed locally are overwritten, changed ones are reported as conflicts and skipped, files with managed blocks get a block-level merge (structured TOML merge / text managed-block injection), and newly added template files are created. The report lists the merged results worth a human review under `needs_review`.

## Root layout of a generated project

Template output is kept in one directory; the root only carries what has to live there:

| Root entry | Owner |
|---|---|
| `justfile` | the `just` layer (just only reads a root `justfile`, so it cannot move) |
| `.pengj-templates/manifest.json` | the manifest the engine writes: layers, options, hashes of template-managed files |
| `.pengj-templates/gate.toml` | the gate config from the `gate` layer (listed in `update_ignore`: its values belong to the project) |
| `.pengj-templates/scripts/doctor.d/` | the `common` layer's custom environment-check extension point (run by `pengj-templates-cli doctor`) |
| `.pengj-templates/just/*.just` | recipe modules from `gate` / `rust` / `rust-workspace` / `subrepo` / `worktree` / `delta-release` / `release.just`, conditionally imported by the root `justfile` |
| `.pengj-templates/release.toml` | the `release` layer's declarative open-source release manifest (`update_ignore`: managed doc block + project-owned values) |
| `.pengj-templates/delta-release.toml` | the `delta-release` layer's track-agnostic incremental update manifest (`update_ignore`: managed doc block + project-owned values) |
| `.pengj-templates/auto-release.toml` | the `auto-release` layer's scheduled release sentinel config (`update_ignore`: managed doc block + project-owned values) |
| `.pengj-templates/ci-worker.toml` | the `ci-worker` layer's private-repo proxy CI manifest (`update_ignore`: managed doc block + project-owned values) |
| `.pengj-templates/subrepo.toml` | the `subrepo` layer's machine-readable registry (managed doc block + project-owned entries) |
| `.pengj-templates/migrations.toml` | the `agent` layer's downstream dependency migration watermark config (`update_ignore`: managed doc block + project-owned `[[upstream]]` entries) |
| `.githooks/` | the `gate` layer's git hooks, the target of `core.hooksPath` |

Everything under `.pengj-templates/` is template-managed: editing it by hand means editing the template (`update` overwrites it from the template, except the values inside `gate.toml`). The root `scripts/` and `just/` are therefore free for the project's own files.

## Directory layout

```
crates/
├── core/         # Engine: layer discovery, dependency ordering, merged rendering, generate/update, manifest
├── cli/          # CLI (pengj-templates-cli, with the built-in gate subcommand)
├── mcp/          # MCP install and doctor: recipe catalog, client adapters, handshake validation
└── gate/         # Commit gate internal library (pengj-gate, called only by the CLI)
templates/        # Layer templates (common/ gate/ rust/ ...), loaded at runtime
tools/            # One-liner installers (install.ps1 / install.sh), shipped with the Release
```

## Development

```bash
just gate-hooks       # activate the commit hooks (once per clone)
just check            # full Rust compile check
just ci               # format check + compile + clippy + tests
```

> On Linux the repository's `.cargo/config.toml` routes the `linux-gnu` link through `cc -fuse-ld=lld`, so `lld` has to be installed (`apt install lld`); otherwise the build stops with `linker 'lld' not found`. Going through the compiler driver is deliberate: bare `lld` carries no default library search paths and fails to find `-lgcc_s` / `-lc`.

### What this repository is made of

This repository is a **pure Rust workspace** with no Node ecosystem dependency at all: no `package.json`, no `pnpm-lock.yaml`, no front-end build chain.

| Directory | Purpose |
|---|---|
| `crates/core` | Template engine: layer discovery, dependency ordering, merged rendering, generate/update, manifest |
| `crates/cli` | Command-line entry point `pengj-templates-cli` (with the `gate` subcommand) |
| `crates/mcp` | MCP install and doctor |
| `crates/gate` | Commit gate internal library `pengj-gate` (zero third-party dependencies, called only by the CLI) |
| `templates/` | Layer template directory, loaded at runtime |

The commit gate is implemented in `crates/gate` (Rust, no Node dependency) and is now an internal library inside the CLI, reachable only through `pengj-templates-cli gate ...`: generated projects activate the hooks with `just doctor --fix`, the rules live in `.pengj-templates/gate.toml`, and `just gate` forwards any gate subcommand (`check` / `commit-msg` / `fmt` / `hooks install` / `selftest`).

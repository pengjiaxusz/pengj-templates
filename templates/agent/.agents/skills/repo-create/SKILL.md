---
name: repo-create
description: >-
{% if options["repo_lang"] == "en" %}
  Guided workflow for creating and bootstrapping a brand-new GitHub repository with pengj-templates. Automatically walks through owner/org, repo name, visibility, tech stack layers (defaulting to Rust nightly + edition 2024 + cargo-nextest), language conventions, full CI, GitHub Issues + auto-delete head branches on merge, Matt Pocock engineering skills setup, and a clean initial entrypoint, then executes the bundled creation script.
  Triggers: repo-create, create repo, new repo, new project, bootstrap repo, init repo, scaffold repo, create github repository.
{% else %}
  基于 pengj-templates 的新仓库创建与初始化引导技能（自动触发）。按推荐默认值逐步确认或直接应用：归属账号/组织、仓库命名、开源/私有可见性、技术栈与模板层（Rust 默认 nightly + edition 2024 + cargo-nextest）、代码/注释/提交语言规范、全套 CI、GitHub Issues 与合并后自动删除分支、Matt Pocock 工程技能环境（setup-matt-pocock-skills）以及干净的初始空白代码态，并调用内置脚本一键建仓与推送。
  Triggers: repo-create, 建仓库, 新建仓库, 创建仓库, 开一个项目, 开个新项目, 新建项目, 初始化仓库, 建个仓库, create repo, new repo, bootstrap repo.
{% endif %}
---

<!-- PENGJ_TEMPLATE_START -->
{% if options["repo_lang"] == "en" %}
# Repository Creation & Bootstrap Guide (`repo-create`)

Guide the user through creating a clean, CI-ready GitHub repository powered by `pengj-templates`, recommending sensible defaults so the user can accept with minimal friction or override any axis.

## 1. Guided Configuration Checklist (with Recommended Defaults)

Before creating the repository, confirm any unspecified items (skip items the user already stated explicitly):

| Dimension | Recommended Default | Common Alternatives |
| :--- | :--- | :--- |
| **Owner / Org** | Ask or infer from context (personal account vs organization) | Organization (e.g. `unbound-ui`, `DuntingProject`, `ChahuProject`) or personal |
| **Repository Name** | `kebab-case` lowercase slug | Any valid GitHub repo name |
| **Visibility** | `public` for open-source libraries/tools; `private` for closed apps | `public` / `private` (auto-adds `ci-worker` layer, registers in `<owner>/ci-worker` `TARGET_REPOS`, removes all local `.github/workflows/*.yml` while keeping `test-partitions.toml` & `ci-worker.toml`) |
| **Tech Stack & Layers** | Pure Rust single-crate: `common,just,gate,ci,agent,rust,rust-ci,vscode` | Multi-crate: swap `rust` -> `rust-workspace`; private repo: add `ci-worker` |
| **Rust Toolchain & Tests** | `nightly` + `edition = "2024"` + `cargo-nextest` (mandatory) | `stable` or pinned version if explicitly required |
| **Language Conventions** | English code + Chinese comments + Chinese commits (`--skill-lang zh --commit-zh`) | Chinese programming (`--chinese`); Full English (`--skill-lang en --no-commit-zh`) |
| **GitHub Repo Settings** | `has_issues = true`, `delete_branch_on_merge = true` | Customize per team policy |
| **Matt Pocock Setup** | Enabled by default: GitHub Issues tracker + managed issue/triage labels (`spec`, `ticket:*`, `wayfinder:*`, `bug`, `needs-triage`, `needs-info`, `ready-for-human`) + `GLOSSARY.md` + `docs/adr/` + `## Agent skills` in `AGENTS.md` | Local Markdown tracker or skip |
| **Initial Code State** | Clean blank state printing `hello pengj-templates` with 1 passing unit test | Custom starter template |

## 2. One-Command Bootstrap Script

Use the bundled cross-platform Python 3 script (`.agents/skills/repo-create/scripts/create-repo.py`). It uses only the Python standard library and works with either `gh` CLI or `GH_TOKEN` / `~/.config/gh_token`:

```bash
python3 .agents/skills/repo-create/scripts/create-repo.py \
  --owner <org-or-user> \
  --name <repo-name> \
  --visibility public \
  --layers common,just,gate,ci,agent,rust,rust-ci,vscode \
  --edition 2024 \
  --channel nightly \
  --skill-lang zh \
  --matt-setup \
  --delete-branch-on-merge \
  --blank-hello \
  --push
```

Key flags:
- `--workspace`: Use `rust-workspace` instead of single-crate `rust` when `--layers` is omitted.
- `--chinese`: Enable Chinese programming (`non_ascii_idents` / `non_ascii_literal` allowlists + `mode = "chinese"` in `gate.toml`).
- `--no-commit-zh`: Require English commit subjects instead of Chinese.
- `--output <parent-dir>`: Local parent directory where `<repo-name>` will be scaffolded (default: current directory).
- `--templates-dir <dir>`: Explicit path to `pengj-templates/templates` when running from source.
- `--cli <path>`: Explicit path to `pengj-templates-cli` binary.
- `--no-ci-worker` / `--ci-worker-repo <owner/repo>` / `--keep-local-workflows` (alias `--keep-local-gate`): Control automatic `ci-worker` onboarding for private repos (by default `--visibility private` appends `ci-worker`, registers `<owner>/<name>` in `<owner>/ci-worker` variable `TARGET_REPOS`, and removes all local `.github/workflows/*.yml` to avoid private Actions minute burn).
- `--register-ci-worker-only`: For existing private repositories (e.g. after running `pengj-templates-cli apply`), skip repo creation/scaffolding and directly register `<owner>/<name>` in `<owner>/ci-worker` variable `TARGET_REPOS`.
- `--dry-run`: Preview every step and planned command without creating remote or local files.

## 3. Post-Creation Verification

1. Confirm local checks pass: `cargo fmt --check`, `pengj-templates-cli gate check`, `pengj-templates-cli check-lang --dir .`, and `cargo nextest run` (when local compilation is permitted).
2. Confirm `gate` passes on `main`, and verify `cache-warmer.yml`, `scheduled-full-sweep.yml`, and `live-desktop.yml` (auto-wired to `cache-base`) are intact (`ci.yml` is `workflow_dispatch`-only by default; trigger manually only when full fallback verification is needed).
3. Confirm repository settings: Issues enabled, `delete_branch_on_merge = true`, and triage labels present; for multi-crate workspaces (>= 4-5 crates), split `[[partition]]` in `.pengj-templates/test-partitions.toml` and enable `cargo-hakari` (`.config/hakari.toml`).
{% else %}
# 新建仓库与初始化引导（`repo-create`）

用于引导用户基于 `pengj-templates` 从零创建规范、自带全套 CI 与工程技能环境的新 GitHub 仓库。所有选项均内置推荐默认值，用户已明确指定的项直接采用，未指定的项给出默认推荐并快速确认。

## 1. 建仓引导清单与推荐默认值

开工前对照下表收集或确认配置（用户已在指令中写明的直接采用，无需重复发问）：

| 维度 | 推荐默认值 | 常见可选项 |
| :--- | :--- | :--- |
| **归属账号 / 组织** | 结合上下文推断或询问（个人账号或所属组织） | 组织（如 `unbound-ui`、`DuntingProject`、`ChahuProject`）或个人账号 |
| **仓库命名** | 全小写 `kebab-case`（如 `unbound-installer`） | 任意合法 GitHub 仓库名 |
| **可见性** | 开源工具/库默认 `public`；闭源业务默认 `private` | `public`（开源）/ `private`（私有；自动追加 `ci-worker` 层、清理本仓所有 `.github/workflows/*.yml` 以免消耗私有仓分钟数、保留 `test-partitions.toml` 与 `ci-worker.toml` 并登记到 `<owner>/ci-worker` 的 `TARGET_REPOS`） |
| **技术栈与模板层** | 纯 Rust 单仓：`common,just,gate,ci,agent,rust,rust-ci,vscode` | 多 crate 工作区改用 `rust-workspace`；非 Rust 仓省略 `rust*` |
| **Rust 工具链与测试** | **`nightly` + `edition = "2024"` + `cargo-nextest`（强制默认）** | 仅在强兼容要求时指定 `stable` 或固定版本号 |
| **语言规范** | **英文代码 + 中文注释 + 中文提交**（`--skill-lang zh --commit-zh`） | 中文编程加 `--chinese`；纯英文项目用 `--skill-lang en --no-commit-zh` |
| **GitHub 仓库设置** | 开启 GitHub Issues（`has_issues = true`）+ **开启合并后自动删除分支**（`delete_branch_on_merge = true`） | 按仓库需求调整 |
| **Matt Pocock 工程环境** | 默认开启：GitHub Issues tracker + 受管工单与例外分诊标签（`spec`、`ticket:*`、`wayfinder:*`、`bug`、`needs-triage`、`needs-info`、`ready-for-human`）+ `GLOSSARY.md` + `docs/adr/` + `AGENTS.md` 托管块外 `## Agent skills` | 本地 Markdown tracker 或跳过 |
| **初始代码状态** | 极简空白态：保留最小入口输出 `hello pengj-templates` 与 1 条可通过的单元测试，首提交即可过全量 CI | 按需自定义初始业务骨架 |

## 2. 一键建仓脚本

直接调用本技能附带的跨平台 Python 3 脚本（`.agents/skills/repo-create/scripts/create-repo.py`，零第三方依赖，自动支持 `gh` CLI 或 `GH_TOKEN` / `~/.config/gh_token`）：

```bash
python3 .agents/skills/repo-create/scripts/create-repo.py \
  --owner <组织或用户名> \
  --name <仓库名> \
  --visibility public \
  --layers common,just,gate,ci,agent,rust,rust-ci,vscode \
  --edition 2024 \
  --channel nightly \
  --skill-lang zh \
  --matt-setup \
  --delete-branch-on-merge \
  --blank-hello \
  --push
```

常用参数说明：
- `--workspace`：未显式传 `--layers` 时，改用 `rust-workspace` 层。
- `--chinese`：开启中文编程（关闭非 ASCII 标识符 lint，并将 `gate.toml` 切为 `mode = "chinese"`）。
- `--no-commit-zh`：改为英文提交规范。
- `--output <父目录>`：本地生成仓库的父目录（默认当前目录）。
- `--templates-dir <目录>` / `--cli <可执行文件路径>`：源码态调试时显式指定模板目录与 `pengj-templates-cli` 路径。
- `--no-ci-worker` / `--ci-worker-repo <owner/repo>` / `--keep-local-workflows`（兼容别名 `--keep-local-gate`）：控制私有仓自动接入 `ci-worker` 行为（默认 `--visibility private` 自动追加 `ci-worker` 层、注册到 `<owner>/ci-worker` 的 `TARGET_REPOS`，并清理本仓所有 `.github/workflows/*.yml` 避免消耗私有仓 Actions 分钟数）。
- `--register-ci-worker-only`：面向已有老仓（如刚执行完 `pengj-templates-cli apply`），跳过建仓与脚手架，仅将 `<owner>/<name>` 一键注册到 `<owner>/ci-worker` 的 `TARGET_REPOS`。
- `--dry-run`：只打印建仓计划与将执行的步骤，不改动远端与本地文件。

## 3. 建仓后验收

1. 本地核验：`cargo fmt --check`、`pengj-templates-cli gate check`、`pengj-templates-cli check-lang --dir .`，在允许本地编译的环境下跑 `cargo nextest run`。
2. 远端核验：确认 `main` 分支上的 `gate` 变绿，且 `cache-warmer.yml`、`scheduled-full-sweep.yml`、`live-desktop.yml`（默认自动拉取本仓 `cache-base` 依赖基线）均完整保留（`ci.yml` 默认仅 `workflow_dispatch` 按需兜底，不再随每次推送自动全量运行）。
3. 仓库设置与工作区提速核验：确认 GitHub Issues 已开启、合并后自动删除分支已开启、5 个分诊标签已创建；多 crate 工作区达到 `>= 4–5` 个 crate 时及时在 `.pengj-templates/test-partitions.toml` 拆分 `[[partition]]` 并接入 `cargo-hakari`（`.config/hakari.toml`）。
{% endif %}
<!-- PENGJ_TEMPLATE_END -->

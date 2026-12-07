---
name: verify-routing
description: >-
{% if options["skill_lang"] == "en" %}
  Verification routing across local machines, low-memory No-Build virtual environments, high-performance remote PC Dagu runners (default when configured: Windows + WSL2 Linux, skipping slow cloud CI), public GitHub Actions CI, private same-org ci-worker forks, and lightweight ad-hoc / prototype runs. Enforces strict No-Build guardrails (RAM <= 4 GiB or avail < 3 GiB: forbid local cargo check/clippy/test).
  Triggers: verify, check, test, ci, ci-worker, adhoc, prototype, low memory, no-build, sandbox, remote ci, dagu, pc1, github actions.
{% else %}
  跨本机、低内存免编译虚拟机、高性能 PC Dagu 节点（已配置时默认首选，直替慢速云端 CI 跑 Windows + WSL2 Linux 双环境）、公开仓库 GitHub Actions CI、私有仓库同组织 ci-worker 代理仓及轻量 Ad-hoc / Prototype 临时运行的统一验证路由规范。在免编译环境（总内存 <= 4 GiB 或可用内存 < 3 GiB）下严禁本地跑 cargo check/clippy/test。
  Triggers: verify, check, test, ci, ci-worker, adhoc, prototype, 低内存, 免编译, 沙盒, 远程验证, dagu, pc1, github actions.
{% endif %}
---

<!-- PENGJ_TEMPLATE_START -->
{% if options["skill_lang"] == "en" %}
# Verify Routing — Environment Tiers, Dagu-First & Cloud CI Fallback

Route build and test verification by **execution environment resources**, **available high-performance Dagu runner**, and **repository visibility**, preventing OOM/disk exhaustion in lightweight sandboxes while keeping iteration fast and reproducible.

## 1. Environment Probe & No-Build Guardrail

Before running any build or test command in an unfamiliar or virtualized environment, probe system resources (prefer `pengj-templates-cli doctor` / `pengj-templates-cli setup --dry-run`; fallback to `free -m` and `df -h .`):

- **No-Build Environment** (`!CI` and **total RAM `<= 4 GiB`** or **available RAM `< 3 GiB`**):
  - **Strictly FORBID** any command that invokes `rustc` or native compilation (`cargo check`, `cargo clippy`, `cargo test`, `cargo nextest`, `cargo build`, `just check`, `just test`).
  - **Allow locally** only near-zero-cost non-compiling gates: `cargo fmt --check`, `just gate-check` / `pengj-templates-cli gate check`, `pengj-templates-cli gate check-adr`, and commit-title validation.
  - **Route all compilation & tests remotely** using the inverted priority order below (Section 2 → Section 3).
- **Tight-Disk Ephemeral Environment** (RAM > 4 GiB, available disk `< 20 GiB`):
  - Keep incremental compilation disabled (`CARGO_INCREMENTAL=0`, configured automatically by `pengj-templates-cli setup`), avoid full workspace builds on large repos, and prefer Dagu or remote CI for heavy workspaces.
- **Standard Workstation / High-Spec Runner** (RAM > 4 GiB, ample disk):
  - Run `just check` / `just test` / `cargo nextest run` locally as usual (with `bque run --` when enabled).

## 2. Primary Remote Route: High-Performance PC Dagu (Default When Configured)

- **Whenever the session or environment provides a high-performance PC Dagu node** (e.g., PC1 via `~/.config/dagu_url` + `~/.config/dagu_token`), **both development verification and final acceptance default to Dagu (Windows + same-machine WSL2 Linux), directly skipping slow cloud CI**.
- Follow the `dagu` skill strictly: REST API `/api/v1`, `shell: pwsh` + `script: |` + UTF-8 header + `working_dir` + 0-second false-green sentinel, shared `CARGO_TARGET_DIR` + `sccache` + `bque run --` (full host concurrency—never hardcode `-j 1/2` or `--test-threads=2/4`, never tamper with shared `target/` debug/wrapper flags, wrap `verify-wsl` in Windows `bque`, and never embed plaintext `GH_TOKEN`), in-place worktree reuse (keep on failure, clean on pass), and fixed DAG name reuse + cleanup.
- **Branch Protection Pass-Through Only**: Only when the target repository has GitHub **hard branch protection** requiring `ci/*` status checks should you trigger cloud CI **once right before merge** (after Dagu is already green) to obtain the required merge status check.

## 3. Fallback Route: Cloud CI by Repository Visibility (When No Dagu Node Is Available)

When no Dagu node is configured (or when obtaining a required `ci/*` branch-protection check after Dagu passes), determine repository visibility (`gh repo view --json isPrivate -q .isPrivate` or GitHub API):

### A. Public Repository — Native GitHub Actions CI
- Push the feature branch (or open a Draft PR) so the repository's own `.github/workflows/` runs directly on free GitHub-hosted runners.
- Poll run status (`gh run list --branch <branch>` / `gh pr checks <pr>`).
- On failure, inspect logs (`gh run view <run_id> --log-failed`; when downloading via REST API, **drop the `Authorization` header on 302 redirects**).

### B. Private Repository — Same-Org Public `ci-worker` Fork
- Discover the public CI Worker under the **same GitHub organization/owner** in priority order:
  1. `<org>/ci-worker-<repo>`
  2. `<org>/ci-worker`
- All CI Workers are **zero-diff forks** of `pengjiaxusz/ci-worker` driven exclusively by this repository's `.pengj-templates/ci-worker.toml` (Worker Manifest). Never customize workflow files inside the fork.
- Push the branch first, then choose between **two cloud CI tiers**:
  - **Debug / Iteration Tier**: When fixing an isolated failure, prefer targeted lightweight runs via `gh workflow run ci-run.yml --repo <org>/<worker> -f sha=<sha> -f ref=<branch> -f jobs=<job_id>` (e.g., the affected shard/job) and/or `-f test_filter='<nextest_expr>'` (automatically skips the gate, does not post Commit Statuses, and runs in an independent concurrency group without cancelling other runs), avoiding a full `suite=all` wait on every edit.
  - **Pre-Merge Full Tier**: Once targeted debugging passes, run one full pass right before merge via `repository_dispatch` (`event_type: "run-ci"`, payload `{ sha, base_sha, ref, suite }`) or `gh workflow run ci-run.yml --repo <org>/<worker> -f sha=<sha> -f ref=<branch> -f suite=all` to obtain the complete set of `ci/*` Commit Statuses.
- Poll native Commit Statuses (`ci/*`) on the target repository commit (`GET /repos/<org>/<repo>/commits/<sha>/status`) until all expected contexts settle, and fetch failure logs from the worker run URL when needed.

### C. Lightweight Ad-hoc / Prototype Runs
- Place scratch experiments under `prototypes/` so regular `ci.yml` (`paths-ignore`) and `gate.yml` (`code_changed`) skip full workspace checks automatically.
- **Public Repository**: Trigger `gh workflow run adhoc.yml --ref <branch> -f cmd='<command>'` (optional `-f runner=ubuntu-24.04`, `-f setup_rust=auto`, `-f extra_apt_packages='...'`, `-f upload_paths='...'`). It delegates to `adhoc-run-reusable.yml` with read-only `rust-cache` reuse (`save-if: false`), `persist-credentials: false`, an isolated `{% raw %}adhoc-${{ github.run_id }}{% endraw %}` concurrency group, and 1-day validated artifact uploads.
- **Private Repository**: Trigger `gh workflow run adhoc-run.yml --repo <org>/<worker> -f sha=<sha> -f ref=<branch> -f cmd='<command>'` with optional `-f env_preset=<job.id>` to inherit that `[[job]]`'s runner, apt packages, setup commands, env vars, and read-only cache from `.pengj-templates/ci-worker.toml` without touching the main CI matrix or Commit Statuses.
{% else %}
# Verify Routing — 环境分级、Dagu 优先与云端 CI 回落路由

按**执行环境资源**、**是否具备高性能 PC Dagu 节点**与**仓库可见性**统一路由构建与测试验证，杜绝轻量云端沙盒 OOM/爆盘，同时用本地高配算力直替慢速云端 CI。

## 1. 环境探针与免编译红线

在陌生或虚拟化环境执行构建/测试前，先探测当前资源（优先 `pengj-templates-cli doctor` / `pengj-templates-cli setup --dry-run`，回退 `free -m` 与 `df -h .`）：

- **免编译环境（No-Build Environment）**（非 CI 运行器，且**总物理内存 `<= 4 GiB`** 或**可用内存 `< 3 GiB`**）：
  - **严禁本地执行任何触发 `rustc` 或原生编译的命令**：禁止 `cargo check`、`cargo clippy`、`cargo test`、`cargo nextest`、`cargo build`、`just check`、`just test`。
  - **仅允许本地执行秒级非编译门禁**：`cargo fmt --check`、`just gate-check` / `pengj-templates-cli gate check`、`pengj-templates-cli gate check-adr`、提交标题校验。
  - **所有编译与测试一律走远程路由**（按第 2 节优先、第 3 节回落）。
- **小磁盘临时受限环境**（内存 > 4 GiB，但磁盘可用空间 `< 20 GiB`）：
  - 通过 `pengj-templates-cli setup` 关闭增量编译（`CARGO_INCREMENTAL=0`）；大型工作区避免在本地做全量编译，优先交由 Dagu 或远程 CI 跑重型测试。
- **标准主力机 / 高配环境**（内存 > 4 GiB 且磁盘充裕）：
  - 按项目常规流程本地运行 `just check` / `just test` / `cargo nextest run`（启用 `bque` 层时统一经 `bque run --` 排队）。

## 2. 首选远程路由：高性能 PC Dagu（已配置时默认直替云端 CI）

- **只要会话或环境已提供高性能 PC Dagu 节点**（如 PC1，凭证位于 `~/.config/dagu_url` 与 `~/.config/dagu_token`），**研发验证与最终验收默认全走 Dagu（Windows + 同机 WSL2 Linux 双环境），直接跳过慢速云端 CI**。
- 严格遵守 `dagu` 技能规范：REST API `/api/v1`、`shell: pwsh` + `script: |` + UTF-8 头 + `working_dir` + 0 秒假绿哨兵、共享 `CARGO_TARGET_DIR` + `sccache` + `bque run --`（满血并发，严禁硬编码 `-j 1/2` 或 `--test-threads=2/4`、严禁篡改共享 `target/` 的 debug/wrapper 指纹、`verify-wsl` 外层走 Windows 侧 `bque`、严禁写入明文 `GH_TOKEN`）、就地 worktree 复用（失败保留，通过再清）与固定 DAG 名复用及收尾清理。
- **硬分支保护例外**：仅当目标仓库存在 GitHub 硬分支保护要求 `ci/*` 状态检查时，才在 **Dagu 全绿之后临合并前** 触发一次云端 CI 拿通行证。

## 3. 回落路由：按仓库可见性的云端 CI（未提供 Dagu 节点时使用）

当未提供 Dagu 节点（或 Dagu 已绿但需满足硬分支保护 `ci/*` 通行证）时，先判定仓库可见性（`gh repo view --json isPrivate -q .isPrivate` 或 GitHub API）：

### A. 公开仓库（Public）—— 走自身 GitHub Actions CI
- 推送工作分支（或创建 Draft PR），直接触发仓库自身的 `.github/workflows/` 在免费 GitHub runner 上完成编译与测试。
- 轮询执行状态（`gh run list --branch <branch>` / `gh pr checks <pr>`）。
- 失败时拉取日志归因（`gh run view <run_id> --log-failed`；使用 REST API 下载日志遇 `302` 重定向时**务必去掉 `Authorization` 请求头**）。

### B. 私有仓库（Private）—— 走同组织公开 `ci-worker` 代理仓
- 在**同一 GitHub 组织/账号**下按优先级自动发现公开 CI 代理仓：
  1. `<org>/ci-worker-<repo>`
  2. `<org>/ci-worker`
- 所有代理仓均为上游 `pengjiaxusz/ci-worker` 的**零差异 Fork**，完全由目标仓库内的 `.pengj-templates/ci-worker.toml`（代理作业清单）配置驱动，严禁修改 Fork 内的 workflow 代码。
- 先推送目标分支，再按阶段选用**两档云端 CI 路由**：
  - **排错 / 迭代档**：单点修错时优先用 `gh workflow run ci-run.yml --repo <org>/<worker> -f sha=<sha> -f ref=<branch> -f jobs=<job_id>`（如受影响分区）和/或 `-f test_filter='<nextest_expr>'` 触发轻量化定向验证（自动跳过 gate 且不回写 Commit Status、独立并发组不互相取消），避免每轮修改都等待全量 `suite=all`。
  - **合并前全量档**：所有定向排错通过后，在临合并前通过 `repository_dispatch`（`event_type: "run-ci"`，载荷 `{ sha, base_sha, ref, suite }`）或 `gh workflow run ci-run.yml --repo <org>/<worker> -f sha=<sha> -f ref=<branch> -f suite=all` 跑一次完整全量验证，获取全套 `ci/*` Commit Status 通行证。
- 轮询目标仓库该 Commit 的原生 Commit Status（`GET /repos/<org>/<repo>/commits/<sha>/status`）直至全部 `ci/*` 上下文终态，失败时从对应代理仓 run 链接拉取日志。

### C. 轻量 Ad-hoc / Prototype 临时运行
- 实验性原型代码建议放在 `prototypes/` 目录下，常规 `ci.yml`（`paths-ignore`）与 `gate.yml`（`code_changed`）会自动豁免，避免无意义地触发全量工作区编译与门禁检查。
- **公开仓库**：通过 `gh workflow run adhoc.yml --ref <branch> -f cmd='<命令>'` 触发（可选 `-f runner=ubuntu-24.04`、`-f setup_rust=auto`、`-f extra_apt_packages='...'`、`-f upload_paths='...'`）。它调用上游 `adhoc-run-reusable.yml`，强制 `persist-credentials: false`、只读复用主干 `rust-cache`（`save-if: false`）、独立并发组 `{% raw %}adhoc-${{ github.run_id }}{% endraw %}` 不打断常规 PR CI，并支持白名单路径校验后的 1 天产物回传。
- **私有仓库**：通过同组织代理仓触发 `gh workflow run adhoc-run.yml --repo <org>/<worker> -f sha=<sha> -f ref=<branch> -f cmd='<命令>'`，并可传入 `-f env_preset=<job.id>` 直接复用目标仓库 `.pengj-templates/ci-worker.toml` 中对应 `[[job]]` 的 Runner、apt 依赖、setup 命令、环境变量与只读缓存，无需改动正式 CI 矩阵，也不回写 Commit Status。
{% endif %}
<!-- PENGJ_TEMPLATE_END -->

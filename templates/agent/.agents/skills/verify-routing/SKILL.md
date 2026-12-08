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
  - **Allow locally** only near-zero-cost non-compiling gates: `cargo fmt --check`, `just gate-check` / `pengj-templates-cli gate check`, `pengj-templates-cli gate check-adr`, and commit-title validation (gate rules & scope whitelist: `.pengj-templates/gate.toml`).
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
- Unified zero-dependency CLI helper: `python3 .agents/skills/verify-routing/scripts/ci-ctl.py` (`dispatch` / `wait` / `fail-log` / `check-status`; reads `GH_TOKEN` or `~/.config/gh_token`).
- Push the feature branch (or open a Draft PR) so `.github/workflows/` runs on free GitHub-hosted runners. If a `pull_request` run hits `startup_failure` or stays `queued` with `jobs=[]` for >5 minutes, re-trigger via `workflow_dispatch` (`ci-ctl.py dispatch`).
- Poll run status with a **single-poll cap of `<= 240s`** (`ci-ctl.py wait --timeout 240`, short-circuiting after 30s if no run appears).
- On failure, inspect logs via `ci-ctl.py fail-log <job_id>` (or `gh run view <run_id> --log-failed`; REST API log downloads **must drop `Authorization` on 302 redirects**).

### B. Private Repository — Same-Org Public `ci-worker` Fork
- Discover the public CI Worker under the **same GitHub organization/owner** in priority order:
  1. `<org>/ci-worker-<repo>`
  2. `<org>/ci-worker`
- All CI Workers are **zero-diff forks** of `pengjiaxusz/ci-worker` driven exclusively by this repository's `.pengj-templates/ci-worker.toml` (Worker Manifest). Never customize workflow files inside the fork.
- Push the branch first, then choose between **two cloud CI tiers**:
  - **Debug / Iteration Tier**: During iteration, run `jobs=gate` or the affected partition first via `ci-ctl.py dispatch --private --jobs <gate|partition>` (or `--test-filter '<nextest_expr>'`; skips full matrix and runs in an independent concurrency group), avoiding a full `suite=all` wait on every edit.
  - **Pre-Merge Full Tier**: Once targeted runs are green, **sync `origin/main` first** and run a single `suite=all` pass via `ci-ctl.py dispatch --private --suite all` (or `repository_dispatch` `run-ci`) to obtain the complete set of `ci/*` Commit Statuses.
- Poll with a **single-poll cap of `<= 240s`** (`ci-ctl.py wait --mode status --timeout 240`); before merging a private repo without native branch protection, run `ci-ctl.py check-status <sha>` to confirm all `ci/*` contexts are green. Fetch failure logs via `ci-ctl.py fail-log <job_id> --repo <org>/<worker>`.

### C. Lightweight Ad-hoc / Prototype Runs
- Place scratch experiments under `prototypes/` so regular `ci.yml` (`paths-ignore`) and `gate.yml` (`code_changed`) skip full workspace checks automatically.
- **Public Repository**: Trigger `gh workflow run adhoc.yml --ref <branch> -f cmd='<command>'` (optional `-f runner=ubuntu-24.04`, `-f setup_rust=auto`, `-f extra_apt_packages='...'`, `-f upload_paths='...'`). It delegates to `adhoc-run-reusable.yml` with read-only `rust-cache` reuse (`save-if: false`), `persist-credentials: false`, an isolated `{% raw %}adhoc-${{ github.run_id }}{% endraw %}` concurrency group, and 1-day validated artifact uploads.
- **Private Repository**: Trigger `gh workflow run adhoc-run.yml --repo <org>/<worker> -f sha=<sha> -f ref=<branch> -f cmd='<command>'` with optional `-f env_preset=<job.id>` to inherit that `[[job]]`'s runner, apt packages, setup commands, env vars, and read-only cache from `.pengj-templates/ci-worker.toml` without touching the main CI matrix or Commit Statuses.

### D. Live Interactive Windows Desktop (Persistent Dual-Monitor Cloud Debugging)
- Use only for exploratory GUI, windowing, focus, DPI, or layout debugging where step-by-step visual inspection and incremental rebuilds avoid repeated cold CI starts (~20% of tasks; keep routine regressions in batch CI / `qa-accept`).
- **Private Repository**: Trigger `live-desktop.yml` on `<org>/<worker>` (`workflow_dispatch` or `repository_dispatch` `run-live-desktop`; supports `env_preset`, `enable_lavapipe=true`, `enable_vdd=true` adding a `1920x1080@60Hz` `\\.\DISPLAY2`, `startup_cmd`, `idle_timeout_minutes=10`, `max_duration_minutes=45`, default `transport=github-relay`).
- **Public Repository**: Call `pengjiaxusz/pengj-templates/.github/workflows/live-desktop-reusable.yml@main` from a manual `workflow_dispatch` caller workflow.
- **Agent Control CLI**: Drive the live session with `live_desktop_client.py --repo <owner/repo> --run-id <id> <wait|status|screenshot|window|input|app|exec|git-sync|shutdown>`. Handshakes and screenshots stay strictly inside the target repository's private draft release (`ci-live-sessions`); always invoke `shutdown` immediately when finished.
{% else %}
# Verify Routing — 环境分级、Dagu 优先与云端 CI 回落路由

按**执行环境资源**、**是否具备高性能 PC Dagu 节点**与**仓库可见性**统一路由构建与测试验证，杜绝轻量云端沙盒 OOM/爆盘，同时用本地高配算力直替慢速云端 CI。

## 1. 环境探针与免编译红线

在陌生或虚拟化环境执行构建/测试前，先探测当前资源（优先 `pengj-templates-cli doctor` / `pengj-templates-cli setup --dry-run`，回退 `free -m` 与 `df -h .`）：

- **免编译环境（No-Build Environment）**（非 CI 运行器，且**总物理内存 `<= 4 GiB`** 或**可用内存 `< 3 GiB`**）：
  - **严禁本地执行任何触发 `rustc` 或原生编译的命令**：禁止 `cargo check`、`cargo clippy`、`cargo test`、`cargo nextest`、`cargo build`、`just check`、`just test`。
  - **仅允许本地执行秒级非编译门禁**：`cargo fmt --check`、`just gate-check` / `pengj-templates-cli gate check`、`pengj-templates-cli gate check-adr`、提交标题校验（门禁与提交 scope 白名单见 `.pengj-templates/gate.toml`）。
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
- 统一零依赖脚本：`python3 .agents/skills/verify-routing/scripts/ci-ctl.py`（支持 `dispatch` / `wait` / `fail-log` / `check-status`，自动读 `GH_TOKEN` 或 `~/.config/gh_token`）。
- 推送工作分支（或创建 Draft PR）触发 `.github/workflows/`。若 `pull_request` 触发遇 `startup_failure` 或排队超 5 分钟且 `jobs=[]`，改用 `workflow_dispatch` 重发（`ci-ctl.py dispatch`）。
- 轮询执行状态**单次不超过 `240s`**（`ci-ctl.py wait --timeout 240`，30s 无任何 run 自动短路不盲等）。
- 失败时优先用 `ci-ctl.py fail-log <job_id>` 抽取摘要（或 `gh run view <run_id> --log-failed`；REST API 下载日志遇 `302` 重定向**务必去掉 `Authorization` 头**）。

### B. 私有仓库（Private）—— 走同组织公开 `ci-worker` 代理仓
- 在**同一 GitHub 组织/账号**下按优先级自动发现公开 CI 代理仓：
  1. `<org>/ci-worker-<repo>`
  2. `<org>/ci-worker`
- 所有代理仓均为上游 `pengjiaxusz/ci-worker` 的**零差异 Fork**，完全由目标仓库内的 `.pengj-templates/ci-worker.toml`（代理作业清单）配置驱动，严禁修改 Fork 内的 workflow 代码。
- 先推送目标分支，再按阶段选用**两档云端 CI 路由**：
  - **排错 / 迭代档**：迭代期先跑 `jobs=gate` 或受影响分区（`ci-ctl.py dispatch --private --jobs <gate|分区>`，可配 `--test-filter '<nextest_expr>'`，自动跳过全量矩阵且独立并发组不互相取消），避免每轮修改都等待全量 `suite=all`。
  - **合并前全量档**：定向验证全绿后，**先同步 `origin/main` 再跑一次 `suite=all`**（`ci-ctl.py dispatch --private --suite all` 或 `repository_dispatch` `run-ci`），获取全套 `ci/*` Commit Status 通行证。
- 轮询 Commit Status **单次不超过 `240s`**（`ci-ctl.py wait --mode status --timeout 240`）；无原生分支保护的私有仓合并前执行 `ci-ctl.py check-status <sha>` 核验 `ci/*` 全绿，失败时用 `ci-ctl.py fail-log <job_id> --repo <org>/<worker>` 抽取报错摘要。

### C. 轻量 Ad-hoc / Prototype 临时运行
- 实验性原型代码建议放在 `prototypes/` 目录下，常规 `ci.yml`（`paths-ignore`）与 `gate.yml`（`code_changed`）会自动豁免，避免无意义地触发全量工作区编译与门禁检查。
- **公开仓库**：通过 `gh workflow run adhoc.yml --ref <branch> -f cmd='<命令>'` 触发（可选 `-f runner=ubuntu-24.04`、`-f setup_rust=auto`、`-f extra_apt_packages='...'`、`-f upload_paths='...'`）。它调用上游 `adhoc-run-reusable.yml`，强制 `persist-credentials: false`、只读复用主干 `rust-cache`（`save-if: false`）、独立并发组 `{% raw %}adhoc-${{ github.run_id }}{% endraw %}` 不打断常规 PR CI，并支持白名单路径校验后的 1 天产物回传。
- **私有仓库**：通过同组织代理仓触发 `gh workflow run adhoc-run.yml --repo <org>/<worker> -f sha=<sha> -f ref=<branch> -f cmd='<命令>'`，并可传入 `-f env_preset=<job.id>` 直接复用目标仓库 `.pengj-templates/ci-worker.toml` 中对应 `[[job]]` 的 Runner、apt 依赖、setup 命令、环境变量与只读缓存，无需改动正式 CI 矩阵，也不回写 Commit Status。

### D. 云端常驻 Windows 交互桌面调试（Live-Desktop 双屏会话）
- 仅用于探索性 GUI、窗口协议、焦点、多屏/高分屏布局排障等需要“一步步操作 + 实时看图 + 热工作区增量重编”的场景（常规回归继续走批处理 CI / `qa-accept`，避免重复冷启动编译）。
- **私有仓库**：通过同组织代理仓按需触发 `live-desktop.yml`（`workflow_dispatch` 或 `repository_dispatch` `run-live-desktop`；支持继承 `env_preset` 缓存、`enable_lavapipe=true`、`enable_vdd=true` 扩展 `1920x1080@60Hz` 副屏 `\\.\DISPLAY2`、`startup_cmd`、`idle_timeout_minutes=10`、`max_duration_minutes=45`，默认零外部依赖的 `transport=github-relay`）。
- **公开仓库**：通过手动触发的薄调用壳引用 `pengjiaxusz/pengj-templates/.github/workflows/live-desktop-reusable.yml@main`。
- **Agent 操控客户端**：使用 `live_desktop_client.py --repo <owner/repo> --run-id <id> <wait|status|screenshot|window|input|app|exec|git-sync|shutdown>` 步进操控；所有会话握手与截图仅走目标仓库私有草稿 Release（`ci-live-sessions`），调试完毕务必立即调用 `shutdown` 释放 Runner。
{% endif %}
<!-- PENGJ_TEMPLATE_END -->

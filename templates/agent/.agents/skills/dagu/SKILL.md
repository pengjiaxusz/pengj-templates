---
name: dagu
description: >-
{% if options["skill_lang"] == "en" %}
  Remote high-performance PC Dagu v2.27+ runner protocol: REST API /api/v1 dispatch, battle-tested PowerShell step templates (shell: pwsh, script, UTF-8 header, working_dir, 0s false-green sentinel), shared CARGO_TARGET_DIR + sccache + bque run --, in-place worktree reuse, fixed DAG lifecycle, and Windows + WSL2 Linux dual-environment verification.
  Triggers: dagu, pc1, remote runner, tailscale funnel, api/v1, wsl2, pwsh, cargo_target_dir, sccache, bque.
{% else %}
  高性能本机/PC Dagu v2.27+ 远程算力调度规范：REST API /api/v1 派发、实测验证的 PowerShell 步级模板（shell: pwsh、script、UTF-8 头、working_dir、0 秒假绿哨兵）、共享 CARGO_TARGET_DIR + sccache + bque run --、就地 worktree 复用、固定 DAG 生命周期，以及 Windows + WSL2 Linux 双环境核验范式。
  Triggers: dagu, pc1, 远程算力, 本机验证, tailscale funnel, api/v1, wsl2, pwsh, cargo_target_dir, sccache, bque.
{% endif %}
---

<!-- PENGJ_TEMPLATE_START -->
{% if options["skill_lang"] == "en" %}
# Dagu — High-Performance Remote PC Runner Protocol

Use this skill whenever a high-performance PC Dagu node (e.g., PC1 over Tailscale Funnel) is configured in the session or environment (`~/.config/dagu_url` + `~/.config/dagu_token`). Dagu directly replaces slow cloud CI for both development verification and final acceptance across **Windows + same-machine WSL2 Linux**.

## 1. Authoritative Official Documentation

- Dagu Overview & Architecture: https://docs.dagu.cloud/
- Workflow Specification (DAG YAML v2.27+): https://docs.dagu.cloud/writing-workflows/specs
- REST API Reference (`/api/v1`): https://docs.dagu.cloud/server-api/rest-api

## 2. REST API `/api/v1` Only & Health Probe

- Always call the REST API under **`/api/v1`** with `Authorization: Bearer $DAGU_TOKEN` (never expose raw tokens in logs, commits, or chat; read from `~/.config/dagu_url` and `~/.config/dagu_token` with `chmod 600`).
- **Never** call `/mcp` over a public reverse proxy / Tailscale Funnel (Host-header validation triggers HTTP `403`).
- Probe connectivity before dispatching:

```bash
DAGU_URL=$(cat ~/.config/dagu_url)
DAGU_TOKEN=$(cat ~/.config/dagu_token)
curl -fsS -m 10 "$DAGU_URL/api/v1/health" >/dev/null
curl -fsS -m 10 -H "Authorization: Bearer $DAGU_TOKEN" "$DAGU_URL/api/v1/dags?perPage=1" >/dev/null
```

- **Verified Dagu v2.27+ REST endpoint templates** (always pass `Authorization: Bearer $DAGU_TOKEN`):
  1. **Create / Update DAG spec**: `POST /api/v1/dags` (`{"name":"<name>","spec":"<yaml>"}`) or `PUT /api/v1/dags/{name}/spec` (`{"spec":"<yaml>"}`)
  2. **Start a DAG run**: `POST /api/v1/dags/{name}/start` (returns `dagRunId`)
  3. **Poll run status**: `GET /api/v1/dag-runs/{name}/{runId}`
  4. **Fetch step log (exact route)**: `GET /api/v1/dag-runs/{name}/{runId}/steps/{step}/log?stream=stdout|stderr`
  5. **Delete temporary DAG**: `DELETE /api/v1/dags/{name}`

## 3. Battle-Tested Dagu v2.27+ PowerShell Step Template

Follow these hard rules for every Windows step in Dagu v2.27+:
1. **Mandatory `shell: pwsh` + `script: |`** — **strictly FORBID `command: powershell`** (Windows PowerShell 5.1 mangles UTF-8, mishandles exit codes, and can silently exit `0` in `0s`).
2. **Mandatory `working_dir`** — use `working_dir` (never the deprecated `dir` field).
3. **Mandatory UTF-8 encoding header + `$ErrorActionPreference = "Stop"`** at the top of every `script: |` block.
4. **Mandatory 0-second false-green sentinel marker** — emit a unique sentinel line (e.g., `Write-Output "DAGU_STEP_DONE_OK:<step_name>"`) as the final line after checking `$LASTEXITCODE -eq 0`. When polling results, **verify both `status == "succeeded"` AND that the sentinel string appears in the step log** so silent 0-second false greens are caught immediately.

```yaml
steps:
  - name: verify-win
    working_dir: D:\pengj
    shell: pwsh
    script: |
      [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
      $OutputEncoding = [System.Text.Encoding]::UTF8
      $ErrorActionPreference = "Stop"
      $env:GIT_TERMINAL_PROMPT = "0"
      # Compact build/test output: suppress download/compile/PASS spam while preserving all errors & warnings
      $env:CARGO_TERM_QUIET = "true"
      $env:CARGO_TERM_PROGRESS_WHEN = "never"
      $env:NEXTEST_STATUS_LEVEL = "slow"
      $env:NEXTEST_FINAL_STATUS_LEVEL = "flaky"
      $env:NEXTEST_SHOW_PROGRESS = "none"
      $env:NEXTEST_NO_INPUT_HANDLER = "1"

      $baseRepo = "D:\pengj\<repo>"
      $wtPath   = "D:\pengj\.dagu-verify\worktrees\<repo>-pr-<num>"
      $sharedTarget = if (Get-Command pengj-templates-cli -ErrorAction SilentlyContinue) {
          $d = & pengj-templates-cli worktree target-dir --dir $baseRepo 2>$null
          if ($LASTEXITCODE -eq 0 -and $d) { $d.Trim() } else { "D:\pengj\.dagu-verify\target\<repo>" }
      } else {
          "D:\pengj\.dagu-verify\target\<repo>"
      }
      New-Item -ItemType Directory -Force -Path (Split-Path $wtPath), $sharedTarget | Out-Null
      $env:CARGO_TARGET_DIR = $sharedTarget
      if (Get-Command sccache -ErrorAction SilentlyContinue) { $env:RUSTC_WRAPPER = "sccache" }

      # Fast-fail to cloud CI if host physical available RAM < 3 GiB
      $availKb = (Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory
      if ($availKb -lt 3145728) { Write-Error "Host available RAM < 3 GiB; aborting Dagu run and falling back to cloud CI."; exit 2 }

      # Reuse worktree in place (keep on failure; clean only after final pass)
      if (-not (Test-Path (Join-Path $wtPath ".git"))) {
          git -C $baseRepo fetch --quiet origin <branch>
          git -C $baseRepo worktree prune
          git -C $baseRepo worktree add --quiet --detach $wtPath FETCH_HEAD
      } else {
          git -C $wtPath fetch --quiet origin <branch>
          git -C $wtPath reset --hard --quiet FETCH_HEAD
          git -C $wtPath clean -fdq -e target
      }

      Set-Location $wtPath
      # Clean modified workspace crates before building with shared CARGO_TARGET_DIR to prevent cross-branch .rmeta pollution
      # cargo clean -p <changed_crate_1> -p <changed_crate_2>
      if (Get-Command bque -ErrorAction SilentlyContinue) {
          bque run -- cargo nextest run --workspace
      } else {
          cargo nextest run --workspace
      }
      $exitCode = $LASTEXITCODE
      if (Get-Command pengj-templates-cli -ErrorAction SilentlyContinue) {
          & pengj-templates-cli target prune --auto --target-dir $sharedTarget
      }
      if ($exitCode -ne 0) { exit $exitCode }

      Write-Output "DAGU_STEP_DONE_OK:verify-win"
```

## 4. Shared Cache, Worktree Reuse & Fixed DAG Lifecycle

- **Shared `CARGO_TARGET_DIR` + `sccache` + `bque run --`**:
  - Prefer `pengj-templates-cli worktree target-dir --dir $baseRepo` to reuse the main worktree's warm `target/` cache (only fall back to `<ROOT>\.dagu-verify\target\<repo>` when the CLI is absent; never hardcode `.dagu-verify\target\<repo>` when `worktree target-dir` resolves a symlinked repo onto another drive). Never create disposable per-PR target directories and never delete the shared target directory.
  - **Self-Pruning & Host OS Schedule**: Always run `pengj-templates-cli target prune --auto --target-dir <sharedTarget>` at the end of both Windows and WSL2 verification steps (even on test failure, while respecting `.cargo-lock` and the 24h hot-protect window so retries stay incremental). Install the OS-level periodic sweep on the workstation (`pengj-templates-cli target schedule install --root <ROOT>`) so dormant repos and `.dagu-verify/target/*` never silently fill the disk.
  - Enable `$env:RUSTC_WRAPPER = "sccache"` when installed, and serialize heavy Rust builds through `bque run --` to prevent starving the host workstation.
  - **Full-Throttle Concurrency (No Defensive Throttling)**: **Strictly FORBID** hardcoding `CARGO_BUILD_JOBS=1/2/4`, `--build-jobs 1/2`, `-j 4/6`, or `--test-threads=2/4` in Dagu scripts. Leave concurrency unset so Cargo and `cargo-nextest` saturate all host threads; isolate GPU/wall-clock-sensitive tests strictly via `.config/nextest.toml` `test-groups` (`max-threads = 1`), never by throttling the entire build.
  - **Protect Shared `target/` Fingerprints & Prevent `.rmeta` Pollution**: Before running builds/tests against a shared `CARGO_TARGET_DIR`, run `cargo clean -p <changed_workspace_crates>` for the crates modified on the branch to avoid stale cross-branch `.rmeta` mismatches. Never override `CARGO_PROFILE_DEV_DEBUG`, `CARGO_PROFILE_TEST_DEBUG`, or force `$env:RUSTC_WRAPPER = ""`.
  - **Host Low-Memory Fast-Fail**: Before compiling, check host available physical RAM; if `< 3 GiB`, fail fast and route verification to cloud CI instead of thrashing the workstation.
  - **Consolidate `bque run` & Handle `exit 137` Properly**: Group sequential `clippy` + `nextest` commands within one `bque run` invocation instead of fragmenting into 3-4 separate queue waits. If `bque` Memory Guard terminates a run with `exit 137`, **never** slash `--build-jobs 1`—check for concurrent DAGs or WSL2 memory pressure and retry with `--weight heavy` (exclusive slot).
  - **Compact Signal-Only Output (Zero Download/Compile/PASS Noise)**: Always export `CARGO_TERM_QUIET=true`, `CARGO_TERM_PROGRESS_WHEN=never`, `NEXTEST_STATUS_LEVEL=slow`, `NEXTEST_FINAL_STATUS_LEVEL=flaky`, `NEXTEST_SHOW_PROGRESS=none`, `NEXTEST_NO_INPUT_HANDLER=1` (in both Windows `pwsh` and WSL2 `bash`) and pass `--quiet` to `git fetch`/`reset`/`clean`. This suppresses crate download, compile progress, and per-test `PASS` floods while preserving 100% of compiler/clippy/test errors, warnings, slow-test alerts, and the final summary (override ad-hoc with `-v`/`-vv` or `CARGO_TERM_QUIET=false` when debugging).
  - **No Plaintext Secrets in DAG YAML**: Never embed plaintext `GH_TOKEN` or API keys in DAG scripts; reuse the host's authenticated `gh` session or protected local credential files.
- **In-place Worktree Reuse (Keep on Failure, Clean on Pass)**:
  - Pin one worktree path per PR/Issue (`<ROOT>\.dagu-verify\worktrees\<repo>-pr-<num>`). For repositories with **submodules under Windows drive junctions**, replace `git worktree add` with `git clone --shared --no-checkout` + `--reference` (plus submodule init) to avoid worktree/junction path errors.
  - On failure, keep the worktree intact so retries run incremental rebuilds in seconds.
  - Only after all checks pass and the change is delivered, remove the worktree (`git worktree remove --force` + `git worktree prune`).
- **Fixed DAG Name Reuse & Cleanup**:
  - Reuse one fixed DAG name per PR/Issue (e.g., `verify-<repo>-pr-<num>`); update and re-trigger the same DAG on retries instead of creating timestamped duplicates.
  - After final acceptance and delivery, delete the temporary DAG via `DELETE /api/v1/dags/<name>`.

## 5. PC1 Windows + WSL2 Linux Dual-Environment Verification

Run both Windows native and Linux (WSL2 on the same PC1 host) verification inside the same DAG (sequentially or in two steps) to catch cross-platform path, shell, linker (`ld.lld`), and line-ending issues in seconds without waiting for cloud CI:

- **Step 1 (`verify-win`)**: Native Windows `pwsh` step using shared `CARGO_TARGET_DIR` + `sccache` + `bque run --`.
- **Step 2 (`verify-wsl`)**: Wrap the `wsl.exe` invocation inside Windows-side `bque run --scope wsl:<repo> -- wsl.exe -e bash -lc '...'` (because Windows `bque` and WSL2 `bque` maintain separate state directories; wrapping on the Windows side unifies both OSes into one host memory/CPU budget pool and prevents dual-OS `exit 137` collisions). Inside WSL2, use a persistent worktree and shared Linux `CARGO_TARGET_DIR` under `~/dagu-verify/target/<repo>` + `sccache`, ending with its own sentinel `echo "DAGU_STEP_DONE_OK:verify-wsl"`.

## 6. Remote Formatting Loop & Non-Interactive Windows Session Pitfalls

- **Remote `rustfmt` loop for `rustfmt`-less sandboxes**: When `cargo fmt --all -- --check` fails and the cloud sandbox lacks `rustfmt`, run `cargo fmt --all` directly on PC1 Dagu and emit a unified patch (`git diff`)—or push/sync the branch—then apply it cleanly. **Never** hand-edit formatting line by line from a check diff.
- **Headless / non-interactive Windows service session GPU tests**: Dagu runs inside a non-interactive Windows service session without an interactive desktop. When running GPU or headless L3 tests, explicitly set `$env:UNBOUND_TEST_GPU = "cpu"` (`UNBOUND_TEST_GPU=cpu`) to prevent Vulkan initialization from silently aborting with exit code `0xffffffff`.
{% else %}
# Dagu — 高性能 PC 远程算力节点调度规范

只要当前会话或环境已配置高性能 PC Dagu 节点（例如通过 Tailscale Funnel 暴露的 PC1，凭证位于 `~/.config/dagu_url` 与 `~/.config/dagu_token`），研发验证与最终验收**默认全走 Dagu（Windows + 同机 WSL2 Linux）**，直接替代慢速云端 CI。

## 1. 官方权威文档

- Dagu 官方总览与架构：https://docs.dagu.cloud/
- Workflow DAG 规范（v2.27+）：https://docs.dagu.cloud/writing-workflows/specs
- REST API 文档（`/api/v1`）：https://docs.dagu.cloud/server-api/rest-api

## 2. 强制 REST API（`/api/v1`）与健康探测

- 所有远程调用统一走 **`/api/v1`** 并携带 `Authorization: Bearer $DAGU_TOKEN`（凭证以 `chmod 600` 存放于 `~/.config/dagu_url` 与 `~/.config/dagu_token`，严禁在日志、Commit 或回复中输出明文）。
- **禁止**经 Tailscale Funnel / 公网反代调用 `/mcp`（Host 校验会触发 HTTP `403`）。
- 派发前先执行轻量连通性探测：

```bash
DAGU_URL=$(cat ~/.config/dagu_url)
DAGU_TOKEN=$(cat ~/.config/dagu_token)
curl -fsS -m 10 "$DAGU_URL/api/v1/health" >/dev/null
curl -fsS -m 10 -H "Authorization: Bearer $DAGU_TOKEN" "$DAGU_URL/api/v1/dags?perPage=1" >/dev/null
```

- **经实测验证的 Dagu v2.27+ REST 端点模板**（统一携带 `Authorization: Bearer $DAGU_TOKEN`）：
  1. **创建 / 更新 DAG Spec**：`POST /api/v1/dags`（`{"name":"<name>","spec":"<yaml>"}`）或 `PUT /api/v1/dags/{name}/spec`（`{"spec":"<yaml>"}`）
  2. **启动 DAG 运行**：`POST /api/v1/dags/{name}/start`（返回 `dagRunId`）
  3. **查询 Run 状态**：`GET /api/v1/dag-runs/{name}/{runId}`
  4. **读取步骤日志（真实路由）**：`GET /api/v1/dag-runs/{name}/{runId}/steps/{step}/log?stream=stdout|stderr`
  5. **删除临时 DAG**：`DELETE /api/v1/dags/{name}`

## 3. 经实测验证的 Dagu v2.27+ PowerShell 步级模板

编写 Windows 验证步骤时必须严格遵守以下 4 条硬规则：
1. **强制 `shell: pwsh` + `script: |`** —— **严禁使用 `command: powershell`**（Windows PowerShell 5.1 存在编码乱码、退出码吞没与 0 秒假绿缺陷）。
2. **强制使用 `working_dir`** —— 严禁使用已废弃的 `dir` 字段。
3. **强制 UTF-8 编码头 + `$ErrorActionPreference = "Stop"`** —— 置于每段 `script: |` 首部。
4. **强制 0 秒假绿哨兵标记** —— 在严格检查 `$LASTEXITCODE -eq 0` 后，脚本末尾输出唯一哨兵标记（如 `Write-Output "DAGU_STEP_DONE_OK:<step_name>"`）；轮询终态时**必须同时核验 `status == "succeeded"` 且步骤日志包含该哨兵标记**，彻底杜绝 0 秒静默假绿。

```yaml
steps:
  - name: verify-win
    working_dir: D:\pengj
    shell: pwsh
    script: |
      [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
      $OutputEncoding = [System.Text.Encoding]::UTF8
      $ErrorActionPreference = "Stop"
      $env:GIT_TERMINAL_PROMPT = "0"
      # 精简构建与测试输出：过滤下载/编译进度与常规 PASS 刷屏，100% 保留错误与警告
      $env:CARGO_TERM_QUIET = "true"
      $env:CARGO_TERM_PROGRESS_WHEN = "never"
      $env:NEXTEST_STATUS_LEVEL = "slow"
      $env:NEXTEST_FINAL_STATUS_LEVEL = "flaky"
      $env:NEXTEST_SHOW_PROGRESS = "none"
      $env:NEXTEST_NO_INPUT_HANDLER = "1"

      $baseRepo = "D:\pengj\<repo>"
      $wtPath   = "D:\pengj\.dagu-verify\worktrees\<repo>-pr-<num>"
      $sharedTarget = if (Get-Command pengj-templates-cli -ErrorAction SilentlyContinue) {
          $d = & pengj-templates-cli worktree target-dir --dir $baseRepo 2>$null
          if ($LASTEXITCODE -eq 0 -and $d) { $d.Trim() } else { "D:\pengj\.dagu-verify\target\<repo>" }
      } else {
          "D:\pengj\.dagu-verify\target\<repo>"
      }
      New-Item -ItemType Directory -Force -Path (Split-Path $wtPath), $sharedTarget | Out-Null
      $env:CARGO_TARGET_DIR = $sharedTarget
      if (Get-Command sccache -ErrorAction SilentlyContinue) { $env:RUSTC_WRAPPER = "sccache" }

      # 主机物理可用内存 < 3 GiB 时快速失败并切换云端 CI
      $availKb = (Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory
      if ($availKb -lt 3145728) { Write-Error "主机物理可用内存 < 3 GiB，快速中止 Dagu 验证并切换云端 CI。"; exit 2 }

      # 就地复用 worktree（失败保留供增量重试，通过交付后再清理）
      if (-not (Test-Path (Join-Path $wtPath ".git"))) {
          git -C $baseRepo fetch --quiet origin <branch>
          git -C $baseRepo worktree prune
          git -C $baseRepo worktree add --quiet --detach $wtPath FETCH_HEAD
      } else {
          git -C $wtPath fetch --quiet origin <branch>
          git -C $wtPath reset --hard --quiet FETCH_HEAD
          git -C $wtPath clean -fdq -e target
      }

      Set-Location $wtPath
      # 共享 CARGO_TARGET_DIR 验证前对变更 workspace crate 执行 cargo clean -p，避免跨分支 .rmeta 污染
      # cargo clean -p <changed_crate_1> -p <changed_crate_2>
      if (Get-Command bque -ErrorAction SilentlyContinue) {
          bque run -- cargo nextest run --workspace
      } else {
          cargo nextest run --workspace
      }
      $exitCode = $LASTEXITCODE
      if (Get-Command pengj-templates-cli -ErrorAction SilentlyContinue) {
          & pengj-templates-cli target prune --auto --target-dir $sharedTarget
      }
      if ($exitCode -ne 0) { exit $exitCode }

      Write-Output "DAGU_STEP_DONE_OK:verify-win"
```

## 4. 共享缓存、就地 Worktree 复用与固定 DAG 生命周期

- **共享 `CARGO_TARGET_DIR` + `sccache` + `bque run --`**：
  - 优先调用 `pengj-templates-cli worktree target-dir --dir $baseRepo` 与主工作树共用热 `target/`（仅当 CLI 缺失时才兜底 `<ROOT>\.dagu-verify\target\<repo>`，严禁对符号链接到其他盘的仓库硬编码 `.dagu-verify\target\<repo>` 导致跨盘重复占满主力盘）；严禁新建一次性 `--target-dir` 或删除共享 `target/`。
  - **验证收尾自清理 + 本机 OS 定时防线**：Windows 与 WSL2 验证步骤结束前（含失败路径）统一执行 `pengj-templates-cli target prune --auto --target-dir <sharedTarget>`（遵守 `.cargo-lock` 非阻塞避让与 24h 热保护窗，不影响下一轮秒级增量重试）；并在物理机 Windows 与 WSL2 内分别执行 `pengj-templates-cli target schedule install --root <ROOT>` 建立 OS 级无人值守定时清扫，彻底防止沉睡仓库与 `.dagu-verify/target/*` 静默撑爆磁盘。
  - 若本机已安装 `sccache`，自动启用 `$env:RUSTC_WRAPPER = "sccache"`；重型构建统一通过 `bque run --` 排队调度，避免打爆物理机。
  - **满血并发红线（严禁防御性砍线程）**：**严禁**在 Dagu 脚本中硬编码 `CARGO_BUILD_JOBS=1/2/4`、`--build-jobs 1/2`、`-j 4/6` 或 `--test-threads=2/4`。默认不设并发上限，让 Cargo 与 `cargo-nextest` 吃满主机全部线程；GPU/壁钟敏感用例一律通过仓库 `.config/nextest.toml` 的 `test-groups`（`max-threads = 1`）精确串行，绝不允许全局砍线程。
  - **保护共享 `target/` 编译指纹与防 `.rmeta` 污染**：在共享 `CARGO_TARGET_DIR` 验证段前，先对本次变更的 workspace crate 执行 `cargo clean -p <crates>`（避免跨分支 `.rmeta` 污染）；严禁私自覆写 `CARGO_PROFILE_DEV_DEBUG`、`CARGO_PROFILE_TEST_DEBUG` 或强制清空 `$env:RUSTC_WRAPPER = ""`。
  - **主机低内存快速失败**：编译前探测主机物理可用内存，若 `< 3 GiB` 立即快速失败并切回云端 CI，避免打垮主机。
  - **合并 `bque run` 与规范 `exit 137` 处置**：单步内连续的 `clippy` + `nextest` 应合并进单次 `bque run`，避免拆成 3~4 次独立排队。遇到 `bque` Memory Guard `exit 137` 强杀时，**严禁**靠砍 `--build-jobs 1` 绕过，应排查主机并发 DAG 或 WSL2 内存占用并改用 `--weight heavy` 独占重试。
  - **高信噪比精简输出（过滤下载/编译/`PASS` 刷屏，不丢错误与警告）**：在 Windows `pwsh` 与 WSL2 `bash` 步骤统一注入 `CARGO_TERM_QUIET=true`、`CARGO_TERM_PROGRESS_WHEN=never`、`NEXTEST_STATUS_LEVEL=slow`、`NEXTEST_FINAL_STATUS_LEVEL=flaky`、`NEXTEST_SHOW_PROGRESS=none`、`NEXTEST_NO_INPUT_HANDLER=1`，并对 `git fetch`/`reset`/`clean` 传递 `--quiet`；仅屏蔽依赖下载、编译进度与逐条 `PASS` 刷屏，100% 保留编译器/Clippy/测试错误、告警、慢测提示与汇总（排查构建脚本时可临时加 `-v`/`-vv` 或 `CARGO_TERM_QUIET=false` 覆盖）。
  - **严禁在 DAG YAML 写入明文凭证**：禁止在脚本中硬编码明文 `GH_TOKEN` 或 API Key，统一复用本机已登录的 `gh` 会话或受保护凭证文件。
- **就地 Worktree 复用（失败保留，通过再清）**：
  - 同一 PR/Issue 固定使用 `<ROOT>\.dagu-verify\worktrees\<repo>-pr-<num>`，禁止每次删除重建；含 **submodule** 的仓库在 Windows 盘符联接下改用 `git clone --shared --no-checkout` + `--reference`（配合子模块检出）避开 worktree 联接路径冲突。
  - 验证失败时保留 worktree 以复用增量指纹；仅在全部验证通过并完成交付后执行 `git worktree remove --force` 与 `git worktree prune`。
- **固定 DAG 名复用与收尾清理**：
  - 同一 PR/Issue 固定复用单个 DAG 名称（如 `verify-<repo>-pr-<num>`），重试时直接更新并再次触发，禁止生成时间戳僵尸 DAG。
  - 交付完成后调用 `DELETE /api/v1/dags/<name>` 清理临时 DAG。

## 5. PC1 Windows + WSL2 Linux 双环境核验范式

在同一 DAG 中串联 Windows 原生与同机 WSL2 Linux 两步验证，秒级覆盖跨平台路径、Shell、链接器（`ld.lld`）与换行符差异，无需等待慢速云端 CI：

- **步骤 1（`verify-win`）**：Windows 原生 `pwsh` 步骤，走共享 `CARGO_TARGET_DIR` + `sccache` + `bque run --`。
- **步骤 2（`verify-wsl`）**：在 `shell: pwsh` 步骤外层统一使用 Windows 侧 `bque run --scope wsl:<repo> -- wsl.exe -e bash -lc '...'` 包裹（Windows 侧 `bque` 与 WSL2 侧 `bque` 状态目录彼此隔离，外层纳管可将双侧重任务并入同一主机内存/CPU 预算池，杜绝双开碰撞触发 `exit 137`）。WSL2 内部使用持久化 worktree 与共享 Linux `CARGO_TARGET_DIR`（`~/dagu-verify/target/<repo>` + `sccache`），末尾同样输出独立哨兵 `echo "DAGU_STEP_DONE_OK:verify-wsl"` 并校验。

## 6. 无 `rustfmt` 沙盒远程格式化与非交互 Windows 会话避坑

- **无 `rustfmt` 沙盒的远程格式化闭环**：若 `cargo fmt --all -- --check` 失败且云端沙盒未安装 `rustfmt`，直接在 PC1 Dagu 跑 `cargo fmt --all` 输出 unified patch（`git diff`）回合（或同步分支），**严禁人工对照 diff 逐行手改格式**。
- **非交互 Windows 服务会话跑 GPU / 无头 L3 测试**：Dagu 运行在无交互桌面的 Windows 服务会话中，执行 GPU 或无头 L3 测试时必须显式设置 `$env:UNBOUND_TEST_GPU = "cpu"`（`UNBOUND_TEST_GPU=cpu`），避免 Vulkan 初始化因缺少交互桌面以 `0xffffffff` 静默中止。
{% endif %}
<!-- PENGJ_TEMPLATE_END -->

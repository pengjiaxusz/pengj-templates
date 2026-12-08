# 本机 Dagu 远程算力节点调用、缓存复用与排障规范

本参考文档规范在命中硬件/平台不兼容（Windows/Win32/GPU）或大型重依赖全量构建硬条件时，如何通过 REST API 安全、极速、高复用、无污染地调度用户本机 Dagu 节点执行验证。

---

## 一、接入授权与端点约束

1. **默认授权判定**：只要用户在配置或当前对话中**同时提供了 Funnel HTTPS 地址与 Dagu API Key**（包括用户直接粘贴 `tailscale funnel 8080` 输出与 Dagu UI 的 MCP 配置片段），即视为明确授权，自动提取 `https://<...>.ts.net` 与 `dagu_...` 并落盘至 `~/.config/dagu_url` 与 `~/.config/dagu_token`（`chmod 600`）。
2. **强制走 REST API（`/api/v1`）**：所有远程调用一律走 `/api/v1` 端点，**禁止走 `/mcp` 端点**（避免公网反代 Host 校验触发 `403`）。
3. **缺参索要**：当任务命中硬条件需要调用 Dagu（或用户明确指定用 Dagu）但本地无凭证且对话未提供时，直接向用户索要 Funnel HTTPS 地址与 Dagu API Key。

---

## 二、连通性健康检查与排障引导

首次派发验证前，先执行轻量探测（命令中不打印明文 Token）：

```bash
DAGU_URL=$(cat ~/.config/dagu_url)
DAGU_TOKEN=$(cat ~/.config/dagu_token)

curl -fsS -m 10 "$DAGU_URL/api/v1/health" >/dev/null
curl -fsS -m 10 -H "Authorization: Bearer $DAGU_TOKEN" "$DAGU_URL/api/v1/dags?perPage=1" >/dev/null
```

按探测结果处理：
- **连接超时 / DNS 失败 / 拒绝连接**：告知用户当前无法连上本机 Dagu，引导用户在本机确认已运行 `dagu start-all`，并在另开管理员终端运行 `tailscale funnel 8080`（确认输出 `https://<machine>.<tailnet>.ts.net/ -> http://127.0.0.1:8080`）后回复继续。
- **返回 HTTP `502 Bad Gateway`**：说明 Tailscale Funnel 公网通道已通，但本机 `127.0.0.1:8080` 的 Dagu 服务未启动，提示用户本机运行 `dagu start-all`。
- **返回 HTTP `401` / `403`**：提示检查 API Key 是否完整正确，或在浏览器打开 `http://127.0.0.1:8080` → **API Keys** 将该 Key 角色设为 **「开发者 - DAG 增删改查与执行」**。

---

## 三、云端预检前置（Pre-Flight Gate，禁把低级错误甩给 Dagu）

向 Dagu 派发任务前，**必须先在云端沙箱完成**以下秒级检查，避免浪费本机编译与排队时间：
1. 代码格式化检查（如 `cargo fmt --check`）。
2. 语言/依赖/静态规则门禁（如 `just gate-check`、`just dep-guard`）。
3. 跨平台代码的类型检查与 lint（如 `cargo check` / `cargo clippy`），消灭 `unreachable pattern`、未使用变量、语法/类型错误后再上本机。

---

## 四、极速复用铁律（杜绝冷编译、删 Worktree 与全量重跑）

### 1. 持久化共享构建缓存（严禁一次性 `target` 与删 `target`）
- **禁止**在 Dagu 脚本中使用一次性 `--target-dir`（如 `target-348`），**禁止**把 `target` 放在会被清理的 worktree 内部，**禁止**在脚本末尾 `Remove-Item $targetDir`！
- 必须使用**跨 worktree、跨轮次持久化的共享 `CARGO_TARGET_DIR`（优先与主工作树共用，严禁重复堆副本）**：
  1. **首选**：优先调用 `pengj-templates-cli worktree target-dir --dir $baseRepo` 获取主工作树共享 `target/`（与本地开发 100% 共用热缓存，不额外占盘），并配合本机 `bque run --` 全局串行排队避免与本地编译冲突；
  2. **仅当无 `pengj-templates-cli` 或项目无共享目录配方时兜底**：固定使用 `<ROOT>\.dagu-verify\target\<repo>`，**严禁**硬编码覆盖或新建 `target-<repo>` 等散落目录。
- 自动检测 `sccache`：若本机已安装 `sccache`，自动设置 `$env:RUSTC_WRAPPER = "sccache"`，最大化复用编译缓存。

### 2. Worktree 与 Submodule 就地复用（失败保留，通过再清）
- 同一 Issue/PR 统一固定使用 `<ROOT>\.dagu-verify\worktrees\<repo>-issue-<num>`（或 `<repo>-pr-<num>`）。
- **已存在时严禁删除重建，必须就地复用**：
  - 主仓库：执行 `git -C $wtPath reset --hard <base_sha>` 与 `git -C $wtPath clean -fd -e target`（保留未被改动的源文件 mtime 与 Cargo 增量指纹）；仅当 `wtPath` 不存在或 `.git` 损坏时才 `git worktree add --detach`。
  - Submodule（如 `submodules\<sub_name>`）：若目录已存在，直接 `git -C $subPath checkout --detach <sub_sha>`（缺提交时再 `git -C $subPath fetch`），**严禁每次 `Remove-Item` 后重新 `git clone --local`**！
- **生命周期**：**验证失败时保留 worktree** 供下一轮秒级增量重试；仅当全部验证**通过**（或关联 PR/Issue 闭环）时再执行 `git worktree remove --force` 与 `git worktree prune`。

### 3. 失败复测优先（Targeted-First / Fast-Fail）
- 若上一轮在多百个测试中仅少数用例或单个门禁失败（如 538 个用例中 537 通过、1 失败），下一轮重试**必须先单独复测失败项**（如 `cargo nextest run --bin <bin_name> <failed_test_filter>`）。
- 只有失败项复测通过后，才继续执行剩余的全量套件（`headless-smoke`、`test-non-ui`、`test-ctl` 等），避免每次微调都白等 1~2 分钟全量测试。

---

## 五、单次通信传输策略（Patch 优先 + Fetch 兜底）

1. **策略 A：Patch 优先（默认首选，单次 DAG 请求闭环）**
   - 在云端沙箱生成相对最近远端基线提交 `<base_sha>` 的补丁：`git diff --binary <base_sha> | base64 -w 0`。
   - 将 Base64 补丁、`<base_sha>`、目标仓库与子模块 SHA、固定 Worktree 路径以及验证命令封装进 DAG 脚本；远端就地 `reset --hard <base_sha>` → 更新子模块 → `git apply --binary` → 执行验证。
2. **策略 B：远端分支 Fetch 兜底**
   - 当补丁体积过大、包含大型二进制资产或分支已推送到远端时，在就地复用的 `worktree` 内执行 `git fetch origin <branch>` + `git reset --hard FETCH_HEAD` 后跑验收。

### 复用模板参考（Windows PowerShell 关键片段）

```powershell
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8
$ErrorActionPreference = "Stop"
$env:GIT_TERMINAL_PROMPT = "0"
$env:CARGO_TERM_QUIET = "true"
$env:CARGO_TERM_PROGRESS_WHEN = "never"
$env:NEXTEST_STATUS_LEVEL = "slow"
$env:NEXTEST_FINAL_STATUS_LEVEL = "flaky"
$env:NEXTEST_SHOW_PROGRESS = "none"
$env:NEXTEST_NO_INPUT_HANDLER = "1"

$repoRoot = "<YOUR_DAGU_REPO_ROOT>"
$baseRepo = Join-Path $repoRoot "<repo>"
$wtPath = Join-Path $repoRoot ".dagu-verify\worktrees\<repo>-issue-<num>"
# 优先复用主工作树共享 target/，仅当 CLI 缺失时兜底到 .dagu-verify\target\<repo>
$sharedTarget = if (Get-Command pengj-templates-cli -ErrorAction SilentlyContinue) {
    $d = & pengj-templates-cli worktree target-dir --dir $baseRepo 2>$null
    if ($LASTEXITCODE -eq 0 -and $d) { $d.Trim() } else { (Join-Path $repoRoot ".dagu-verify\target\<repo>") }
} else {
    (Join-Path $repoRoot ".dagu-verify\target\<repo>")
}
New-Item -ItemType Directory -Force -Path (Split-Path $wtPath), $sharedTarget | Out-Null
$env:CARGO_TARGET_DIR = $sharedTarget
if (Get-Command sccache -ErrorAction SilentlyContinue) { $env:RUSTC_WRAPPER = "sccache" }

# 1. 就地复用或创建 worktree（禁止每次删掉重建）
if (-not (Test-Path (Join-Path $wtPath ".git"))) {
    git -C $baseRepo worktree prune
    git -C $baseRepo worktree add --quiet --detach $wtPath $baseSha
} else {
    git -C $wtPath reset --hard --quiet $baseSha
    git -C $wtPath clean -fdq -e target
}

# 2. 就地更新 submodule（禁止每次删掉重新 clone）
$subPath = Join-Path $wtPath "submodules\<sub_name>"
if (Test-Path (Join-Path $subPath ".git")) {
    git -C $subPath checkout --detach $subSha 2>$null
    if ($LASTEXITCODE -ne 0) {
        git -C (Join-Path $repoRoot "<sub_name>") fetch origin 2>$null
        git -C $subPath fetch (Join-Path $repoRoot "<sub_name>") $subSha 2>$null
        git -C $subPath checkout --detach $subSha
    }
} else {
    git -C $wtPath submodule update --init --recursive
}
```

---

## 六、Dagu v2.27+ DAG 编写与生命周期铁律

1. **目录字段使用 `working_dir`**：Dagu v2.27+ 步级工作目录字段统一使用 `working_dir`（严禁使用已废弃的 `dir` 字段）。
2. **Windows PowerShell UTF-8 防乱码**：脚本首行必须加上：
   ```powershell
   [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
   $OutputEncoding = [System.Text.Encoding]::UTF8
   $ErrorActionPreference = "Stop"
   ```
3. **严格串行防打爆物理机**：同一时刻最多允许 1 个重型验证 DAG 在本机运行；若仓库内置 `bque` 队列工具则通过 `bque` 排队，否则由验证子 Agent 串行轮询等待上一任务结束再提交。
4. **固定 DAG 名称复用与收尾清理（禁止时间戳刷屏）**：
   - 同一 Issue/PR 复用固定 DAG 名称（如 `verify-<repo>-issue-<num>` 或 `verify-<repo>-pr-<num>`），重试时直接更新该 DAG 并再次触发执行，**禁止**每次重试都新建带随机时间戳的 DAG；
   - 轮询 `GET /api/v1/dags/<name>` 状态直至终态并拉取步骤日志；
   - **仅在整单验证全部通过并完成交付后**，清理本机临时 `worktree` 并调用 `DELETE /api/v1/dags/<name>` 删除临时 DAG，避免面板堆积僵尸记录。

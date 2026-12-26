<!-- PENGJ_TEMPLATE_START -->
{% if options["repo_lang"] == "en" -%}
# L0 Swarm Dispatch, Concurrency & Handoff Playbook

Operational playbook for **L0 `Goal Director`** running atop `agent-bus` (`scripts/bus`).

## 1. Capacity Check & Smart Weighting

Before every wave, run read-only capacity inspection (never probe via `dispatch`):
```bash
bus accounts --refresh --json
```
- **Respect Effective Concurrency**: `K = min(available_slots, file_disjoint_frontier_tracks)`. Never dispatch extra tracks that touch overlapping modules or shared lockfiles.
- **Weight Tagging (Gradual Shedding)**:
  - `Discovery Scout` / `Independent Judge` / `Skill Evolver`: `--weight small`
  - Single-module `/go` track or lightweight `Racer` spike: `--weight medium`
  - Multi-crate `/go` refactor or `Consolidator`: `--weight large --timeout 5400 --stall 900 --active-stall 1800`
- **Quota Efficiency**: Let `agent-bus` prioritize accounts with `WASTE` (expiring weekly quota) and healthy `HEAD` headroom automatically; never pin an account unless isolating a special environment.

## 2. Prompt Packaging for L1 Workers

Every `--prompt-file` written by L0 must stay concise and self-contained (zero source-code dumps):
1. **Skill Prefix**: First line explicitly mounts the exact skill (`@gh /go`, `@gh /go /qa-accept`, `@gh` + `skill-evolver`, etc.).
2. **Goal Pointer**: Link to the pinned GitHub Goal Issue + Milestone + target repo/branch.
3. **Hard Scope Fence**: Explicit list of owned directories/modules and forbidden paths so parallel tracks stay file-disjoint.
4. **Local Subagent Encouragement**: Explicitly remind every L1 `Remote Worker` to use its own parallel `Local Subagent` pool (L2) to keep its main context lean.
5. **Compact Receipt Contract**: Require a `<= 15`-line final summary (PR URL, merge status, measured delta, and any `S0/S1` or repeated-failure evolution signal).

## 3. Merge Strategy (Throughput Without Rebase Churn)

- **Disjoint Tracks (Default)**: Each `/go` `Track Commander` owns a non-overlapping module/crate boundary and self-merges directly to `main` (per `/go` Stage 3).
- **Coupled Cross-Track Changes**: When `>= 2` parallel tracks must modify shared interfaces or config files, instruct each track to stop at a green PR (no direct merge). Once all coupled PRs are green, L0 dispatches **1 dedicated `Consolidator` worker** (`--weight large`) to merge them in order, run full-workspace default + all-features regression, and report back.

## 4. Watchdog Hygiene & Zero Polling Waste

- Trust Watchdog's 15s zero-token monitoring; **never** loop `bus read` while workers are running.
- On `stalled` callback, check `activity=`: if `active_generating` or `subagent_running`, run `bus watch extend <tabId> --add 1800` instead of interrupting.
- On `completed` callback: run `bus read <tabId> --last` -> verify PR/evidence landed -> immediately run `bus close <tabId>` to free the slot and prevent orphan tabs (resets in place to a blank idle tab by default: held under the parent for reuse by the next `bus dispatch --parent` when parent-owned, or moved to the global idle pool on quota limits, TTL expiry, or explicit `--release-global`; **never pass `--force-close` on routine cleanup to bypass the Warm Idle Pool**—use `--force-close` only for broken, stuck, or corrupted tabs).
- At round boundaries, run `bus watch prune`.

## 5. L0 Proactive Hot Handoff & Overnight `bus poll`

- **Active Handoff**: When L0 hits `>= 2` context compactions or `25-30` turns, write a 4-section briefing (Red Lines, Goal Issue URL, Round Snapshot, In-Flight Watches) and execute:
  ```bash
  bus parent handoff <oldTabId> --prompt-file /tmp/goal-handoff.md --weight medium --label "goal-director-rN" --json
  ```
- **Overnight / Multi-Day Zero-Token Mode**: Instead of keeping an idle L0 tab waiting across long windows, register a declarative `bus poll` rule (`github_query` on the Goal Milestone or `command` running `gh-issue-ops.mjs frontier --json`) with `maxConcurrent: 1` and `dispatch_new` to wake a fresh L0 `Goal Director` only when new frontier work or round completion is detected.
{%- else -%}
# L0 并发编排、防踩踏、热交接与 `bus poll` 手册

供运行在 `agent-bus`（`scripts/bus`）上的 **L0 `Goal Director`** 按步执行。

## 1. 算力盘点与体量标注

每波派单前一律只读查容量（严禁用 `dispatch` 探活）：
```bash
bus accounts --refresh --json
```
- **严守有效并发上限**：`K = min(可用槽位, 文件无交集的独立前沿轨道数)`。绝不为凑并发数把多个 Worker 派到重叠模块或公共锁文件上制造 rebase 返工。
- **分级 `--weight` 标注（配合网关渐进配额交接）**：
  - `Discovery Scout` / `Independent Judge` / `Skill Evolver`：`--weight small`
  - 单模块 `/go` 轨道或轻量 `Racer` 原型：`--weight medium`
  - 多 crate 重型 `/go` 或 `Consolidator` 收口：`--weight large --timeout 5400 --stall 900 --active-stall 1800`
- **周额防浪费**：交给网关按 `WASTE`（临期必浪费周额）与 `HEAD` 余量自动选号，非必要不硬绑账号。

## 2. L1 Worker 派单 Prompt 封装规范

L0 写入 `/tmp/prompt-*.md` 时保持精简（严禁塞业务源码）：
1. **首行技能前缀**：显式挂载目标技能（`@gh /go`、`@gh /go /qa-accept`、`@gh` + `skill-evolver` 等）。
2. **唯一事实源指针**：附置顶 Goal Issue URL、Milestone 名与目标仓库/默认分支。
3. **硬作用域围栏**：明确列出本轨道负责的目录/模块与禁碰路径，确保并行轨道零交集。
4. **鼓励 L2 内部并发**：明确指示对方善用本会话 `Local Subagent` 并发推进、保持自身主上下文精简。
5. **精炼回执契约**：要求最终回复仅输出 `≤ 15` 行摘要（PR 链接、合入态、实测指标变化，以及是否触发 `S0/S1` 或重复报错进化信号）。

## 3. 合入策略（高吞吐且零连环撞车）

- **文件/模块无交集轨道（默认）**：各 `/go` `Track Commander` 各自走完自验与远程 CI 后**直接线性合入 `main`**，最大化并行吞吐。
- **跨轨耦合轨道**：若 `≥ 2` 条并行轨道不可避免触及公共接口或全局配置，则要求各自停在绿灯 PR；全部齐活后由 L0 派 **1 个专职 `Consolidator` Worker**（`--weight large`）顺序合入并跑全工作区双维度回归测试。

## 4. Watchdog 卫生与零空转轮询

- 信任 Watchdog 15s 零 Token 巡检，**严禁**在 Worker 运行中高频轮询 `bus read`。
- 收到 `stalled` 回调先看 `activity=`：若为 `active_generating` / `subagent_running`，优先 `bus watch extend <tabId> --add 1800` 续期而非误杀。
- 收到 `completed` 回调：`bus read <tabId> --last` 核对产物落袋 → 立刻 `bus close <tabId>` 释放并发位并防孤儿标签页（默认优先原地重置为空白空闲待命页：有父归属时优先暂留为主代理专属待命页供下一波 `bus dispatch --parent` 复用，配额受限/超时/显式 `--release-global` 时自动归入全局空闲待命页；**严禁常规收尾顺手加 `--force-close` 绕过 Warm Idle Pool 走老路**，仅在标签页异常/卡死/损坏确需彻底销毁时才加 `--force-close`）；每轮结束执行 `bus watch prune`。

## 5. L0 主动热交接与通宵 `bus poll`

- **主动热交接**：L0 触发 `≥ 2` 次压缩或累计 `25–30` 轮时，写好标准 4 段式交接简报（红线、Goal Issue 链接、当前轮次快照、在途监听清单），单步原子移交：
  ```bash
  bus parent handoff <oldTabId> --prompt-file /tmp/goal-handoff.md --weight medium --label "goal-director-rN" --json
  ```
- **通宵 / 多日零 Token 守候**：长周期目标不必让 L0 一直挂窗空等，可配置声明式 `bus poll`（用 `github_query` 盯 Goal Milestone 或 `command` 跑 `gh-issue-ops.mjs frontier --json`，配合 `maxConcurrent: 1` 与 `dispatch_new`），仅在前沿解冻或轮次就绪时零成本唤醒新 L0 接力。
{%- endif %}
<!-- PENGJ_TEMPLATE_END -->

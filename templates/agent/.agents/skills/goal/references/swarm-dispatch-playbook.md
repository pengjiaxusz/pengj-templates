<!-- PENGJ_TEMPLATE_START -->
{% if options["repo_lang"] == "en" -%}
# L0 Dual-Track Swarm Dispatch, Adversarial Wayfinding & Handoff Playbook

Operational playbook for **L0 `Goal Director`** running atop `agent-bus` (`scripts/bus`).

## 1. Capacity Check & Dual-Track Slot Allocation

Always inspect capacity via read-only query before dispatching (never probe with `dispatch`):
```bash
bus accounts --refresh --json
```
- **Dual-Track Slot Allocation**:
  - First allocate up to `K_exec = min(available_slots, file_disjoint_ready_frontier_tracks)` to **Track B (`Track Commander` `@gh /go`)** so finalized specs land immediately with zero file collisions.
  - Allocate remaining spare slots (`1-2` concurrent) to **Track A (`Horizon Explorer` or `Wayfinder Lead`)** so next-epoch sub-directions are refined in parallel without stalling execution.
- **Weight Tagging (pairs with progressive quota handoff)**:
  - `Horizon Explorer` / `Independent Judge` / `North Star Auditor` / `Skill Evolver`: `--weight small`
  - `Goal Bootstrapper` / `Wayfinder Lead` / single-module `/go` track / lightweight `Racer`: `--weight medium`
  - Multi-crate heavy `/go` track or `Consolidator`: `--weight large --timeout 5400 --stall 900 --active-stall 1800`
- **Quota Efficiency**: Let the gateway auto-select accounts prioritizing expiring `WASTE` weekly quota and `HEAD` headroom; avoid pinning accounts unless required.

## 2. L1 Role Dispatch Templates (Keep `/tmp/prompt-*.md` Minimal)

Never stuff business source code into L0 prompts. Every `/tmp/prompt-*.md` must include:
1. **Skill Prefix**: Explicit target role & skills (`@gh`, `@gh /go`, `@gh` + `wayfinder` + `grill-with-docs`, `@gh` + `skill-evolver`).
2. **Single Source of Truth Pointer**: Pinned Goal Issue URL, relevant sub-goal Milestone / `wayfinder:map`, and target repo / default branch.
3. **Role-Specific Contract**:
   - **`Goal Bootstrapper` (Phase 0)**: Act as Proxy-Human; spawn L2 `Scout` + `Griller` (`grill-with-docs`) in strict context isolation to distill the user's raw notes into the pinned Goal Issue (North Star, Taste & Invariants, Epoch 1 Seed Fog). Do not write a full static roadmap.
   - **`Horizon Explorer` (Step 1)**: Inspect latest `main` (via L2 `Scout`) + Goal Issue `Living Fog of War` + previous epoch emergent signals; optionally run 1-2 adversarial Proxy-Human vs. Strategist turns; propose `1-3` highest-leverage sub-directions for the current stage, invalidate stale fog, prune off-mission ideas to `Out of Scope`, and update the Goal Issue.
   - **`Wayfinder Lead` (Step 2)**: Hold the Goal Issue constitution as **Proxy-Human**; spawn L2 subagents to run **`wayfinder` + `grill-with-docs` + `research` + `prototype`** (never self-Q&A in one context). Converge the assigned sub-direction into committed ADRs, Glossary updates, finalized Spec, and conflict-free frontier tickets; feed any unripe deeper questions back into `Living Fog of War` instead of force-splitting them.
   - **`Track Commander` (Step 3)**: Mount `@gh /go` with finalized Spec/ADR/ticket pointers (enter `/go` finalized-spec fast-track; skip redundant grilling) and a hard file-scope fence ensuring zero overlap with sibling tracks. Report any newly discovered structural gaps or emergent modules in the final receipt.
4. **Concise Receipt Contract**: Require a `<= 15`-line final reply containing: PR/Issue links, landed state, measured deltas, **emergent signals for `Living Fog of War`**, and whether an evolution signal triggered.

## 3. Merge Strategy (High Throughput, Zero Collisions)

- **File-Disjoint Tracks (Default)**: Each `/go` `Track Commander` runs self-verification and remote CI, then **self-merges linearly to `main`**.
- **Cross-Track Coupled Tracks**: If `>= 2` parallel tracks inevitably touch shared interfaces or global manifests, stop each at a green PR; once all are green, L0 dispatches **1 dedicated `Consolidator`** (`--weight large`) to merge sequentially and run full-workspace regression.

## 4. Watchdog Hygiene & Warm Idle Pool Recycling

- Trust the Watchdog's 15s zero-token polling; **never** poll `bus read` in a tight loop while workers run.
- On `stalled` callback, check `activity=`: if `active_generating` or `subagent_running`, extend with `bus watch extend <tabId> --add 1800` instead of killing live work.
- On `completed` callback: verify outputs with `bus read <tabId> --last` -> immediately run `bus close <tabId>` to free the slot and prevent orphan tabs (by default it resets in place to a blank idle tab: parent-owned tabs stay reserved for the parent's next `bus dispatch --parent` and automatically fall back to the global idle pool on quota limits, TTL expiry, or explicit `--release-global`; **never add `--force-close` on routine cleanup to bypass the Warm Idle Pool**—use `--force-close` only when a tab is broken, stuck, or corrupted); run `bus watch prune` at the end of each epoch.

## 5. L0 Proactive Handoff & Overnight `bus poll`

- **Proactive Handoff**: After `>= 2` compactions or `25-30` turns, write a 4-section handoff brief (L0 red lines, Goal Issue URL, current epoch & dual-track snapshot, active watch list) and hand off atomically:
  ```bash
  bus parent handoff <oldTabId> --prompt-file /tmp/goal-handoff.md --weight medium --label "goal-director-eN" --json
  ```
- **Overnight / Multi-Day Zero-Token Waiting**: Configure declarative `bus poll` (`github_query` watching the Goal Milestone/Issue or `command` running `gh-issue-ops.mjs frontier --json`, with `maxConcurrent: 1` and `dispatch_new`) to wake a fresh L0 only when frontiers unfreeze or an epoch completes.
{%- else -%}
# L0 双轨并发编排、双代理对抗寻路、热交接与 `bus poll` 手册

供运行在 `agent-bus`（`scripts/bus`）上的 **L0 `Goal Director`** 按步执行。

## 1. 算力盘点与双轨槽位分配

每波派单前一律只读查容量（严禁用 `dispatch` 探活）：
```bash
bus accounts --refresh --json
```
- **探索/施工双轨配槽**：
  - 优先为 **Track B（`Track Commander` `@gh /go`）** 分配 `K_exec = min(可用槽位, 文件无交集的就绪前沿轨道数)`，确保已定稿方案零冲突极速落地。
  - 若账号池仍有空闲槽位，同步分配 `1–2` 路给 **Track A（`Horizon Explorer` 或 `Wayfinder Lead`）**，提前为下一波小方向探路细化，实现双轨流水线重叠。
- **分级 `--weight` 标注（配合网关渐进配额交接）**：
  - `Horizon Explorer` / `Independent Judge` / `North Star Auditor` / `Skill Evolver`：`--weight small`
  - `Goal Bootstrapper` / `Wayfinder Lead` / 单模块 `/go` 轨道 / 轻量 `Racer`：`--weight medium`
  - 多 crate 重型 `/go` 或 `Consolidator` 收口：`--weight large --timeout 5400 --stall 900 --active-stall 1800`
- **周额防浪费**：交给网关按 `WASTE`（临期必浪费周额）与 `HEAD` 余量自动选号，非必要不硬绑账号。

## 2. L1 角色派单 Prompt 封装规范（`/tmp/prompt-*.md` 极简原则）

严禁向 L0 prompt 塞业务源码。每份 `/tmp/prompt-*.md` 必须包含：
1. **首行技能前缀**：显式挂载目标角色与技能（`@gh`、`@gh /go`、`@gh` + `wayfinder` + `grill-with-docs`、`@gh` + `skill-evolver`）。
2. **唯一事实源指针**：附置顶 Goal Issue URL、对应子目标 Milestone / `wayfinder:map` 与目标仓库/默认分支。
3. **分角色任务契约**：
   - **`Goal Bootstrapper`（Phase 0）**：扮演“代理人类”，在严格上下文隔离下派 L2 `Scout` + `Griller`（`grill-with-docs`）把用户零散文字与仓库现状提炼为置顶 Goal Issue（北极星、品味与红线、Epoch 1 种子迷雾），不画死全生命周期静态路线图。
   - **`Horizon Explorer`（Step 1）**：派 L2 `Scout` 摸底最新 `main` 真实能力，对照北极星、Goal Issue 的 `Living Fog of War` 与上轮施工回流信号（可内部双代理对抗 1–2 轮），提出当前阶段杠杆率最高的 `1–3` 个小方向，废弃过时迷雾、剪枝偏离方向到 `Out of Scope` 并更新 Goal Issue。
   - **`Wayfinder Lead`（Step 2）**：手持北极星宪法扮演**“代理人类”**，拉起 L2 子代理执行 **`wayfinder` + `grill-with-docs` + `research` + `prototype`**（严禁单上下文自问自答），将负责的小方向收敛为已落盘的 ADR、术语表、已定稿 Spec 与无冲突工单前沿；撞见的更深层未成熟问题回流进 `Living Fog of War`，绝不强行硬拆。
   - **`Track Commander`（Step 3）**：挂载 `@gh /go` 并附已定稿 Spec/ADR/工单指针（直入 `/go` 已定稿直通车，跳过重复 Grill）与硬文件作用域围栏（确保并行轨道零交集）；同时要求在回执中上报施工暴露出的新结构性缺口或衍生模块。
4. **精炼回执契约**：要求最终回复仅输出 `≤ 15` 行摘要（PR/Issue 链接、合入态、实测指标/能力增量、**需回流 `Living Fog of War` 的新浮现信号**，以及是否触发进化信号）。

## 3. 合入策略（高吞吐且零连环撞车）

- **文件/模块无交集轨道（默认）**：各 `/go` `Track Commander` 各自走完自验与远程 CI 后**直接线性合入 `main`**，最大化并行吞吐。
- **跨轨耦合轨道**：若 `≥ 2` 条并行轨道不可避免触及公共接口或全局配置，则要求各自停在绿灯 PR；全部齐活后由 L0 派 **1 个专职 `Consolidator` Worker**（`--weight large`）顺序合入并跑全工作区回归测试。

## 4. Watchdog 卫生与 Warm Idle Pool 默认回收

- 信任 Watchdog 15s 零 Token 巡检，**严禁**在 Worker 运行中高频轮询 `bus read`。
- 收到 `stalled` 回调先看 `activity=`：若为 `active_generating` / `subagent_running`，优先 `bus watch extend <tabId> --add 1800` 续期而非误杀。
- 收到 `completed` 回调：`bus read <tabId> --last` 核对产物落袋 → 立刻 `bus close <tabId>` 释放并发位并防孤儿标签页（默认优先原地重置为空白空闲待命页：有父归属时优先暂留为主代理专属待命页供下一波 `bus dispatch --parent` 复用，配额受限/超时/显式 `--release-global` 时自动归入全局空闲待命页；**严禁常规收尾顺手加 `--force-close` 绕过 Warm Idle Pool 走老路**，仅在标签页异常/卡死/损坏确需彻底销毁时才加 `--force-close`）；每轮结束执行 `bus watch prune`。

## 5. L0 主动热交接与通宵 `bus poll`

- **主动热交接**：L0 触发 `≥ 2` 次压缩或累计 `25–30` 轮时，写好标准 4 段式交接简报（L0 红线、Goal Issue 链接、当前波次与双轨快照、在途监听清单），单步原子移交：
  ```bash
  bus parent handoff <oldTabId> --prompt-file /tmp/goal-handoff.md --weight medium --label "goal-director-eN" --json
  ```
- **通宵 / 多日零 Token 守候**：长周期螺旋目标不必让 L0 一直挂窗空等，可配置声明式 `bus poll`（用 `github_query` 盯 Goal Milestone/Issue 或 `command` 跑 `gh-issue-ops.mjs frontier --json`，配合 `maxConcurrent: 1` 与 `dispatch_new`），仅在前沿解冻或波次就绪时零成本唤醒新 L0 接力。
{%- endif %}
<!-- PENGJ_TEMPLATE_END -->

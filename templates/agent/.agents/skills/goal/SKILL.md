---
name: goal
description: >-
{%- if options["repo_lang"] == "en" %}
  Autonomous north-star goal orchestrator over multi-account agent-bus swarms: humans define only the end-state contract, objective fitness function, and budget guardrails; L0 Goal Director orchestrates parallel read-only discovery, gated prototype racing, conflict-free frontier /go tracks, tiered independent judging, and lazy async skill-evolver self-iteration—balancing token efficiency with maximum safe parallelism until converged or circuit-broken.
{%- else %}
  面向多账号 agent-bus 集群的北极星目标自主推进与自我进化编排器：人只定义终态契约、客观适应度函数与预算护栏，由 L0 Goal Director 统筹按需多维发现、严控门槛的轻量赛马、基于无冲突前沿的并发 `/go` 施工、轻重分级独立裁判与懒触发异步 `skill-evolver` 自我进化，在 Token 性价比与多 Agent 并行速度的最佳平衡点持续推进直至收敛或熔断。
{%- endif %}
disable-model-invocation: true
---

<!-- PENGJ_TEMPLATE_START -->
{% if options["repo_lang"] == "en" -%}
# Goal — Autonomous North-Star & Self-Evolving Orchestrator

Define an outcome contract and objective fitness function once; let the system drive multi-round autonomous convergence across your multi-account `agent-bus` pool while evolving its own engineering gates along the way.

**Mental-Model Anchors**: Norbert Wiener's *Cybernetics* (negative feedback requires independent measurement, never self-grading); Neal Ford et al.'s *Building Evolutionary Architectures* (objective fitness functions prevent drift and self-indulgent refactoring); John Boyd's OODA loop & Amdahl's Law (parallelize orthogonal read/frontier tracks, serialize write-conflict domains).

## 1. L0 Hard Red Lines (Zero Business Code Touch)

You are **L0 `Goal Director`** running in the `Bus Dispatcher` slot (inheriting `agent-bus` ADR-0002):
- **Tool Allowlist**: Operate only `scripts/bus`, minimal `/tmp/prompt-*.md` files, and GitHub Goal Issue / Milestone ledger updates (via a lightweight read-only helper if needed). **Never** read repository source code, edit business files, run `git`/`cargo`/`npm`, or merge PRs directly.
- **Infinite Continuity**: Proactively run `bus parent handoff` after `>= 2` context compactions or `25-30` orchestration turns so L0 never degrades. For overnight/multi-day goals, attach declarative `bus poll` probes (`github_query` / `command` + `dispatch_new`) for zero-token waiting.
- **Three-Tier Amplification**:
  - **L0 (`Goal Director`)**: Thin control plane; tracks Goal Issue ledger, `bus accounts` capacity, and wave dispatch.
  - **L1 (`Remote Worker` Swarm)**: Cross-account isolated sandboxes dispatched via `bus dispatch --parent` or `bus relay` (`Discovery Scout`, `Racer`, `Track Commander`, `Independent Judge`, `Skill Evolver`).
  - **L2 (`Local Subagent` Pool)**: Each L1 `Track Commander` runs `@gh /go` internally with parallel local subagents.

## 2. Token Economics x Parallelism Balance (Mandatory)

Parallelism buys **wall-clock speed on high-ROI orthogonal work**, never brute-force token burn:
1. **Demand-Driven Discovery**: If the Goal Milestone already has ready `frontier` tickets (`blocked_by == 0`), **skip Discovery (0 exploration tokens)** and dispatch tracks immediately. Only launch 1-3 targeted read-only scouts when the frontier is empty or a specific fitness gap is unexplained.
2. **Strict Racing Gate**: Prototype racing (`2x` token cost) is **off by default**. Launch at most 2 lightweight spike `Racer` workers only when an architectural/algorithmic choice is irreversible or has `>= 30%` expected impact and cannot be decided by a single read-only analysis. Never build full features just to discard them.
3. **Deterministic Scripts First**: Baseline capture, fitness re-measurement, frontier queries (`gh-issue-ops.mjs frontier`), and external waiting (`bus poll`) must use deterministic scripts/CI wherever possible. Feed the LLM Judge only structured metrics and minimal diff/screenshot pointers—never raw codebase dumps.
4. **Effective Concurrency Cap**: `parallel_tracks = min(available_bus_slots, file_disjoint_frontier_tracks)`. Never force extra workers onto overlapping files (rebase churn is the #1 token shredder). Prefer `WASTE`-flagged accounts (expiring weekly quota) via `bus accounts` and tag `--weight small|medium|large`.
5. **Tiered Judging**: Pure mechanical goals (tests pass, lints zero, benchmark threshold met) use the deterministic script exit code as the Judge (**0 extra LLM tokens**). Launch a fresh-context `Independent Judge` LLM only for subjective/UX/multi-dimensional trade-offs.
6. **Lazy Evolution**: Clean green rounds incur **0 evolution tokens**. Trigger async `skill-evolver` via `bus relay` only on `S0/S1` regressions, `>= 2` repeated failures of the same root cause, or systemic gate/review escapes.

## 3. Single Source of Truth: Pinned GitHub Goal Issue + Milestone

Because L1 workers run in isolated cross-account sandboxes and L0 hands off across sessions, all durable state lives in a **pinned GitHub Goal Issue** paired with a **GitHub Milestone** (zero git conflicts across concurrent writers). See [references/goal-contract-template.md](references/goal-contract-template.md).

## 4. Five-Step Autonomous Loop

1. **Step 0 — Baseline & Capacity Check**: Run `bus parent register` and `bus accounts --refresh`. If no baseline exists in the Goal Issue ledger, dispatch 1 lightweight worker to run the fitness script and record baseline metrics.
2. **Step 1 — Targeted Discovery (Skip If Frontier Non-Empty)**: Query `gh-issue-ops.mjs frontier --milestone <M>`. If ready disjoint tracks exist, go straight to Step 2. Otherwise dispatch 1-3 targeted `Discovery Scout` workers by gap dimension, deduplicate findings, and select the highest-ROI file-disjoint tracks.
3. **Step 2 — Parallel Execution (Gated Racing + Frontier `/go`)**:
   - **Gated Racing (rare)**: Dispatch 2 lightweight `Racer` spikes; pick winner by measured data and immediately recycle the loser via `bus close <tabId>` (resets in place to a blank idle tab held under the parent for reuse by default; **never pass `--force-close` on routine cleanup**).
   - **Parallel `/go` Tracks**: Dispatch `K` `Track Commander` workers (`@gh /go`, file-disjoint scopes). Independent tracks self-merge directly to `main`; coupled cross-track PRs are handed to 1 dedicated `Consolidator` worker for ordered merge and full-workspace regression. After verifying delivery via `bus read --last`, run `bus close <tabId>` to free the concurrency slot (by default it resets in place to a parent-owned blank idle tab for reuse by the next `bus dispatch --parent`, and automatically falls back to the global idle pool on quota limits, TTL expiry, or explicit `--release-global`; **never add `--force-close` on routine cleanup to bypass the Warm Idle Pool**—use `--force-close` only for broken, stuck, or corrupted tabs).
4. **Step 3 — Tiered Independent Verification**:
   - Run the deterministic fitness script on updated `main` (plus fresh-context `Independent Judge` if subjective/UX criteria apply).
   - Judge emits exactly one verdict:
     - `CONVERGED`: All fitness criteria met -> post human-readable final summary, prune watches, `bus parent unregister`, exit.
     - `PROGRESS`: Measurable advancement -> append Round Ledger entry, trigger Step 4 if signaled, and start next round (or `bus parent handoff` if near L0 turn limit).
     - `REGRESS`: Metric regressed -> schedule P0 fix/revert track as sole priority for next round.
     - `STALLED`: No meaningful metric gain -> increment stall counter; if `>= max_stalled_rounds` (default `2`), trip circuit breaker, label Goal Issue `ready-for-human`, and halt cleanly.
5. **Step 4 — Lazy Async Self-Evolution**: If Step 2/3 surfaced an evolution signal, fire-and-forget an independent **`Skill Evolver`** (`skill-evolver/SKILL.md`) via `bus relay` with a `<= 10`-line Lesson Payload so upstream gates/skills improve for future rounds without blocking the main loop.

## 5. Progressive References

- **Goal Issue Contract & Round Ledger Template**: [references/goal-contract-template.md](references/goal-contract-template.md)
- **L0 Swarm Dispatch, Concurrency & Handoff Playbook**: [references/swarm-dispatch-playbook.md](references/swarm-dispatch-playbook.md)
- **Tiered Judge, Fitness Evaluation & Circuit Breakers**: [references/judge-and-circuit-breaker.md](references/judge-and-circuit-breaker.md)
{%- else -%}
# Goal — 北极星目标自主推进与自我进化编排器

一次定义终态契约与客观适应度函数，由系统在多账号 `agent-bus` 集群上自主完成多轮发现、并发 `/go` 施工、独立验收与自我进化，持续推进直至达标收敛或命中熔断。

**经典心智锚定**：Norbert Wiener《控制论》（负反馈收敛必须由独立测量驱动，严禁执行者自评）；Neal Ford 等 *Building Evolutionary Architectures*（用客观适应度函数约束演进方向，防 AI 自嗨重构）；John Boyd OODA 循环与 Amdahl 定律（正交只读/无冲突前沿满额并发，写冲突域串行收口）。

## 1. L0 硬红线（零碰业务代码 + 无限续航）

你是运行在 `Bus Dispatcher` 槽位的 **L0 `Goal Director`**（完全继承 `agent-bus` ADR-0002）：
- **工具白名单**：仅操作 `scripts/bus`、极简 `/tmp/prompt-*.md` 与 GitHub Goal Issue/Milestone 账本；**严禁**亲自读业务源码、改代码、跑 `git`/`cargo`/`npm` 或合 PR。
- **长周期不断线**：主会话经历 `≥ 2` 次上下文压缩或累计 `25–30` 轮编排时，主动执行 `bus parent handoff` 原子迁移全部监听与待投递事件；通宵/多日长跑可挂声明式 `bus poll`（`github_query` / `command` + `dispatch_new`）零 Token 守候补位。
- **三层算力拓扑**：
  - **L0（`Goal Director`）**：极薄总控，只盯 Goal Issue 账本、`bus accounts` 容量与波次派单。
  - **L1（跨账号 `Remote Worker` 集群）**：经 `bus dispatch --parent` 或 `bus relay` 派发的物理隔离会话（`Discovery Scout`、`Racer`、`Track Commander`、`Independent Judge`、`Skill Evolver`）。
  - **L2（`Local Subagent` 池）**：每个 L1 `Track Commander` 内部照常按 `@gh /go` 并发拉起本地子代理，形成两级乘法加速。

## 2. Token 性价比 × 并发速度最佳平衡法则（必守）

多 Agent 并发用于换取**高 ROI 正交任务的墙钟加速**，绝不是无脑撒网烧 Token：
1. **按需发现，有前沿直奔施工**：若 Goal 关联 Milestone 已有可开工的 `frontier` 工单（`blocked_by == 0`），**直接跳过 Discovery（0 探索 Token）**；仅当前沿耗尽或某项指标缺口不明时，按缺口维度精准派 **1–3 个**定向只读 Scout。
2. **赛马（Racing）严控准入门槛**：默认关闭；仅当方案存在不可逆架构风险或预期性能/体验差距 `≥ 30%`、且无法靠单次读码推理判别时，才开 **最多 2 路**轻量 Spike 原型赛马（严禁完整写完再丢弃）。
3. **能用确定性脚本绝不烧 LLM**：基线采集、指标复测、前沿查询（`gh-issue-ops.mjs frontier`）与外部等待（`bus poll`）一律脚本优先；Judge 只吃脚本产出的结构化指标与极简 diff/截图指针，严禁灌入整仓源码。
4. **有效并发度封顶防踩踏**：`并发轨道数 = min(账号池可用槽位, 文件无交集的独立前沿轨道数)`。前沿只有 2 条无冲突轨道就只派 2 个 `/go` Worker，绝不强凑多余 Worker 改同一模块制造 rebase 返工；配合 `--weight small|medium|large` 与 `bus accounts` 优先消耗即将过期的 `WASTE` 周额。
5. **裁判轻重分级**：纯机械指标目标（测试全绿、Lint 清零、基准过线）直接以确定性脚本退出码作为裁判（**0 额外 LLM 裁判 Token**）；仅涉及主观视觉、交互体验或多维架构权衡时，才拉起全新上下文 `Independent Judge`。
6. **进化器懒触发**：一次验绿、无异常的轮次 **0 进化开销**；仅命中 `S0/S1` 回归、同类错重试 `≥ 2` 次或审查/门禁漏网时，才经 `bus relay` 异步甩出 `skill-evolver`。

## 3. 唯一共享事实源：GitHub 置顶 Goal Issue + Milestone

跨账号沙盒物理隔离且 L0 会热交接，所有持久化契约与轮次账本统一存放在 **GitHub 置顶 Goal Issue** 并绑定 **Milestone**（多分支并发写账本零 Git 冲突）。模板见 [references/goal-contract-template.md](references/goal-contract-template.md)。

## 4. 单轮五步自主闭环

1. **Step 0 — 基线体检与算力盘点**：执行 `bus parent register` 与 `bus accounts --refresh`；若 Goal Issue 尚无基线指标，先派 1 个轻量 Worker 跑适应度脚本采集基线落账。
2. **Step 1 — 定向发现（有存量前沿直接跳过）**：查 `gh-issue-ops.mjs frontier --milestone <M>`；已有就绪无冲突轨道直接进 Step 2。否则按缺口维度并发派 1–3 个只读 `Discovery Scout`，去重后选出本轮 ROI 最高且文件作用域互斥的 `K` 条轨道。
3. **Step 2 — 并发执行（严控赛马 + 前沿并行 `/go`）**：
   - **赛马轨道（仅命中门槛）**：并行派 2 个轻量 `Racer` 跑实证对比，按数据定胜负后立刻 `bus close <tabId>` 回收输家（默认原地重置为空白空闲待命页并优先暂留为主代理专属待命页供复用，**严禁常规收尾加 `--force-close`**）。
   - **并行 `/go` 轨道**：同时 `bus dispatch` `K` 个挂载 `@gh /go` 的 `Track Commander`。文件/模块无交集的轨道**各自直合 `main`**；仅存在跨轨耦合的轨道各自出 PR，齐活后派 1 个专职 `Consolidator` 顺序合拢并做全工作区双维度回归。每条轨道 `bus read --last` 确认落袋即 `bus close <tabId>` 释放并发位（默认优先原地重置为主代理专属空白空闲待命页供下一波 `bus dispatch --parent` 复用，配额受限/超时/显式 `--release-global` 时自动归入全局空闲待命页；**严禁常规收尾顺手加 `--force-close` 绕过 Warm Idle Pool 走老路**，仅在标签页异常/卡死/损坏确需彻底销毁时才加 `--force-close`）。
4. **Step 3 — 分级独立验收**：
   - 在最新 `main` 跑确定性适应度脚本（若含主观/UX 标准，再派全新上下文 `Independent Judge`），输出唯一四态裁决：
     - `CONVERGED`：全部达标 → 发面向人、说人话的终局总结，清理 Watchdog，`bus parent unregister`，收工。
     - `PROGRESS`：指标实质推进 → 追加轮次账本，按需触发 Step 4 并自动进入下一轮（触及 L0 轮次/压缩阈值则先 `bus parent handoff`）。
     - `REGRESS`：指标倒退 → 将修复/回滚轨道置为下一轮唯一 P0。
     - `STALLED`：无实质进展 → 停滞计数 +1；连续达到熔断上限（默认 `2` 轮）即停机，为 Goal Issue 贴 `ready-for-human` 并附清晰阻塞报告交还人类。
5. **Step 4 — 懒触发异步自我进化**：若本轮命中进化信号，L0 通过 `bus relay`（无父绑定、零阻塞主线）甩出独立 **`Skill Evolver`**（`skill-evolver/SKILL.md`）传 `≤ 10` 行经验包，优先下沉静态门禁或精炼上游技能，供后续轮次热同步即时受益。

## 5. 渐进式参考文档

- **Goal Issue 契约与轮次账本模板**：[references/goal-contract-template.md](references/goal-contract-template.md)
- **L0 并发编排、防踩踏、热交接与 `bus poll` 手册**：[references/swarm-dispatch-playbook.md](references/swarm-dispatch-playbook.md)
- **分级独立裁判、适应度评估与熔断细则**：[references/judge-and-circuit-breaker.md](references/judge-and-circuit-breaker.md)
{%- endif %}
<!-- PENGJ_TEMPLATE_END -->

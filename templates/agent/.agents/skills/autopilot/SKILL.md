---
name: autopilot
description: >-
{%- if options["skill_lang"] == "en" %}
  Fully autonomous end-to-end engineering orchestrator: give it a pain point or goal and it handles evidence gathering, prototyping/benchmarking, architectural decisions, spec/ticket planning, parallel bounded-context subagent implementation, review, CI verification, auto-merge to default branch, and cascading updates across all accessible related repositories.
{%- else %}
  全自动端到端工程托管编排器：只需抛出痛点或目标，自动完成实证调研、原型/基准验证、长期最优架构拍板、Spec/工单规划、有界上下文子 Agent 并发实现、独立审查、远程 CI 验收、直合主分支，以及全账号关联仓库级联同步与适配。
{%- endif %}
disable-model-invocation: true
---

{% if options["skill_lang"] == "en" -%}
# Autopilot (Fully Autonomous End-to-End Orchestrator)

One explicit invocation takes a raw pain point or goal all the way to green merges on the default branch—and cascades breaking or template changes across every accessible related repository—without stopping for routine human decisions.

## Core Principles

1. **Evidence First (No Research, No Opinion)**: Every claim, bottleneck hypothesis, or design tradeoff must be backed by primary sources (codebase reads, official docs, or executable spikes/benchmarks). Guessing is forbidden.
2. **Long-Term Optimal Architecture (Zero Compromise, Zero Compat Shims)**: Never compromise design quality because of code volume—agents write code cheaply. If adding a feature exposes architectural rot, refactor the root cause cleanly. Outside production database/persistent-data migrations, do **not** add backward-compatibility layers or deprecated wrappers; break cleanly and update all accessible downstream consumers.
3. **Federated Repo Topology**: Treat all accessible repositories under the user's accounts/organizations as one unified system. Upstream does not carry compatibility debt for downstream; once upstream lands green on its default branch, automatically update and adapt all impacted downstream repositories and merge them to their default branches.
4. **Ultra-Thin Orchestrator + Bounded-Context Relay**: The main agent is strictly a lightweight coordinator (state board + pointers only; never reads large source trees, dumps long logs, or writes business code directly). Delegate every phase, slice, review, and downstream repo to fresh-context subagents, and enforce mid-flight `handoff` relays whenever context or retries cross bounds.
5. **Minimal Circuit-Breaker Boundary**: Do not ask the user routine design, scoping, or tradeoff questions. Pause and escalate **only** on hard circuit breakers (irreversible production/persistent-data loss, external billing/credentials/account permissions, or an unrecoverable retry loop).

## Autonomous Override Contract (Preserving Manual Sub-Skills)

All atomic skills (`wayfinder`, `grill-with-docs`, `research`, `prototype`, `to-spec`, `to-tickets`, `implement-spec`, `code-review`, `template-sync`, `subrepo-sync`, `handoff`, `verify-routing`, `pr`, `tdd`) remain intact for manual invocation. When `autopilot` dispatches a subagent using any atomic skill:
- Reuse that skill's artifact formats, deterministic scripts (`gh-issue-ops.mjs`, `pengj-templates-cli`), label/status conventions, and verification routing.
- **`autopilot` overrides** all HITL pauses, manual plan confirmations, "stop after charting", and "stop at PR Ready for Review" rules unless a hard circuit breaker fires.

## Progressive Reference Guides (Read On Demand)

- **Evidence, Prototyping/Benchmarking, Architecture & Circuit Breakers**: [references/decision-and-evidence.md](references/decision-and-evidence.md)
- **Subagent Role Matrix & Bounded-Context Handoff Relay**: [references/subagent-relay.md](references/subagent-relay.md)
- **Dynamic Cross-Repo Discovery, Topology & Cascading Auto-Merge**: [references/cross-repo-topology.md](references/cross-repo-topology.md)

## Adaptive 3-Tier Execution State Machine

### Phase 0: Mandatory Evidence Intake (All Tiers)
1. Dispatch a fresh **Scout subagent** to inspect the target repository (`AGENTS.md`, `GLOSSARY.md`, relevant ADRs, code paths, and `verify-routing` environment tier) and write concise findings to a temp note.
2. Classify complexity and uncertainty into one of three tiers:

| Tier | Trigger Condition | Execution Path |
| :--- | :--- | :--- |
| **Tier A (Focused Change)** | Single coherent slice, zero architectural ambiguity, verified root cause | Issue/Branch → Implementer (`tdd`) → Independent `code-review` (+ Fixer) → Remote Verify (`verify-routing`) → Auto-Merge → Downstream Cascade |
| **Tier B (Clear Multi-Slice)** | Clear goal requiring multiple slices, refactors, or ≥2 competing technical options | Research (+ Mandatory Prototype/Benchmark on tradeoffs) → `to-spec` → `to-tickets` (`gh-issue-ops.mjs verify-spec`) → Concurrent Implementers & Merger → Independent `code-review` (+ Fixer) → Remote Verify → Auto-Merge → Downstream Cascade |
| **Tier C (High Fog / Major Architecture)** | Broad pain point, unclear boundaries, or multi-dimensional architectural uncertainty | Auto-`wayfinder` map (`wayfinder:map`) → Autonomous resolution of `research` / `prototype` / architecture decision tickets until fog clears → Seamless handoff into **Tier B** → Auto-Merge → Downstream Cascade |

### Phase 1: Autonomous Planning & Evidence Resolution
- For **Tier C**: create the `wayfinder:map` issue and drive frontier `research`, `prototype`, and architectural decision tickets autonomously via dedicated subagents until every fog item is resolved or scoped out.
- For **Tier B / C**: whenever ≥2 viable options differ in performance, memory, ergonomics, or edge behavior, dispatch a **Prototyper subagent** to build a throwaway spike/benchmark (routing heavy builds/benchmarks to CI or Dagu per `verify-routing`) and record quantitative results before locking the decision.
- Update `GLOSSARY.md` and create/supersede ADRs whenever domain terms or hard-to-reverse architectural decisions crystallize.
- Publish the spec (`to-spec` conventions, `Backlog`), split into vertical tracer-bullet tickets (`to-tickets` conventions, `gh-issue-ops.mjs` native sub-issue & blocked-by links, `Todo`), and run `verify-spec`.

### Phase 2: Bounded-Context Implementation & Verification
- Create the integration branch and dispatch fresh-context **Implementer subagents** (isolated worktrees, `tdd`, strict WIP `In progress` status) for ready frontier tickets.
- Merge completed tickets via a **Merger subagent**, opening a Draft PR on the first merge (linking closing references for spec + all tickets) and immediately dispatching newly unblocked frontier tickets.
- Enforce mid-flight **Forced Handoff** (see `references/subagent-relay.md`) whenever any subagent hits retry/expansion/phase-switch thresholds.
- Once all tickets land on the integration branch, transition spec & tickets to `In review`, run an independent **Reviewer subagent** (`code-review` + Architecture Health Gate), and dispatch a fresh **Fixer subagent** to resolve all findings cleanly.
- Verify green status via `verify-routing` (native GitHub Actions CI for public repos, same-org `ci-worker` Commit Statuses for private repos, on-demand Dagu for real GPU/Win11/benchmarks). Never merge on red checks.

### Phase 3: Auto-Merge & Federated Downstream Cascade
- Mark PR Ready for Review and **auto-merge** into the repository's default branch using its allowed linear strategy (`rebase` / `squash`), confirming spec and child tickets close cleanly.
- If the merged change affects `pengj-templates` or any upstream library/subrepo, execute the **Federated Cascade** (see `references/cross-repo-topology.md`): dynamically discover impacted repos under accessible accounts/orgs, dispatch one bounded subagent per downstream repo in topological order to sync/adapt/review/verify, and auto-merge each green PR into its default branch.

### Phase 4: Final Delivery Summary
Report concisely to the user:
1. Key architectural decisions made & the evidence/benchmark data behind them (with ADR/Spec links);
2. Primary repository merged PR, closed issues, and CI verification summary;
3. Downstream cascade table (each impacted repository, sync/adaptation PR link, merge status);
4. Any hard circuit-breaker or branch-protection blockers (if encountered).
{%- else -%}
# Autopilot（全自动端到端工程托管编排器）

一次主动调用，只需抛出痛点或目标，即可全自动走完「实证调研 → 原型/基准验证 → 长期最优架构拍板 → Spec/工单规划 → 有界上下文子 Agent 并发实现 → 独立审查 → 远程 CI 验收 → 直合主分支 → 全账号关联仓库级联同步适配」完整闭环，无需人工中途操心。

## 核心原则

1. **实证先行（无调研无发言权）**：任何论断、性能猜测或方案取舍都必须由一手源码、官方文档或可运行原型/基准数据支撑；严禁凭直觉拍板。
2. **长期最优架构（零妥协 / 零兼容层）**：Agent 编码时代代码量不是问题，绝不因改动量大而妥协选次优方案；新功能暴露架构缺陷时直接根治重构。除生产数据库/持久化数据迁移外，**不写兼容层、不留废弃包装壳**，直接做干净的破坏性变更并联动更新下游。
3. **联邦仓库整体观**：把当前凭证可访问的个人及组织关联仓库视为一个整体。上游不为下游背兼容债；上游绿灯合入默认分支后，自动发现并级联更新/适配所有受影响的下游仓库，同样验绿直合各自默认分支。
4. **极薄指挥官 + 有界上下文接力**：主 Agent 仅维护精简状态面板与文件/Issue 指针，严禁在主上下文里读大段源码、跑长日志或亲自写业务代码。每个阶段、切片、审查与下游仓均委派全新上下文子 Agent，触及阈值立即强制 `handoff` 交棒给新子 Agent。
5. **极窄熔断红线**：日常技术选型、架构重构、接口破坏性变更一律自主拍板，**绝不打断用户提问**；仅在触发硬熔断红线（生产数据库/持久化不可逆丢失、外部付费/账号凭据授权、或连续多轮排错死循环无法收敛）时暂停上报。

## 全自动覆写契约（保留全部原子子技能手动能力）

所有底层原子技能（`wayfinder`、`grill-with-docs`、`research`、`prototype`、`to-spec`、`to-tickets`、`implement-spec`、`code-review`、`template-sync`、`subrepo-sync`、`handoff`、`verify-routing`、`pr`、`tdd`）保持独立不变，供用户随时手动调用。当 `autopilot` 调度子 Agent 执行相关阶段时：
- 完整复用对应子技能的产物格式、确定性脚本（`gh-issue-ops.mjs`、`pengj-templates-cli`）、标签/原生 Status 规范与验证路由；
- **`autopilot` 显式覆写**所有 HITL 停步、人工方案确认、“制图后停下”以及“止步于 PR Ready for Review”的约束（硬熔断除外）。

## 渐进式参考文档（按需读取）

- **实证先行、原型/基准裁决、架构红线与熔断边界**：[references/decision-and-evidence.md](references/decision-and-evidence.md)
- **子 Agent 角色矩阵与有界上下文接力协议**：[references/subagent-relay.md](references/subagent-relay.md)
- **全账号动态仓库发现、依赖拓扑与级联直合协议**：[references/cross-repo-topology.md](references/cross-repo-topology.md)

## 自适应三档执行状态机

### 阶段 0：强制实证进场（全档位必经）
1. 拉起全新上下文的 **侦察子 Agent（Scout）** 读取目标仓库 `AGENTS.md`、`GLOSSARY.md`、相关 ADR、问题代码路径与 `verify-routing` 环境分级，将精炼事实写入临时笔记。
2. 按复杂度与不确定性自动分流至三档之一：

| 档位 | 命中条件 | 执行路径 |
| :--- | :--- | :--- |
| **A 档（清晰小改动）** | 单一切片可闭环、根因已实证、无方案分歧 | 建 Issue/分支 → 实现子 Agent（`tdd`）→ 独立 `code-review`（+ 修复）→ 远程验证（`verify-routing`）→ 直合主分支 → 下游级联 |
| **B 档（明确中大型需求）** | 目标清晰但需多切片并发、架构重构或存在 ≥2 个候选方案 | 调研（遇分歧强制先跑原型/基准）→ `to-spec` → `to-tickets`（`gh-issue-ops.mjs verify-spec`）→ 并发实现与合并 → 独立 `code-review`（+ 修复）→ 远程验证 → 直合主分支 → 下游级联 |
| **C 档（迷雾/大型架构变更）** | 问题边界模糊、涉及多维架构博弈或跨仓演进 | 自动建 `wayfinder:map` → 子 Agent 全自动逐张解决 `research` / `prototype` / 架构决策工单直至迷雾清零 → 无缝转入 **B 档** → 直合主分支 → 下游级联 |

### 阶段 1：自主规划与实证决策
- **C 档**：建立 `wayfinder:map`，由专用子 Agent 全自动推进前沿 `research`、`prototype` 与架构推演工单，逐项记录结论并毕业迷雾，直至路线彻底清晰。
- **B / C 档**：凡存在 ≥2 个可行方案且涉及性能、内存、接口演进或边界行为差异时，必须先派 **原型子 Agent（Prototyper）** 做一次性 Spike / Benchmark（重型编译与真机性能按 `verify-routing` 路由至远程 CI 或 Dagu），以量化数据拍板。
- 概念与不可逆权衡落定时，同步更新 `GLOSSARY.md` 并起草/替代对应 ADR。
- 按 `to-spec` 规范发布 Spec（`Backlog`），按 `to-tickets` 规范拆分垂直曳光弹工单并经 `gh-issue-ops.mjs` 完成原生父子/阻塞绑定与 `Todo` 流转，执行 `verify-spec` 确认 100% 完整。

### 阶段 2：有界上下文实现与远程验收
- 创建集成分支，为前沿工单并发拉起独立 worktree、全新上下文的 **实现子 Agent（Implementer）**（执行 `tdd`，严格在真正动工时切 `In progress`）。
- 每完成一张工单即由 **合并子 Agent（Merger）** 合入集成分支；首次合并后立即开启 Draft PR（关联关闭父 Spec 与全部子工单），并立刻拉起新解锁的前沿工单。
- 任何子 Agent 命中重试次数/任务膨胀/阶段切换阈值时，强制触发 **`handoff` 接力**（见 `references/subagent-relay.md`）。
- 全部工单合入后将 Spec 与工单切为 `In review`，由全新 **独立审查子 Agent（Reviewer）** 执行 `code-review` 与架构健康度门禁，再派全新 **修复子 Agent（Fixer）** 一次性清零所有问题。
- 严格按 `verify-routing` 完成远程验证（公开仓走原生 GitHub Actions CI，私有仓走同组织 `ci-worker` Commit Status，涉及 GPU/Win11/真机 Benchmark 按需升级 Dagu）。**严禁带红灯强行合并**。

### 阶段 3：直合主分支与联邦下游级联
- 将 PR 转为 Ready for Review，按目标仓库允许的线性合并方式（优先 `rebase` / `squash`）**自动合入默认分支**，确认 Spec 与子工单自动关闭。
- 若本次合入涉及 `pengj-templates` 或任意上游库/子仓库，立即触发**联邦下游级联**（见 `references/cross-repo-topology.md`）：动态扫描可访问账号/组织下的受影响仓库，按拓扑序逐仓拉起独立子 Agent 执行同步/破坏性适配/审查/CI 验收并直合各自默认分支。

### 阶段 4：最终交付汇报
向用户精炼汇报：
1. 本次自主拍板的关键架构决策与实证/基准依据（附 Spec/ADR 链接）；
2. 主仓库已合并 PR、已关闭 Issue 与 CI 验收结论；
3. 下游联邦级联更新汇总表（各仓库适配 PR 链接与合入状态）；
4. 若触发硬熔断或遇仓库硬分支保护限制，清晰列出阻塞点与待办链接。
{%- endif %}

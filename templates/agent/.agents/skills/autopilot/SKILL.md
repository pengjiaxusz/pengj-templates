---
name: autopilot
description: >-
{%- if options["skill_lang"] == "en" %}
  Fully autonomous end-to-end engineering orchestrator: give it a pain point or goal and it handles evidence gathering, prototyping/benchmarking, architectural decisions, spec/ticket planning, parallel bounded-context subagent implementation, direct fixing of discovered pre-existing & non-target issues, review, CI verification, mandatory auto-merge to default branch, cascading updates across all accessible related repositories, and a wait-what style executive summary.
{%- else %}
  全自动端到端工程托管编排器：只需抛出痛点或目标，自动完成实证调研、原型/基准验证、长期最优架构拍板、Spec/工单规划、有界上下文子 Agent 并发实现、既有与非目标问题直接根治、独立审查、远程 CI 验收、强制直合默认分支、全账号关联仓库级联同步适配，以及 wait-what 风格极简交付总结。
{%- endif %}
disable-model-invocation: true
---

{% if options["skill_lang"] == "en" -%}
# Autopilot (Fully Autonomous End-to-End Orchestrator)

One explicit invocation takes a raw pain point or goal all the way to verified merges on the default branch—and cascades breaking or template changes across every accessible related repository—without stopping for routine human decisions.

## Core Principles

1. **Evidence First (No Research, No Opinion)**: Every claim, bottleneck hypothesis, or design tradeoff must be backed by primary sources (codebase reads, official docs, or executable spikes/benchmarks). Guessing is forbidden.
2. **Long-Term Optimal Architecture (Zero Compromise, Zero Compat Shims)**: Never compromise design quality because of code volume—agents write code cheaply. If adding a feature exposes architectural rot, refactor the root cause cleanly. Outside production database/persistent-data migrations, do **not** add backward-compatibility layers or deprecated wrappers; break cleanly and update all accessible downstream consumers.
3. **Federated Repo Topology**: Treat all accessible repositories under the user's accounts/organizations as one unified system. Upstream does not carry compatibility debt for downstream; once upstream lands green on its default branch, automatically update and adapt all impacted downstream repositories and merge them to their default branches.
4. **Ultra-Thin Orchestrator + Bounded-Context Relay**: The main agent is strictly a lightweight coordinator (state board + pointers only; never reads large source trees, dumps long logs, or writes business code directly). Delegate heavy phases, code slices, independent reviews, and downstream repos to fresh-context subagents, and enforce mid-flight `handoff` relays whenever context or retries cross bounds.
5. **Minimal Circuit-Breaker Boundary**: Do not ask the user routine design, scoping, or tradeoff questions. Pause and escalate **only** on hard circuit breakers (irreversible production/persistent-data loss, external billing/credentials/account permissions, explicit user stop order, or an unrecoverable retry loop).
6. **Mandatory Issue Normalization Gate (All Tiers, Including Existing Idea Issues)**: Before creating a branch or writing code, every primary Issue (including any rough idea Issue passed by the user) MUST be created or normalized **in place** to match repo conventions—conventional title (`<type>(<scope>): <title>` for Tier A; `spec(<scope>): <title>` for Tier B/C), structured body (preserving raw original text under `## Original Idea`), primary managed label (`ticket:<type>` / `bug` / `spec`), assignee (`--assignee @me`), and native Status (`In progress`)—verified via `gh-issue-ops.mjs verify-issue --issue <N> --expect-status "In progress"`.
7. **Mandatory Merge-to-Default-Branch Gate (Never Stop at an Open PR)**: A run is **never** complete at "PR created", "PR Ready for Review", or "CI green". Every primary PR—and every non-blocked downstream PR—**must** be merged into its repository's default branch and post-verified (`gh pr view <N> --json state,mergedAt -q '.state == "MERGED"'` or REST API `.merged == true`, primary issue `CLOSED` + `Done`, and `gh-issue-ops.mjs verify-issue --issue <N> --expect-status Done` / `verify-spec` passing). Only a hard GitHub branch-protection error requiring external human approval or a hard circuit breaker may leave a PR unmerged.
8. **Fix Every Discovered Pre-Existing & Non-Target Issue Directly (Never Report-Only)**: Any pre-existing defect, baseline test failure, toolchain/IPC blocker, or upstream/subrepo issue discovered during investigation, testing, or inspection **must be root-caused, fixed, verified green, and merged directly**—never reported without fixing:
   - **Zero Excuses for Skipping**: It is strictly forbidden to leave a discovered defect unfixed with excuses such as *"pre-existing on `main`"*, *"unrelated to this change"*, or *"deferred to a follow-up ticket"*.
   - **Simple / local issues**: Fix them directly in-flight in the current branch (or a clean companion commit) and verify green.
   - **Complex, multi-slice, or upstream/subrepo issues**: Open a compliant child or upstream issue (`<type>(<scope>): <title>` + `ticket:<type>`, verified via `verify-issue`) and dispatch a bounded subagent to root-cause, fix, verify green, and merge it into the default branch (for upstream/subrepos, follow one-way isolation—merge the upstream repo first, then sync the parent pointer).
   - **Only Allowed Pause**: Pause and escalate **only** when fixing the issue hits a hard circuit breaker (irreversible production/persistent-data loss, external billing/credentials authorization, or explicit user stop). Non-defect long-term architectural vision proposals may still be logged as `spec` issues (`Backlog`) and surfaced in Phase 4.
9. **Subagent Budget Allocation**: Spend subagent slots where context isolation actually pays off:
   - Run lightweight issue authoring (`wayfinder` map drafting, `to-spec` / `to-tickets` splitting) and single-file documentation tickets directly in the main context without spawning dedicated subagents.
   - Bundle closely related research sub-tickets by module into 2–3 parallel research batches (instead of 1 ticket per subagent), reserving ≥50% of the subagent budget for code implementation, independent testing/review, and downstream cascades.

## Autonomous Override Contract (Preserving Manual Sub-Skills)

All atomic skills (`wayfinder`, `six-thinking-hats`, `grill-with-docs`, `research`, `prototype`, `to-spec`, `to-tickets`, `implement-spec`, `code-review`, `template-sync`, `subrepo-sync`, `handoff`, `verify-routing`, `dagu`, `pr`, `tdd`, `wait-what`) remain intact for manual invocation. When `autopilot` dispatches a subagent using any atomic skill:
- Reuse that skill's artifact formats, deterministic scripts (`gh-issue-ops.mjs`, `pengj-templates-cli`), label/status conventions, and verification routing.
- **`autopilot` overrides** all HITL pauses, manual plan confirmations, "stop after charting", and "stop at PR Ready for Review" rules unless a hard circuit breaker fires.

## Progressive Reference Guides (Read On Demand)

- **Evidence, Prototyping/Benchmarking, Direct Pre-Existing Issue Fixing & Circuit Breakers**: [references/decision-and-evidence.md](references/decision-and-evidence.md)
- **Subagent Role Matrix & Bounded-Context Handoff Relay**: [references/subagent-relay.md](references/subagent-relay.md)
- **Dynamic Cross-Repo Discovery, Topology & Cascading Auto-Merge**: [references/cross-repo-topology.md](references/cross-repo-topology.md)

## Adaptive 3-Tier Execution State Machine

### Phase 0: Mandatory Evidence Intake (All Tiers)
1. Dispatch a fresh **Scout subagent** to inspect the target repository (`AGENTS.md`, `GLOSSARY.md`, relevant ADRs, code paths, and `verify-routing` environment tier) and write concise findings to a temp note.
2. Classify complexity and uncertainty into one of three tiers:

| Tier | Trigger Condition | Execution Path |
| :--- | :--- | :--- |
| **Tier A (Focused Change)** | Single coherent slice, zero architectural ambiguity, verified root cause | Normalize/Create Issue (`verify-issue --expect-status "In progress"`) & Branch → Implementer (`tdd`) → Independent `code-review` (+ Fixer) → Remote Verify (`verify-routing`) → Mandatory Merge to Default Branch & `verify-issue --expect-status Done` → Downstream Cascade |
| **Tier B (Clear Multi-Slice)** | Clear goal requiring multiple slices, refactors, or ≥2 competing technical options | Research (+ Mandatory Prototype/Benchmark on tradeoffs) → `to-spec` → `to-tickets` (`gh-issue-ops.mjs verify-spec`) → Concurrent Implementers & Merger → Independent `code-review` (+ Fixer) → Remote Verify → Mandatory Merge to Default Branch → Downstream Cascade |
| **Tier C (High Fog / Major Architecture)** | Broad pain point, unclear boundaries, or multi-dimensional architectural uncertainty | Auto-`wayfinder` map (`wayfinder:map`) → Autonomous resolution of `research` / `prototype` / architecture decision tickets until fog clears → Seamless handoff into **Tier B** → Mandatory Merge to Default Branch → Downstream Cascade |

### Phase 1: Autonomous Planning & Evidence Resolution
- For **Tier C**: create the `wayfinder:map` issue and drive frontier `research`, `prototype`, and architectural decision tickets autonomously via dedicated subagents until every fog item is resolved or scoped out.
- **Multi-Perspective Advisory Board (`six-thinking-hats`)**: For **Tier B / C** tasks involving foggy requirements, UX/product experience pain points, workflow redesign, or complex cross-role tradeoffs where a single engineering lens risks blind spots, proactively invoke `six-thinking-hats` to run a true de Bono parallel-thinking workshop (automatically streaming each hat round to a dedicated GitHub Issue and closing it with a Blue Hat verdict), then feed those conclusions directly into Spec / ADR / architecture arbitration.
- For **Tier B / C**: whenever ≥2 viable options differ in performance, memory, ergonomics, or edge behavior, dispatch a **Prototyper subagent** to build a throwaway spike/benchmark (routing heavy builds/benchmarks to CI or Dagu per `verify-routing`) and record quantitative results before locking the decision.
- Update `GLOSSARY.md` and create/supersede ADRs whenever domain terms or hard-to-reverse architectural decisions crystallize.
- Publish the spec (`to-spec` conventions, `Backlog`), split into vertical tracer-bullet tickets (`to-tickets` conventions, `gh-issue-ops.mjs` native sub-issue & blocked-by links, `Todo`), and run `verify-spec`.

### Phase 2: Bounded-Context Implementation, Direct Pre-Existing Issue Fixing & Verification
- Create the integration branch and dispatch fresh-context **Implementer subagents** (isolated worktrees, `tdd`, strict WIP `In progress` status) for ready frontier tickets.
- Merge completed tickets via a **Merger subagent**, opening a Draft PR on the first merge (linking closing references for spec + all tickets) and immediately dispatching newly unblocked frontier tickets.
- Enforce **Direct Fixing of Discovered Pre-Existing & Non-Target Issues** (see `references/decision-and-evidence.md`): any pre-existing defect, baseline test failure, toolchain/IPC blocker, or upstream/subrepo issue uncovered during investigation, implementation, testing, or review **must be root-caused, fixed, verified green, and merged** (fix simple issues directly in-flight; for complex or upstream/subrepo issues, open a compliant child/upstream issue + dispatch a bounded subagent, merging upstream first under one-way isolation and syncing the parent repo). **Never leave discovered issues unfixed under excuses like *"pre-existing on `main`"*, *"unrelated to this change"*, or *"deferred to a follow-up ticket"***; pause and report only when hitting a hard circuit breaker (irreversible production data loss, external billing/credentials authorization, or explicit user stop).
- Enforce mid-flight **Forced Handoff** (see `references/subagent-relay.md`) whenever any subagent hits retry/expansion/phase-switch thresholds.
- Once all tickets land on the integration branch, transition spec & tickets to `In review`, run an independent **Reviewer subagent** (`code-review` + Architecture Health Gate), and dispatch a fresh **Fixer subagent** to resolve all findings cleanly.
- Verify green status via `verify-routing` (when a high-performance PC Dagu node is configured, run both development verification and final acceptance on Dagu Windows + WSL2 Linux and skip slow cloud CI—triggering cloud CI once right before merge only if GitHub hard branch protection requires `ci/*`; otherwise fall back to native GitHub Actions CI for public repos or same-org `ci-worker` for private repos). Never merge on red checks.

### Phase 3: Mandatory Merge to Default Branch & Federated Downstream Cascade
- **Hard Merge Gate (Primary Repo)**:
  1. Convert the Draft PR to Ready for Review and **execute the merge** into the repository's dynamically detected default branch using its allowed linear strategy (`rebase` / `squash`, falling back to `merge` only if required by repo settings).
  2. **Post-merge verification & merge-close guard (mandatory)**: **Never chain `gh pr merge` with `gh issue close` / `set-status Done` in the same shell command without `set -e` (or an equivalent fail-fast error stop).** Execute the merge first and re-query `gh pr view <N> --json state,mergedAt -q '.state == "MERGED"'` (or REST API `GET /repos/<owner>/<repo>/pulls/<N>` `.merged == true`; note `gh pr view --json` has no `merged` field) to confirm default branch HEAD updated **before** closing the primary Issue or calling `set-status Done`—preventing the broken intermediate state where a merge conflict fails while the Issue is prematurely closed. Then confirm the primary Issue is `CLOSED` (close explicitly if needed), set native Status to `Done`, and run `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs verify-issue --issue <N> --expect-status Done` (or `verify-spec` for Tier B/C). **Do not proceed to Phase 4 while the primary PR is still open or `verify-issue` fails** unless a hard branch-protection rule physically blocks merging.
- **Federated Downstream Cascade**: If the merged change affects `pengj-templates` or any upstream library/subrepo, execute the **Federated Cascade** (see `references/cross-repo-topology.md`): dynamically discover impacted repos under accessible accounts/orgs, dispatch one bounded subagent per downstream repo in topological order to sync/adapt/review/verify, and **merge + post-verify (`state == "MERGED"` / REST `.merged == true`)** each green PR into its default branch.

### Phase 4: Final Delivery Summary (`wait-what` Style)
Write the closing summary using the **`wait-what` skill style**: clear context first, concise controlled technical language (ASD-STE100 style), and the repo's `GLOSSARY.md` ubiquitous language. Keep it strictly scannable:
1. **Goal Up Front**: Open with 1–2 plain sentences stating what this task set out to achieve, so after a long conversation the user immediately understands what was done.
2. **Key Points Only (No Implementation Noise)**: State only the high-level outcome, key results (e.g., downstream cascade result), any **non-defect major architectural improvement proposals** discovered that warrant follow-up, and any hard circuit-breaker or branch-protection blockers. Omit step-by-step details, file diffs, and debugging logs.
3. **Primary PR & Primary Issue Only**: Explicitly state which **primary PR** was merged into the default branch and which **primary Issue** was closed (with links/numbers). **Do NOT list child/sub-issues or child/sub-PRs.**
{%- else -%}
# Autopilot（全自动端到端工程托管编排器）

一次主动调用，只需抛出痛点或目标，即可全自动走完「实证调研 → 原型/基准验证 → 长期最优架构拍板 → Spec/工单规划 → 有界上下文子 Agent 并发实现 → 既有与非目标问题直接根治 → 独立审查 → 远程 CI 验收 → 强制直合默认分支 → 全账号关联仓库级联同步适配 → `wait-what` 风格极简总结」完整闭环，无需人工中途操心。

## 核心原则

1. **实证先行（无调研无发言权）**：任何论断、性能猜测或方案取舍都必须由一手源码、官方文档或可运行原型/基准数据支撑；严禁凭直觉拍板。
2. **长期最优架构（零妥协 / 零兼容层）**：Agent 编码时代代码量不是问题，绝不因改动量大而妥协选次优方案；新功能暴露架构缺陷时直接根治重构。除生产数据库/持久化数据迁移外，**不写兼容层、不留废弃包装壳**，直接做干净的破坏性变更并联动更新下游。
3. **联邦仓库整体观**：把当前凭证可访问的个人及组织关联仓库视为一个整体。上游不为下游背兼容债；上游绿灯合入默认分支后，自动发现并级联更新/适配所有受影响的下游仓库，同样验绿直合各自默认分支。
4. **极薄指挥官 + 有界上下文接力**：主 Agent 仅维护精简状态面板与文件/Issue 指针，严禁在主上下文里读大段源码、跑长日志或亲自写业务代码。将重型阶段、代码切片、独立审查与下游仓委派给全新上下文子 Agent，触及阈值立即强制 `handoff` 交棒给新子 Agent。
5. **极窄熔断红线**：日常技术选型、架构重构、接口破坏性变更一律自主拍板，**绝不打断用户提问**；仅在触发硬熔断红线（生产数据库/持久化不可逆丢失、外部付费/账号凭据授权、用户明确叫停，或连续多轮排错死循环无法收敛）时暂停上报。
6. **强制 Issue 原地规范化门禁（全档位含已有想法 Issue）**：动工建分支前，无论 A/B/C 档，主 Issue（特别是用户传入的随手想法 Issue）必须**原地规范化**（或新建规范 Issue）——重写约定式标题（A 档 `<type>(<scope>): <简明标题>`；B/C 档 `spec(<scope>): <简明标题>`）、结构化正文并在文末 `## 原始想法` 原样保留原话、贴受管标签（`ticket:<type>` / `bug` / `spec`）、指派 `--assignee @me` 并切至 `In progress`，同时通过 `gh-issue-ops.mjs verify-issue --issue <N> --expect-status "In progress"` 校验（创建、认领、推进 Issue 均必须指派 `@me`）。
7. **强制直合默认分支门禁（严禁止步于未合 PR）**：创建 PR、转为 Ready for Review、甚至 CI 跑绿都**不算完工**。主仓库 PR 及所有未受硬保护阻断的下游 PR **必须实际合并进各自默认分支**，并经二次核验确认 `gh pr view <N> --json state,mergedAt -q '.state == "MERGED"'`（或 REST API `.merged == true`）、主 Issue 已 `CLOSED` 且原生状态为 `Done`、且通过 `gh-issue-ops.mjs verify-issue --issue <N> --expect-status Done`（或 `verify-spec`）；仅当遇到需要外部人工审批的 GitHub 硬分支保护或触发硬熔断时，才允许保留未合并 PR 并上报。
8. **既有问题与非目标缺陷直接根治（严禁只报不修）**：排查、测试或巡检过程中顺路发现的**任何既有缺陷、基线测试红灯、工具链/IPC 阻断或上游子仓库问题，一律直接根治并验绿合入**，绝不允许只汇报不修复：
   - **严禁借口搁置**：**严禁以“属于 `main` 既有问题 / 与本次改动无关 / 留待后续工单”为由只汇报不修复**或推给 Backlog 吃灰。
   - **简单/局部问题**：直接在当前分支顺手一并根治并验绿。
   - **复杂/跨模块或上游子仓库问题**：主动开规范子 Issue 或上游 Issue（`<type>(<scope>): <标题>` + `ticket:<type>`，经 `verify-issue` 校验）并派发有界子 Agent 彻底根治、验绿并合并进默认分支（涉及上游子仓库时严格按单向隔离先修合子仓，再同步父仓指针）。
   - **唯一允许暂停边界**：仅当修复过程命中硬熔断红线（不可逆生产数据丢失、外部付费/凭据授权、用户明确叫停）时才允许暂停上报。非缺陷类的纯粹远期重大架构演进方向仍可记录 `spec` 提案（`Backlog`）并在最终总结中带出。
9. **子 Agent 预算分配**：把子 Agent 额度花在真正需要上下文隔离的重活上：
   - 轻量建单（Wayfinder 地图绘制、Spec/工单拆票）与单文件文档工单直接在主上下文执行，不单开子 Agent；
   - 强关联调研子票按模块打包并发（拆成 2–3 个研究包而非 1 票 1 Agent），为编码实现、独立测试与下游级联保留 ≥50% 子 Agent 额度。

## 全自动覆写契约（保留全部原子子技能手动能力）

所有底层原子技能（`wayfinder`、`six-thinking-hats`、`grill-with-docs`、`research`、`prototype`、`to-spec`、`to-tickets`、`implement-spec`、`code-review`、`template-sync`、`subrepo-sync`、`handoff`、`verify-routing`、`dagu`、`pr`、`tdd`、`wait-what`）保持独立不变，供用户随时手动调用。当 `autopilot` 调度子 Agent 执行相关阶段时：
- 完整复用对应子技能的产物格式、确定性脚本（`gh-issue-ops.mjs`、`pengj-templates-cli`）、标签/原生 Status 规范与验证路由；
- **`autopilot` 显式覆写**所有 HITL 停步、人工方案确认、“制图后停下”以及“止步于 PR Ready for Review”的约束（硬熔断除外）。

## 渐进式参考文档（按需读取）

- **实证先行、原型/基准裁决、既有问题直接根治与熔断边界**：[references/decision-and-evidence.md](references/decision-and-evidence.md)
- **子 Agent 角色矩阵与有界上下文接力协议**：[references/subagent-relay.md](references/subagent-relay.md)
- **全账号动态仓库发现、依赖拓扑与级联直合协议**：[references/cross-repo-topology.md](references/cross-repo-topology.md)

## 自适应三档执行状态机

### 阶段 0：强制实证进场（全档位必经）
1. 拉起全新上下文的 **侦察子 Agent（Scout）** 读取目标仓库 `AGENTS.md`、`GLOSSARY.md`、相关 ADR、问题代码路径与 `verify-routing` 环境分级，将精炼事实写入临时笔记。
2. 按复杂度与不确定性自动分流至三档之一：

| 档位 | 命中条件 | 执行路径 |
| :--- | :--- | :--- |
| **A 档（清晰小改动）** | 单一切片可闭环、根因已实证、无方案分歧 | 原地规范化/建主 Issue（`verify-issue --expect-status "In progress"`）与分支 → 实现子 Agent（`tdd`）→ 独立 `code-review`（+ 修复）→ 远程验证（`verify-routing`）→ 强制直合默认分支并验 `verify-issue --expect-status Done` → 下游级联 |
| **B 档（明确中大型需求）** | 目标清晰但需多切片并发、架构重构或存在 ≥2 个候选方案 | 调研（遇分歧强制先跑原型/基准）→ `to-spec` → `to-tickets`（`gh-issue-ops.mjs verify-spec`）→ 并发实现与合并 → 独立 `code-review`（+ 修复）→ 远程验证 → 强制直合默认分支 → 下游级联 |
| **C 档（迷雾/大型架构变更）** | 问题边界模糊、涉及多维架构博弈或跨仓演进 | 自动建 `wayfinder:map` → 子 Agent 全自动逐张解决 `research` / `prototype` / 架构决策工单直至迷雾清零 → 无缝转入 **B 档** → 强制直合默认分支 → 下游级联 |

### 阶段 1：自主规划与实证决策
- **C 档**：建立 `wayfinder:map`，由专用子 Agent 全自动推进前沿 `research`、`prototype` 与架构推演工单，逐项记录结论并毕业迷雾，直至路线彻底清晰。
- **多视角顾问团（`six-thinking-hats`）**：在 **B / C 档**遇到复杂问题、产品体验痛点、跨角色权衡或迷雾需求需要跳出单一工程视角彻底梳理透彻时，主动调用 `six-thinking-hats` 技能召开真正的德博诺平行思维会议（自动在专属 GitHub Issue 中逐帽留档并在蓝帽收口后自动关闭），直接以会议结论指导后续 Spec、ADR 与架构拍板。
- **B / C 档**：凡存在 ≥2 个可行方案且涉及性能、内存、接口演进或边界行为差异时，必须先派 **原型子 Agent（Prototyper）** 做一次性 Spike / Benchmark（重型编译与真机性能按 `verify-routing` 路由至远程 CI 或 Dagu），以量化数据拍板。
- 概念与不可逆权衡落定时，同步更新 `GLOSSARY.md` 并起草/替代对应 ADR。
- 按 `to-spec` 规范发布 Spec（`Backlog`），按 `to-tickets` 规范拆分垂直曳光弹工单并经 `gh-issue-ops.mjs` 完成原生父子/阻塞绑定与 `Todo` 流转，执行 `verify-spec` 确认 100% 完整。

### 阶段 2：有界上下文实现、既有问题直接根治与远程验收
- 创建集成分支，为前沿工单并发拉起独立 worktree、全新上下文的 **实现子 Agent（Implementer）**（执行 `tdd`，严格在真正动工时切 `In progress`）。
- 每完成一张工单即由 **合并子 Agent（Merger）** 合入集成分支；首次合并后立即开启 Draft PR（关联关闭父 Spec 与全部子工单），并立刻拉起新解锁的前沿工单。
- 强制执行**既有问题与非目标缺陷直接根治**（见 `references/decision-and-evidence.md`）：排查、实现、测试或审查过程中顺路发现的**任何既有缺陷、基线测试红灯、工具链/IPC 阻断或上游子仓库问题，一律直接根治并验绿合入**（简单问题同分支顺手修掉；复杂或上游子仓库问题开规范子 Issue / 上游 Issue 并派发有界子 Agent 彻底修完合入，上游子仓库严格按单向隔离先合子仓再同步父仓指针）。**严禁以“属于 `main` 既有问题 / 与本次改动无关 / 留待后续工单”为由只汇报不修复**；仅当命中硬熔断红线（不可逆生产数据丢失、外部付费/凭据授权、用户明确叫停）时才允许暂停上报。
- 任何子 Agent 命中重试次数/任务膨胀/阶段切换阈值时，强制触发 **`handoff` 接力**（见 `references/subagent-relay.md`）。
- 全部工单合入后将 Spec 与工单切为 `In review`，由全新 **独立审查子 Agent（Reviewer）** 执行 `code-review` 与架构健康度门禁，再派全新 **修复子 Agent（Fixer）** 一次性清零所有问题。
- 严格按 `verify-routing` 完成远程验证（已配置高性能 PC Dagu 节点时，研发验证与最终验收默认全走 Dagu Windows + 同机 WSL2 Linux，直接跳过慢速云端 CI，仅当仓库存在 GitHub 硬分支保护要求 `ci/*` 时才在 Dagu 全绿后临合并前触发一次云端 CI；未配置 Dagu 时回落公开仓原生 GitHub Actions CI 或私有仓同组织 `ci-worker`）。**严禁带红灯强行合并**。

### 阶段 3：强制直合默认分支与联邦下游级联
- **主仓库硬性合入门禁**：
  1. 将 PR 转为 Ready for Review，按目标仓库允许的线性合并方式（优先 `rebase` / `squash`，仅仓库限制时回退 `merge`）**实际执行合并进默认分支**。
  2. **合后强制核验与合并关单防呆**：**严禁将 `gh pr merge` 与 `gh issue close` / `set-status Done` 拼在同一条未设 `set -e`（或等价错误中止）的命令链中**；必须先执行合并并经 `gh pr view <N> --json state,mergedAt -q '.state == "MERGED"'`（或 REST API `.merged == true`；注意 `gh pr view --json` 不含 `merged` 字段）确认默认分支 HEAD 已推进后，才允许执行 Issue 关闭与 `set-status Done`，杜绝“PR 合并冲突失败却误关 Issue”的中间态。随后确认主 Issue 状态为 `CLOSED`（若关闭关键词未自动关闭则显式关闭）、原生 Status 已切为 `Done`，并运行 `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs verify-issue --issue <N> --expect-status Done`（B/C 档运行 `verify-spec`）通过。**主 PR 仍处于 OPEN 或 `verify-issue` 未通过时严禁进入阶段 4 汇报**（除非命中需要外部人工审批的硬分支保护）。
- **联邦下游级联**：若本次合入涉及 `pengj-templates` 或任意上游库/子仓库，立即触发**联邦下游级联**（见 `references/cross-repo-topology.md`）：动态扫描可访问账号/组织下的受影响仓库，按拓扑序逐仓拉起独立子 Agent 执行同步/破坏性适配/审查/CI 验收，并**逐仓执行合并 + 核验 `state == "MERGED"`（或 REST `.merged == true`）** 进各自默认分支。

### 阶段 4：最终交付总结（`wait-what` 风格）
严格按照 **`wait-what` 技能风格**撰写收尾总结：先给清晰上下文、使用简明受控技术语言（ASD-STE100 风格）并统一使用仓库 `GLOSSARY.md` 中的通用术语。必须满足以下 3 条硬要求：
1. **开头直明目标**：首句先说明本次任务要达成的目标是什么，防止对话过长导致用户第一眼不知道在干什么。
2. **只说重点，不写细节**：只交代核心结果（含下游级联结果）、顺路发现的**非缺陷类重大架构改进建议**（如有），以及硬熔断/硬分支保护阻塞点（如有）；**不写**实现过程、改动文件明细与排错细节。
3. **必填主 PR 与主 Issue，不列子项**：必须明确写明**合并了哪个主 PR**（进默认分支）与**关闭了哪个主 Issue**（附编号/链接）；**不要列出子 Issue 和子 PR**。
{%- endif %}

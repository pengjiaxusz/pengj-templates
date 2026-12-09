{% if options["skill_lang"] == "en" -%}
# Subagent Orchestration & Bounded-Context Relay (Autopilot Reference)

## 1. Ultra-Thin Orchestrator Discipline

Long contexts degrade model focus. The **main orchestrator agent (Commander)** must stay razor-thin across the entire run:
- **Allowed in main context**: Compact state board (current tier/phase, ticket DAG status, active subagent IDs, pointer paths/URLs to specs, handoff notes, and PRs) plus dispatching/collecting subagents and answering Griller rounds.
- **Forbidden in main context**: Reading large source files, running verbose build/test logs, authoring production code, debugging multi-step failures, or manually resolving PR merge conflicts directly. Delegate all heavy work to fresh-context subagents.

## 2. Subagent Role Matrix

Always start each subagent in a **fresh context window** with pointer-based prompts (never paste whole files or long logs into the prompt):

| Role | Scope & Responsibility | Isolation |
| :--- | :--- | :--- |
| **Scout / Researcher** | Read repo rules, code paths, or primary external docs; output concise cited Markdown note | Read-only / temp note |
| **Griller** | Load `grilling` / `grill-with-docs` as a strict Staff Engineer; batch 3–5 sharpest unresolved decision questions per round to Commander via `send_message` (max 2–3 rounds to `GRILL_CONVERGED`) and emit the Grill Decision Record | Read-only fresh context |
| **QA Shard Inspector** | Execute 1 serial QA batch (out of 3–5 total) in an isolated worktree / verification environment; report structured defect evidence back to Commander for single draft `spec` accumulation | Isolated QA worktree / DAG |
| **Prototyper / Benchmarker** | Build throwaway spike or benchmark to settle multi-option tradeoffs; report quantitative data | Temp dir or `prototype/<slug>` branch |
| **Planner** | Author `wayfinder:map`, `to-spec`, `to-tickets`, `GLOSSARY.md`, and ADR updates | Main branch read + GitHub Issue ops |
| **Implementer** | Execute exactly **1 vertical ticket** (or 1 Tier-A change) using `tdd` with strict file boundaries | Dedicated git worktree + branch |
| **Merger** | Merge completed ticket branch into integration branch, coordinate merge order, update Draft PR | Integration branch worktree |
| **Reviewer** | Independent `code-review` + Architecture Health Gate on full integration diff | Read-only on integration branch |
| **Fixer** | Address all Reviewer findings cleanly in one focused pass | Integration branch worktree |
| **Downstream Propagator** | Sync/adapt/verify/merge **1 downstream repository** | Isolated repo clone/worktree |

## 3. Hard Context Budget, Operational Guardrails & Forced Handoff Triggers

Never let a single subagent drag on until its context bloats, and never exhaust subagent session quotas prematurely. Enforce **pre-sizing**, **quota planning**, **drift conflict relay**, and **mid-flight forced handoff**:

- **Pre-sizing rule**: 1 subagent = 1 atomic phase, OR 1 QA batch, OR 1 vertical ticket, OR 1 downstream repo. Never bundle exploration + implementation + review + downstream propagation into the same subagent.
- **QA Sharding Cap & Same-Role Reuse**: Keep QA sharding within **3–5 serial batches** to balance context isolation against subagent session limits. Prefer reusing completed subagents via `send_message` for consecutive same-role iterations—such as Griller multi-round convergence, post-merge final verification, cleanup, CI monitoring, or Fixer follow-up passes—instead of spawning fresh slots until a forced handoff trigger fires (without hardcoding any host-specific numeric cap).
- **Main-Drift Conflict Relay (Never Hand-Resolve in Main Context)**: During sequential PR merges, if `main` drifts and causes a merge conflict on a queued PR, Commander MUST send a follow-up message via `send_message` to the **owning Implementer/Fixer subagent** instructing it to rebase onto latest `main`, re-verify green, and force-push. Commander must **never** check out code or manually resolve code conflicts in the main context.
- **Mid-flight Forced Handoff triggers** (stop immediately, write handoff note, terminate subagent, spawn a fresh successor):
  1. **Retry Cap**: Fixing the same test/CI/build failure reaches **3 consecutive attempts** without converging.
  2. **Scope Expansion**: Mid-task discovery reveals an extra prefactor or larger refactor than originally budgeted.
  3. **Phase Shift / Log Saturation**: A subagent has accumulated heavy source/log inspection and is about to pivot into a different phase (e.g., deep diagnosis → large code rewrite).

## 4. Standardized Handoff Artifact (Zero Repo Pollution)

Write handoff notes to the OS temp directory (`$TMPDIR` or `/tmp` on Linux/macOS; `%TEMP%` on Windows)—**never** inside the tracked repository workspace—and strip all secrets/tokens.

```markdown
# Handoff: <task / ticket / repo name>

## Pointer State
- Repo & Branch: `<org/repo>` @ `<branch>` (HEAD `<sha>`)
- Issue / PR: `<URL>`
- Related Specs / Notes: `<file paths or URLs>`

## Verified Facts (Do Not Re-Discover)
- <concise verified fact + file/URL pointer>

## Completed
- <exact completed items / commits>

## Dead Ends Already Ruled Out
- <failed approach + exact error reason so successor does not repeat it>

## Remaining Checklist (For Next Subagent)
- [ ] <exact next step>

## Suggested Skills for Successor
- `<skill-1>`, `<skill-2>`
```

The main orchestrator passes **only the handoff file path** plus the concise goal to the newly spawned successor subagent.
{%- else -%}
# 子 Agent 编排与有界上下文接力协议（Autopilot 参考文档）

## 1. 极薄主指挥官纪律

上下文越长，模型越容易分心与退化。**主编排 Agent（Commander）**全程必须保持极薄上下文：
- **主上下文只保留**：精简状态面板（当前档位/阶段、工单 DAG 状态、活跃子 Agent 列表、Spec/交接文件/PR 的路径与 URL 指针）、派发/回收决策以及对 Griller 轮次的裁决作答。
- **主上下文严禁**：直接通读大段源码、拉取冗长 CI 日志、亲自编写业务代码、在主循环里多轮排错，或亲自下场手解 PR 合并冲突——全部委派给全新上下文子 Agent。

## 2. 子 Agent 角色矩阵

每个子 Agent 必须以**全新上下文窗口**启动，仅通过**指针**（文件路径、Issue/PR URL、Commit SHA）传递上下文，绝不整段复制粘贴原文：

| 角色 | 职责边界 | 隔离方式 |
| :--- | :--- | :--- |
| **Scout / Researcher（侦察/调研）** | 读取仓库规范、问题路径或一手官方文档，沉淀精简带引用的 Markdown 笔记 | 只读 / 临时笔记 |
| **Griller（对抗拷打官）** | 加载 `grilling` / `grill-with-docs` 以严苛 Staff Engineer 视角，每轮批量向 Commander 抛出 3–5 个最尖锐未决问题，经 `send_message` 最多 2–3 轮收敛至 `GRILL_CONVERGED` 并产出《拷打裁决纪要》 | 只读全新上下文 |
| **QA Shard Inspector（QA 分片巡检员）** | 在隔离 worktree/验证环境中执行 1 个串行 QA 批次（总计 3–5 批），回传结构化缺陷实证供主代理归集至唯一草稿 `spec` | 独立 QA worktree / DAG |
| **Prototyper（原型/基准）** | 构建一次性 Spike 或性能基准对比多方案，输出量化结论 | 临时目录或 `prototype/<slug>` 分支 |
| **Planner（规划）** | 撰写 `wayfinder:map`、`to-spec`、`to-tickets`、`GLOSSARY.md` 与 ADR | 只读代码 + GitHub Issue 操作 |
| **Implementer（实现）** | 严格在无交集文件边界内只完成 **1 张垂直切片工单**（或 1 个 A 档改动），遵循 `tdd` | 独立 git worktree + 分支 |
| **Merger（合并）** | 将已完成工单合入集成分支、协调合并顺序并维护 Draft PR | 集成分支 worktree |
| **Reviewer（独立审查）** | 对完整集成分支 diff 执行 `code-review` + 架构健康度门禁 | 集成分支只读审查 |
| **Fixer（集中修复）** | 一次性清零 Reviewer 提出的全部问题 | 集成分支 worktree |
| **Downstream Propagator（下游传播）** | 负责 **1 个下游仓库** 的同步、破坏性适配、CI 验收与直合主分支 | 独立仓库克隆/worktree |

## 3. 硬上下文预算、实战护栏与强制接力触发线

严禁让单个子 Agent 硬撑到上下文臃肿失焦，也严禁无节制新开子 Agent 触及会话上限。必须同时执行**事前控粒度**、**配额规划与复用**、**漂移回派变基**与**事中强制接力**：

- **事前切分铁律**：1 个子 Agent = 1 个原子阶段，或 1 个 QA 分片批次，或 1 张切片工单，或 1 个下游仓库。严禁把「调研 + 编码 + 审查 + 下游同步」塞进同一个子 Agent。
- **QA 分片上限与同角色复用**：QA 分片严格控制在 **3–5 批**；对同角色连续迭代（如 Griller 多轮对话、合后终验与环境收尾、验证监控、Fixer 连续修复）优先通过 `send_message` 复用已完成/既有子 Agent，防止触及子代理会话上限（仅在命中强制接力阈值时换新上下文），为末期独立评审与冲突处理预留充足额度（不写死特定宿主的硬数字上限）。
- **主干漂移冲突回派（严禁主代理手解冲突）**：合并期间若 `main` 漂移导致后续 PR 出现代码冲突，主代理必须直接向对应修复/实现子代理发送 `send_message` 回溯消息，由该子代理完成变基、复验与推送；**严禁主代理在主上下文里拉代码手解冲突**。
- **事中强制接力触发条件**（命中任意一条立即停手、落盘交接文件、结束当前子 Agent 并拉起全新继任者）：
  1. **重试封顶**：同一个构建/测试/CI 报错连续修复达 **3 轮**仍未收敛；
  2. **任务膨胀**：做到一半发现需要额外前置重构或改动面明显超出单窗口预算；
  3. **阶段切换 / 日志饱和**：子 Agent 已阅读大量源码或失败日志，即将从“深度排查”转入“大规模改写”。

## 4. 标准化交接载体（零仓库污染）

交接文件一律写入操作系统临时目录（Linux/macOS 为 `$TMPDIR` 或 `/tmp`，Windows 为 `%TEMP%`），**严禁写入仓库工作区**，并严格脱敏（零 Token/密钥）：

```markdown
# Handoff: <任务 / 工单 / 仓库名>

## 状态指针
- 仓库与分支：`<org/repo>` @ `<branch>`（HEAD `<sha>`）
- Issue / PR：`<URL>`
- 关联 Spec / 笔记：`<文件路径或 URL>`

## 已验证事实（继任者无需重复排查）
- <精炼事实 + 文件/URL 指针>

## 已完成项
- <具体已完成步骤 / Commit>

## 已排除的死胡同
- <失败方案 + 精确报错原因，防止继任者重踩>

## 剩余精确清单（交由下一棒）
- [ ] <具体待办步骤>

## 建议下一棒调用的技能
- `<skill-1>`、`<skill-2>`
```

主指挥官仅将**该交接文件路径**与简明目标交给新拉起的继任子 Agent。
{%- endif %}

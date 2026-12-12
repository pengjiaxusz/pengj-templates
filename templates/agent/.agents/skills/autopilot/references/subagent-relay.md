{% if options["skill_lang"] == "en" -%}
# Subagent Orchestration & Bounded-Context Relay (Autopilot Reference)

## 1. Ultra-Thin Orchestrator Discipline

Long contexts degrade model focus. The **main orchestrator agent (Commander)** must stay razor-thin across the entire run:
- **Allowed in main context**: Compact state board (current tier/phase, ticket DAG status, fixed Worker Pool slot registry, pointer paths/URLs to specs, checkpoints, handoff notes, and PRs), pointer-only subagent dispatch (passing **only target `SKILL.md` path(s) and context pointers**), wave-level aggregate merge/verify scripts, concurrent dispatch/collection of waves, answering Griller rounds, and approving Planner Reverse Check-ins.
- **Forbidden in main context**: Reading large source files (including to answer Griller), running verbose build/test logs, authoring production code, drafting `wayfinder:map`/Specs/Tickets directly in main context, paraphrasing or reciting skill instructions in dispatch prompts, calling `gh` serially per ticket/PR, debugging multi-step failures, or manually resolving PR merge conflicts directly. Delegate all heavy and planning work to fresh-context subagents.

## 2. Subagent Role Matrix & Reverse Check-in Protocol

Always start each subagent in a **fresh context window** with **pointer-only prompts** (target `SKILL.md` path(s) + file/Issue/PR/SHA pointers—never paste whole files, long logs, or paraphrased skill instructions). Every subagent MUST read its target `SKILL.md` in full on step 1:

- **Planning / Decision Skills (`wayfinder:map`, `to-spec`, `to-tickets`)**: Redirect human confirmation gates into a **Reverse Check-in** to Commander. When `Planner` combines `to-spec` + `to-tickets`, it sends **one single-batch Reverse Check-in** (testing seams + 7-section Spec skeleton + proposed ticket breakdown with titles, labels, blocking edges, and same-boundary bundling) and publishes only after Commander approves.
- **Execution Skills (`implement-spec`, `tdd`, `code-review`, `qa-accept`, etc.)**: Read the target `SKILL.md` in full on step 1 and run autonomously; send a Reverse Check-in to Commander **only** when hitting an unresolved boundary or ambiguity.

| Role | Scope & Responsibility | Isolation |
| :--- | :--- | :--- |
| **Scout / Researcher** | Read repo rules, code paths, or primary external docs; output concise cited Markdown note | Read-only / temp note |
| **Griller** | Self-read `grilling` / `grill-with-docs` as a strict Staff Engineer; batch 3–5 sharpest unresolved decision questions per round (never one-by-one) to Commander via `send_message` (max 2–3 rounds to `GRILL_CONVERGED`) and emit the Grill Decision Record | Read-only fresh context (never shared with `Planner`) |
| **Evaluator** | Autonomously evaluate discovered follow-up suggestions and whether conflicting ADRs should be superseded/amended; classify each item as Adopt-Now, Reject, or Truly-Massive-Human-Facing (core-positioning-changing only) | Read-only fresh context |
| **QA Shard Inspector** | Self-read `qa-accept` and execute 1 serial QA batch (out of 3–5 total) in an isolated worktree / verification environment; report structured defect evidence back to Commander for single `--draft` `spec` accumulation | Isolated QA worktree / DAG |
| **Prototyper / Benchmarker** | Build throwaway spike or benchmark to settle multi-option tradeoffs; report quantitative data | Temp dir or `prototype/<slug>` branch |
| **Planner** | Self-read `wayfinder` / `to-spec` / `to-tickets`; send **one single-batch Reverse Check-in** to Commander (seams + 7-section Spec skeleton + ticket table); upon approval publish via one aggregate script (`gh-issue-ops.mjs create-issue` preflight, native links, `verify-spec`) and update `GLOSSARY.md` / ADRs | Fresh context strictly isolated from `Griller` + GitHub Issue ops |
| **Implementer** | Self-read target skills (`implement-spec`, `tdd`, `git-workflow`, `pr`) and execute **1 vertical ticket** (or 1 same-boundary bundled ticket / Tier-A change) with strict file boundaries; MUST `git fetch && git rebase` onto latest target tip before `git push` | Dedicated git worktree + branch |
| **Merger** | Merge completed ticket branch into integration branch, coordinate merge order, update Draft PR | Integration branch worktree |
| **Reviewer** | Self-read `code-review`; run independent review + Architecture Health Gate on full integration diff | Read-only on integration branch |
| **Fixer** | Address all Reviewer findings cleanly in one focused pass; MUST `git fetch && git rebase` before pushing | Integration branch worktree |
| **Downstream Propagator** | Sync/adapt/verify/merge **1 downstream repository** | Isolated repo clone/worktree |

## 3. Step-Budget Compression, Worker Pool, Slot Isolation & Forced Handoff Triggers

Never let a single subagent drag on until its context bloats, never exhaust subagent session quotas prematurely, never contaminate cross-skill reasoning by reusing slots across roles, and never burn Commander turn steps on serial housekeeping. Enforce **4 step-budget compression rules**, **cross-skill slot isolation**, **bi-state checkpointing**, and **mid-flight forced handoff**:

- **Batching-First (Aggregate Scripts & Same-Turn Concurrency)**:
  - `Planner`'s approved Spec + N ticket creation/linking/status/`verify-spec` pass and Commander's wave-level PR merge + `MERGED` verification + issue closure MUST be executed via **one single aggregate script** (with `set -e`), never serial per-item `gh` calls.
  - Dispatching a wave of subagents and calling `conversations:read` to collect a finished wave's outputs MUST happen concurrently in the same turn.
- **Fixed 4–5 Slot Worker Pool & Cross-Skill Slot Isolation**:
  - **Cross-Skill Slot Isolation (Hard Rule)**: Cross-skill roles—especially **`Griller` and `Planner`**—MUST **NEVER** share or reuse the same context slot. Always spawn `Planner` in a fresh context so adversarial debate history cannot bias spec/ticket structure.
  - **Same-Role Wave Reuse**: Maintain a fixed pool of **4–5 reusable execution slots** (e.g., `Worker-1..4`). When a wave completes, reuse finished **same-role** slots via `send_message` to take the next wave's tickets, post-merge final verification, cleanup, CI monitoring, or Fixer passes—avoiding session-cap exhaustion and staggered polling waste (only spawn a fresh successor when a forced handoff trigger fires).
  - Keep QA sharding within **3–5 serial batches** and bundle same-crate / same-`giant_file_locks` / same-config-family micro-fixes into 1 ticket per `to-tickets`.
- **Mandatory Pre-Push Rebase & Main-Drift Conflict Relay**:
  - Every Implementer/Fixer subagent MUST run `git fetch && git rebase` onto the target branch's latest tip before `git push` / opening a PR, minimizing merge-drift conflicts up front.
  - If `main` still drifts during sequential PR merges and causes a conflict on a queued PR, Commander MUST send a follow-up message via `send_message` to the **owning Implementer/Fixer slot** to rebase onto latest `main`, re-verify green, and force-push. Commander must **never** check out code or manually resolve code conflicts in the main context.
- **Pre-sizing rule**: 1 subagent assignment = 1 atomic phase, OR 1 QA batch, OR 1 vertical (or same-boundary bundled) ticket, OR 1 downstream repo. Never bundle exploration + implementation + review + downstream propagation into one continuous prompt.
- **Mid-flight Forced Handoff triggers** (stop immediately, write handoff note, retire slot, spawn a fresh successor):
  1. **Retry Cap**: Fixing the same test/CI/build failure reaches **3 consecutive attempts** without converging.
  2. **Scope Expansion**: Mid-task discovery reveals an extra prefactor or larger refactor than originally budgeted.
  3. **Phase Shift / Log Saturation**: A subagent has accumulated heavy source/log inspection and is about to pivot into a different phase (e.g., deep diagnosis → large code rewrite).

## 4. Wave-Boundary External Checkpoint & Bi-State Watchdog Resume

When approaching soft step-budget limits (every 1–2 major stages or ~15–20 steps remaining):
1. **Stop launching new waves** and wait for all active subagents in the current wave to finish (`0` active background subagents required).
2. **Externalize the checkpoint** by posting a structured checkpoint comment on the primary Spec Issue (or agreed state file) containing:
   - Primary Spec `#N`, merged PRs, and closed tickets so far
   - Remaining pending tickets for the next wave (with blocking edges)
   - Reusable Worker Pool slot IDs/roles (`Worker-1..N`; never list `Griller` as reusable for `Planner`)
   - Exact first action to take upon resume
3. **Emit the bare bi-state sentinel** on the very last line of the turn (`AUTOPILOT_CONTINUE:<step_fingerprint>` when any PR/defect/wave remains, or `AUTOPILOT_DONE` only when 100% merged and verified) with no surrounding punctuation, bolding, or code fences. **Never** emit `AUTOPILOT_BLOCKED_HUMAN`, **never** omit the sentinel, and **never** end with human handoff prompts like *"If you'd like me to proceed..."*. External watchdogs automatically continue after a cooldown on `AUTOPILOT_CONTINUE` and automatically stop refresh + continuation upon `AUTOPILOT_DONE`.

## 5. Standardized Handoff Artifact (Zero Repo Pollution)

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

The main orchestrator passes **only the handoff file path**, target `SKILL.md` path(s), and the concise goal to the newly spawned successor subagent.
{%- else -%}
# 子 Agent 编排与有界上下文接力协议（Autopilot 参考文档）

## 1. 极薄主指挥官纪律

上下文越长，模型越容易分心与退化。**主编排 Agent（Commander）**全程必须保持极薄上下文：
- **主上下文只保留**：精简状态面板（当前档位/阶段、工单 DAG 状态、固定 Worker Pool 槽位表、Spec/检查点/交接文件/PR 的路径与 URL 指针）、纯指针派单（**只传目标 `SKILL.md` 路径与上下文指针**）、波次级聚合合并核验脚本、整波并发派发/回收、对 Griller 轮次的裁决作答，以及对 Planner 反向请示的批复。
- **主上下文严禁**：直接通读大段源码（含为回答 Grill 读源码）、拉取冗长 CI 日志、亲自编写业务代码、在主上下文直接撰写 `wayfinder:map`/Spec/工单、在派单提示词中转述/复述技能细则、逐个串行调用 `gh` 建单或合并、在主循环里多轮排错，或亲自下场手解 PR 合并冲突——全部重型与规划建单工作一律委派给全新上下文子 Agent。

## 2. 子 Agent 角色矩阵与反向请示协议

每个子 Agent 必须以**全新上下文窗口**启动，仅通过**指针**（目标 `SKILL.md` 路径、文件路径、Issue/PR URL、Commit SHA）传递上下文，绝不整段复制粘贴原文或在派单提示词中复述技能细则。子 Agent 首步必须完整实读目标 `SKILL.md`：

- **规划/决策类技能（`wayfinder:map`、`to-spec`、`to-tickets`）**：面向人类的确认点统一重定向为向 Commander 发起**反向请示（Reverse Check-in）**。`Planner` 合并执行 `to-spec` + `to-tickets` 时采用**单次合批反向请示**（呈报测试接缝 + Spec 7 节骨架 + 拟拆工单表含标题/标签/阻塞边/同边界合包理由），获批后再发布。
- **执行类技能（`implement-spec`、`tdd`、`code-review`、`qa-accept` 等）**：首步完整实读对应 `SKILL.md` 后自主执行，仅在遇未决边界或歧义时向主代理发起反向请示。

| 角色 | 职责边界 | 隔离方式 |
| :--- | :--- | :--- |
| **Scout / Researcher（侦察/调研）** | 读取仓库规范、问题路径或一手官方文档，沉淀精简带引用的 Markdown 笔记 | 只读 / 临时笔记 |
| **Griller（对抗拷打官）** | 首步自读 `grilling` / `grill-with-docs`，以严苛 Staff Engineer 视角每轮打包向 Commander 抛出 3–5 个最尖锐未决问题（严禁逐题单问），经 `send_message` 最多 2–3 轮收敛至 `GRILL_CONVERGED` 并产出《拷打裁决纪要》 | 只读全新上下文（严禁与 `Planner` 混用） |
| **Evaluator（独立评估官）** | 自主评估执行中浮现的后续建议及冲突 ADR 是否值得修订/替代，输出三向裁决（直接采纳实施 / 驳回舍弃 / 仅真正大规模或颠覆核心定位者留给人类参考） | 只读全新上下文 |
| **QA Shard Inspector（QA 分片巡检员）** | 首步自读 `qa-accept`，在隔离 worktree/验证环境中执行 1 个串行 QA 批次（总计 3–5 批），回传结构化缺陷实证供主代理归集至唯一 `--draft` 草稿 `spec` | 独立 QA worktree / DAG |
| **Prototyper（原型/基准）** | 构建一次性 Spike 或性能基准对比多方案，输出量化结论 | 临时目录或 `prototype/<slug>` 分支 |
| **Planner（规划）** | 首步自读 `wayfinder` / `to-spec` / `to-tickets`，向 Commander 发起**单次合批反向请示**（测试接缝 + Spec 7 节骨架 + 拟拆工单表），获批后以单次聚合脚本完成建单（`gh-issue-ops.mjs create-issue` 写前预检、原生挂链、`verify-spec`）并同步 `GLOSSARY.md` 与 ADR | 与 `Griller` 严格隔离的全新上下文 + GitHub Issue 操作 |
| **Implementer（实现）** | 首步自读目标技能（`implement-spec`、`tdd`、`git-workflow`、`pr`），严格在无交集文件边界内完成 **1 张垂直切片工单**（或 1 张同边界合包工单 / A 档改动）；`git push` 前强制 `git fetch && git rebase` 至目标分支最新 tip | 独立 git worktree + 分支 |
| **Merger（合并）** | 将已完成工单合入集成分支、协调合并顺序并维护 Draft PR | 集成分支 worktree |
| **Reviewer（独立审查）** | 首步自读 `code-review`，对完整集成分支 diff 执行独立审查与架构健康度门禁 | 集成分支只读审查 |
| **Fixer（集中修复）** | 一次性清零 Reviewer 提出的全部问题；推送前强制 `git fetch && git rebase` | 集成分支 worktree |
| **Downstream Propagator（下游传播）** | 负责 **1 个下游仓库** 的同步、破坏性适配、CI 验收与直合主分支 | 独立仓库克隆/worktree |

## 3. 步数压缩、固定槽位池、跨技能槽位隔离与强制接力触发线

严禁让单个子 Agent 硬撑到上下文臃肿失焦，严禁无节制新开子 Agent 触及会话上限，严禁跨技能混用上下文槽位污染判断，也严禁在串行杂务上浪费主代理步数。必须同时执行 **4 条步数压缩规则**、**跨技能槽位隔离纪律**、**二态检查点续跑**与**事中强制接力**：

- **聚合脚本优先铁律（Batching-First）**：
  - `Planner` 获批后批量建 Spec + N 张工单/挂链/切状态/`verify-spec`，以及主代理整波合并 PR + 核验 `MERGED` + 关单，必须写成**单次聚合脚本（带 `set -e`）一步完成**，严禁逐个串行调用 `gh`。
  - 派发整波子代理与 `conversations:read` 读取整波结果强制在**同一回合并发**发出。
- **固定 4–5 槽位复用子代理池与跨技能槽位隔离**：
  - **跨技能槽位隔离铁律**：跨技能角色——尤其是 **`Griller` 与 `Planner`**——**严禁混用同一上下文槽位**。`Planner` 必须以全新上下文启动，防止前序对抗辩论上下文污染 Spec 与工单结构判断。
  - **仅同角色跨波次复用**：优先维护 **4–5 个固定执行槽位**（如 `Worker-1..4`）。每波结束后仅允许通过 `send_message` 复用已完成**同角色**槽位领取下一波工单、合后终验、环境清理、CI 监控或 Fixer 修复，避免触及新建子代理上限并减少错峰空检损耗（命中强制接力触发线时换新槽位）。
  - QA 分片严格控制在 **3–5 批**，同 crate / 同 `giant_file_locks` / 同类配置文件的小改动按 `to-tickets` 合包为 1 张工单。
- **推送前强制 `rebase` 与主干漂移冲突回派**：
  - 每个实现/修复子代理在 `git push` 开 PR 前必须先执行 `git fetch && git rebase` 对齐目标分支最新 tip，从源头消除大部分合并漂移冲突。
  - 合并期间若 `main` 仍漂移导致后续 PR 冲突，主代理必须直接向对应修复/实现槽位发送 `send_message` 回溯消息执行变基、复验与推送；**严禁主代理在主上下文里拉代码手解冲突**。
- **事前切分铁律**：单次子 Agent 派单 = 1 个原子阶段，或 1 个 QA 分片批次，或 1 张切片/同边界合包工单，或 1 个下游仓库。严禁把「调研 + 编码 + 审查 + 下游同步」塞进同一个连续提示词。
- **事中强制接力触发条件**（命中任意一条立即停手、落盘交接文件、退休当前槽位并拉起全新继任者）：
  1. **重试封顶**：同一个构建/测试/CI 报错连续修复达 **3 轮**仍未收敛；
  2. **任务膨胀**：做到一半发现需要额外前置重构或改动面明显超出单窗口预算；
  3. **阶段切换 / 日志饱和**：子 Agent 已阅读大量源码或失败日志，即将从“深度排查”转入“大规模改写”。

## 4. 波次边界外置检查点与二态看门狗续跑

每完成 1–2 个大阶段或感知主代理剩余步数紧张（约余 15–20 步）时：
1. **停止开启新波次**，等待当前波次全部活跃后台子代理收口完毕（确保活跃后台子代理为 `0`）。
2. **外置检查点**：在主 Spec Issue 评论（或约定状态文件）写入精确恢复指针：
   - 主 Spec 编号、已合并 PR 与已关工单列表
   - 下一波待派工单及阻塞关系
   - 可复用同角色 Worker Pool 槽位 ID/角色（`Worker-1..N`；严禁把 `Griller` 标记为可复用于 `Planner`）
   - 恢复后首步精确动作
3. **末行独占输出二态哨兵（禁 `HUMAN`、禁漏发）**：在回复最后一行裸输出 `AUTOPILOT_CONTINUE:<step_fingerprint>`（仍有未合 PR/剩余缺陷/后续波次时）或 `AUTOPILOT_DONE`（仅 100% 合并终验完成时），前后不得有任何标点、加粗或代码块包裹。**严禁**输出 `AUTOPILOT_BLOCKED_HUMAN`，**严禁**漏发哨兵，**严禁**以“如需继续推进……”停下问人。外部看门狗在 `AUTOPILOT_CONTINUE` 后冷静等待自动发“继续”，在 `AUTOPILOT_DONE` 时立即自动停止刷新与续跑。

## 5. 标准化交接载体（零仓库污染）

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

主指挥官仅将**该交接文件路径**、目标 `SKILL.md` 路径与简明目标交给新拉起的继任子 Agent。
{%- endif %}

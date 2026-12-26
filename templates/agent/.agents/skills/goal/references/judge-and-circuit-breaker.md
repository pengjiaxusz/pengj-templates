<!-- PENGJ_TEMPLATE_START -->
{% if options["repo_lang"] == "en" -%}
# Dual-Gate Independent Judge, North Star Audit & Circuit Breakers

## 1. Dual-Gate Evaluation (Local Fitness + Macro North Star Completeness)

In a rolling-horizon spiral, passing the current sub-goal's tests does **not** mean the overarching North Star is done. Verification operates at two tiers so tokens are spent only where judgment is genuinely needed:

| Audit Layer | Mechanism | When Triggered | Token Cost |
| :--- | :--- | :--- | :--- |
| **Gate 1a — Mechanical Fitness** (tests green, zero lints, benchmark `<=` target) | Deterministic script / CI exit code on latest `main` | Every execution wave | **0 extra LLM tokens** |
| **Gate 1b — Subjective / UX Quality** (visual polish, interaction feel, architecture deepening) | Fresh-context **`Independent Judge`** (`--weight small`) fed only Goal Contract + metrics/screenshots + concise diff summary | Only when sub-goal includes subjective/UX criteria | Minimal bounded tokens |
| **Gate 2 — North Star Completeness Audit** (are critical modules or core fog items still missing relative to the unchanging North Star?) | Fresh-context **`North Star Auditor`** (`--weight small`) comparing North Star Outcome against real landed capabilities on `main` + `Living Fog of War` | Whenever an active sub-goal frontier clears (and before declaring `CONVERGED`) | Minimal bounded tokens |

## 2. Independent Auditor Isolation Rules

Whenever an LLM `Independent Judge` or `North Star Auditor` is invoked:
1. **Strict Fresh Context**: Never reuse any `Goal Bootstrapper`, `Horizon Explorer`, `Wayfinder Lead`, `Track Commander`, or `Racer` session as a judge or auditor.
2. **First-Hand Evidence Only**: Provide only the Goal Issue constitution, prior baseline/capabilities, latest `main` measured outputs/screenshots, and concise diff summaries—strip out execution justifications and chat transcripts.
3. **Anti-Goodhart Check**: Any attempt to pass metrics by deleting tests, weakening lints, hardcoding special cases, or violating hard invariants immediately yields `REGRESS`.

## 3. Five-State Verdict Contract

Every Step 4 audit must emit exactly one of these 5 verdicts:

- **`CONVERGED` (True North Star Completion)**: Gate 1 passes **and** Gate 2 (`North Star Auditor`) confirms the overarching North Star is observably fulfilled with no critical missing modules or unaddressed core fog -> post human-readable final summary, prune watches, `bus parent unregister`, exit.
- **`EPOCH_ADVANCED` (Spiral Upward)**: Current sub-goal/wave landed cleanly on `main` (Gate 1 passes), **but** Gate 2 identifies remaining North Star gaps or newly emerged `Living Fog of War` -> append Epoch Ledger, trigger async `skill-evolver` if signaled, and loop back to **Step 1 (`Re-Horizon`)** from the new codebase height.
- **`PROGRESS` (Mid-Epoch Advancement)**: At least one active sub-goal metric/ticket advanced cleanly with remaining frontier work -> append ledger, continue **Step 3** (and pipeline **Step 2** on spare slots).
- **`REGRESS` (Metric or Invariant Regression)**: Core metric degraded or hard invariant broken -> skip breadth discovery; dispatch a single P0 fix/revert track next wave.
- **`STALLED` (Spinning Without Progress)**: No substantive capability or metric gain (e.g., churning refactors or repeated dead-ends) -> `stalled_rounds += 1`.

## 4. Hard Circuit Breakers (Prevent Runaway Token Burn)

Long-horizon spirals do not rely on a small fixed total-round cap, but **must halt immediately**, label the Goal Issue `ready-for-human`, and hand back a crisp blocker report when any of these trip:
1. **Consecutive Stalls**: `stalled_rounds >= max_stalled_rounds` (default `2`).
2. **Consecutive Regressions**: Same invariant or core metric rated `REGRESS` for `2` consecutive waves.
3. **Optional Epoch Cap Reached**: `max_epochs` is explicitly set to a finite integer and reached.
4. **Hard External Blocker**: Missing credentials/permissions, unavailable external service, or a fundamental product-direction pivot outside the Goal Constitution's authority.
{%- else -%}
# 双条件独立裁判、北极星完备度审计与熔断细则

## 1. 双层分级验收（局部指标 + 宏观北极星完备度）

在滚动视野的螺旋演进中，“当前子目标的测试全绿”绝不等于“不变的大目标已经达成”。验收分为两道门禁，既把 Token 花在刀刃上，又防止局部达标误判提前收工：

| 验收层 | 裁判机制 | 触发时机 | Token 成本 |
| :--- | :--- | :--- | :--- |
| **门禁 1a — 机械 / 量化指标**（单测全绿、Lint 零告警、基准达标） | 直接在最新 `main` 跑确定性脚本/CI；退出码 + 结构化 JSON 即终裁 | 每次施工波次 | **0 额外 LLM Token** |
| **门禁 1b — 主观 / 体验 / 架构质量**（UI 视觉打磨、交互手感、模块深化） | 全新上下文 **`Independent Judge`**（`--weight small`），仅投喂 Goal 宪法 + 实测数据/截图 + 精简 diff 摘要 | 仅当子目标含主观/UX 标准时 | 极低有界 Token |
| **门禁 2 — 北极星完备度审计**（对照不变大目标，是否还有缺失的关键模块或核心活迷雾？） | 全新上下文 **`North Star Auditor`**（`--weight small`），对照北极星终态、当前 `main` 真实能力与 `Living Fog of War` 做宏观核查 | 每当一个活跃子目标前沿清空时（及宣告 `CONVERGED` 前必检） | 极低有界 Token |

## 2. 独立裁判隔离铁律

启用 LLM `Independent Judge` 或 `North Star Auditor` 时：
1. **严格全新上下文**：严禁复用任何 `Goal Bootstrapper`、`Horizon Explorer`、`Wayfinder Lead`、`Track Commander` 或 `Racer` 会话充当裁判。
2. **只看一手证据**：只给 Goal Issue 宪法、上轮基线与能力清单、最新 `main` 实测输出或截图 URL，屏蔽施工过程中的辩解与聊天记录。
3. **反作弊核查（防 Goodhart 刷分）**：一旦发现通过删减测试、放宽 lint、硬编码特例或破坏不可变红线来换取指标达标，一律直接判 `REGRESS`。

## 3. 五态唯一裁决契约

每轮 Step 4 必须且只能产出以下 5 种裁决之一：

- **`CONVERGED`（大目标真正收敛）**：门禁 1 全过 **且** 门禁 2（`North Star Auditor`）确认不变的北极星大目标已可观测达成、无关键缺失模块与未解核心迷雾 → 输出面向人、说人话的终局总结，清理 Watchdog 并注销 Parent，收工。
- **`EPOCH_ADVANCED`（螺旋迈上新台阶）**：当前子目标/波次已绿灯合入 `main`（门禁 1 通过），但门禁 2 确认距离大目标仍有空白模块或新浮现的 `Living Fog of War` → 追加波次账本，命中进化信号则异步甩出 `skill-evolver`，踩着新代码现实回到 **Step 1（重新眺望）**继续螺旋上升。
- **`PROGRESS`（波次内有效推进）**：当前活跃子目标至少一项指标/前沿工单实质推进且无红线倒退 → 追加账本，继续 **Step 3**（空闲槽位可并行流水线跑 **Step 2**）。
- **`REGRESS`（指标或红线倒退）**：核心指标变差或破坏红线 → 跳过广度探索，下一波直接单点派发 P0 修复/回滚轨道。
- **`STALLED`（停滞空转）**：无实质能力或指标提升（如无意义重构、反复撞墙）→ `stalled_rounds += 1`。

## 4. 硬熔断红线（允许长期螺旋，但杜绝失控空转）

长期北极星目标不靠短促的固定总轮次卡死寿命，但命中以下任一条件时**必须立即停机**，为 Goal Issue 贴 `ready-for-human` 并向人类输出精炼阻塞报告：
1. **连续停滞**：`stalled_rounds >= max_stalled_rounds`（默认 `2` 轮）。
2. **连续倒退**：同一红线或核心指标连续 `2` 波判 `REGRESS`。
3. **命中可选波次上限**：若 Goal Issue 显式设置了有限的 `max_epochs` 且已到达。
4. **外部硬阻塞**：缺凭据/权限、外部服务不可用，或遇到超出北极星宪法授权的颠覆性产品定位抉择。
{%- endif %}
<!-- PENGJ_TEMPLATE_END -->

---
name: ship
description: >-
{%- if options["skill_lang"] == "en" %}
  End-to-end delivery pipeline: run interactive grill-with-docs until consensus, then automatically execute to-spec, to-tickets, and implement-spec through PR Ready for Review.
{%- else %}
  端到端交付一条龙：先交互完成 grill-with-docs 对齐共识，确认后全自动贯通 to-spec → to-tickets → implement-spec，直到 PR Ready for Review。
{%- endif %}
disable-model-invocation: true
---

{% if options["skill_lang"] == "en" -%}
# Ship (End-to-End Pipeline)

Orchestrate the full delivery pipeline from idea to Ready-for-Review PR in one invocation:

`grill-with-docs (HITL)` → **consensus gate** → `to-spec` → `to-tickets` → `implement-spec` (AFK autopilot).

The issue tracker configuration should already be provided. If not, tell the user to run `/setup-matt-pocock-skills`.

## Phase 1: Interactive Grilling & Domain Modeling (HITL)

1. Invoke the Skill tool twice: first `"grilling"`, then `"domain-modeling"`.
2. Drive the design tree round by round until the frontier is empty. Update `GLOSSARY.md` and propose ADRs as concepts crystallize.
3. **Fold test-seam alignment into the final grilling round**: before closing Phase 1, propose the high-level test seams (preferring existing seams, as few as possible) so Phase 2 needs zero extra stops.
4. Do **not** auto-answer grilling questions on the user's behalf. Wait for explicit user confirmation that consensus is reached and autopilot may begin.

## Phase 2: Publish Spec (AFK)

Once the user confirms consensus, execute `/to-spec` rules **without pausing for further confirmation**:

1. **In-place upgrade**: if the conversation started from an existing idea issue, update that issue in place (normalize title to `spec(<scope>): <concise title>`, preserve original idea notes under Further Notes, replace body with the structured spec). Otherwise create a new spec issue.
2. Apply label `spec` (never `ready-for-agent` or GitHub default noise labels like `enhancement`).
3. Ensure native status is `Backlog` via `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs set-status`.

## Phase 3: Split & Publish Tickets (AFK)

Proceed directly to `/to-tickets` rules **without pausing for slice review**:

1. Split the spec into vertical tracer-bullet tickets (or expand–contract sequence for wide refactors).
2. Name every ticket `<type>(<scope>): [i/N] <end-to-end behavior>` (`<type>` in `feat|fix|refactor|test|docs|chore`). Never leak internal grilling question numbers (e.g., `Q1, Q2`) into titles.
3. Create tickets in dependency order (blockers first), tagging each with `ticket:<type>` (no `ready-for-agent`).
4. Use `gh-issue-ops.mjs` deterministically for every ticket:
   - `link-sub-issue --parent <spec> --child <ticket>` (verified; never silently fall back to text `Part of #N`)
   - `link-blocked-by --child <ticket> --blocker <blockers>` (verified; never silently fall back to text `Blocked by`)
5. Once all tickets are created and verified, transition the **spec and all tickets** to `Todo` via `gh-issue-ops.mjs set-status --status "Todo"`. Never bulk-set tickets to `In progress`.
6. Run `gh-issue-ops.mjs verify-spec --spec <spec>` to confirm 100% link and status integrity before coding starts.

## Phase 4: Implement Spec & Open PR (AFK)

Proceed directly to `/implement-spec`:

1. Read the verified task graph and create the integration branch.
2. Dispatch fresh-context implementer subagents in isolated worktrees for frontier tickets (`blocked_by == 0`).
3. **Strict WIP status**: flip a ticket to `In progress` (and the parent spec on the first ticket) via `gh-issue-ops.mjs set-status` **only when** its implementer subagent actually starts.
4. Merge completed tickets into the integration branch via merger subagents, open a draft PR after the first merge closing the spec and all tickets, and immediately dispatch newly unblocked frontier tickets.
5. After all tickets land on the integration branch, transition the **spec and all completed tickets** to `In review` via `gh-issue-ops.mjs set-status --status "In review"`, run `code-review`, and fix all findings in a fresh implementer subagent.
6. Mark the PR **Ready for Review**, clean up implementer worktrees, and report the final PR URL, spec/ticket summary, and verification results to the user.
{%- else -%}
# 一条龙交付（Ship）

一次调用跑通从想法打磨到 PR Ready for Review 的完整链路：

`grill-with-docs（人在回路）` → **共识闸门** → `to-spec` → `to-tickets` → `implement-spec`（全自动无人值守）。

issue tracker 配置应当已经提供给你；如果没有，请提示用户先运行 `/setup-matt-pocock-skills`。

## 阶段 1：交互式追问与领域建模（HITL）

1. 先后调用两次 Skill 工具：一次 `"grilling"`，一次 `"domain-modeling"`。
2. 按轮次推进设计树直到前沿为空；概念落定时就地更新 `GLOSSARY.md` 并在满足条件时提议 ADR。
3. **把测试接缝确认前移到追问尾声**：在结束阶段 1 前顺手提出高层测试接缝（优先复用现有接缝、数量越少越好），避免阶段 2 中途停下来再问一次。
4. **绝不**替用户自问自答。必须等用户明确确认“达成共识 / 开始执行”后，才进入全自动后半段。

## 阶段 2：发布 Spec（全自动）

用户确认共识后，直接按 `/to-spec` 规范执行，**不再停下来追问或二次确认**：

1. **原地升级**：如果本次对话源自一个已有的想法 issue，直接**原地更新**该 issue（将标题规范化为 `spec(<scope>): <简明标题>`，在 `## 补充说明` 中保留原想法要点，正文替换为标准 spec 模板）；否则新建 spec issue。
2. 贴上 `spec` 标签（**不要**贴 `ready-for-agent`，也不要贴 `enhancement` 等 GitHub 默认噪音标签）。
3. 通过 `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs set-status` 确保 spec 原生状态为 `Backlog`。

## 阶段 3：拆分并发布工单（全自动）

紧接着按 `/to-tickets` 规范执行，**跳过切片方案人工确认直接发布**：

1. 将 spec 拆分为垂直曳光弹工单（大范围重构采用扩展—收缩序列）。
2. 每张工单统一命名：`<type>(<scope>): [i/N] <端到端行为标题>`（`<type>` 取 `feat|fix|refactor|test|docs|chore`）；**严禁**把 `Q1, Q2` 等内部追问编号写进标题。
3. 按依赖顺序（阻塞者在前）逐一创建工单，每张贴上对应的 `ticket:<type>` 标签（不贴 `ready-for-agent`）。
4. 对每张工单必须调用 `gh-issue-ops.mjs` 完成确定性绑定与校验：
   - `link-sub-issue --parent <spec> --child <ticket>`（带读回校验；禁止静默降级为正文 `Part of #N`）
   - `link-blocked-by --child <ticket> --blocker <blockers>`（带读回校验；禁止静默退化为纯文本 `Blocked by`）
5. 全部工单创建并绑定校验通过后，调用 `gh-issue-ops.mjs set-status --status "Todo"` 将 **spec 与所有子工单** 统一转为 `Todo`（**严禁**提前批量设为 `In progress`）。
6. 开工前执行 `gh-issue-ops.mjs verify-spec --spec <spec>` 确认父子关系、阻塞边、标签与状态 100% 完整。

## 阶段 4：并发实现与提交 PR（全自动）

紧接着按 `/implement-spec` 执行：

1. 读取已校验的任务图，创建集成分支。
2. 为前沿（`blocked_by == 0`）工单拉起独立 worktree、全新上下文窗口的实现者 subagent。
3. **严格 WIP 状态**：只有当某张工单的实现者 subagent **真正动工时**，才调用 `gh-issue-ops.mjs set-status --status "In progress"` 将该工单（及首张开工时的父 spec）切为 `In progress`。
4. 通过合并者 subagent 将完成的工单合入集成分支，首次合并后立即开启草稿 PR（标注关闭父 spec 与全部子工单），并立刻拉起新解锁的前沿工单。
5. 全部工单合入集成分支后，调用 `gh-issue-ops.mjs set-status --status "In review"` 将 **父 spec 与所有已完成工单** 转为 `In review`，在集成分支上执行 `code-review`，并用全新实现者 subagent 集中修复全部评审意见。
6. 将草稿 PR 标记为 **Ready for Review**，清理所有实现者 worktree，向用户汇报最终 PR 链接、spec/工单状态汇总与验证结果。
{%- endif %}

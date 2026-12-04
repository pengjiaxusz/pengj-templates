---
name: to-spec
description: >-
{%- if options["skill_lang"] == "en" %}
  Turn the current conversation into a spec and publish it to the project issue tracker: no interview, just synthesis of what you've already discussed.
{%- else %}
  将当前对话整理成一份 spec 并发布到项目 issue tracker：不再追问，直接综合已讨论的内容。
{%- endif %}
disable-model-invocation: true
---

{% if options["skill_lang"] == "en" -%}
This skill takes the current conversation context and codebase understanding and produces a spec. Do NOT interview the user; just synthesize what you already know.

The issue tracker and label vocabulary should have been provided to you. If not, tell the user to run `/setup-matt-pocock-skills`.

## Process

1. Explore the repo to understand the current state of the codebase, if you haven't already. Use the project's domain glossary vocabulary throughout the spec, and respect any ADRs in the area you're touching.

2. Sketch out the seams at which you're going to test the feature. Existing seams should be preferred to new ones. Use the highest seam possible. If new seams are needed, propose them at the highest point you can. The fewer seams across the codebase, the better - the ideal number is one.

Check with the user that these seams match their expectations (skip this check only when explicitly overridden by an autonomous top-level orchestrator such as `/autopilot`).

3. Write the spec using the template below, then publish it to the project issue tracker:
   - **Title convention**: `spec(<scope>): <concise title>` (optionally append `(ADR-XXXX)` when anchored to an ADR). Never leak internal grilling question numbers (e.g., `Q1, Q2`) into titles.
   - **In-place upgrade**: if the conversation originates from an existing idea issue (or the user passed an issue number/URL), **update that issue in place** (`gh issue edit <n> --title ... --body ...`)—normalizing its title, replacing the body with the structured spec, and preserving key original idea notes under Further Notes. Do NOT create a duplicate issue.
   - **Labels & Status**: apply label `spec` via `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs ensure-labels --issue <n> --labels spec` (do NOT apply `ready-for-agent` or GitHub default noise labels like `enhancement`). Keep native status at `Backlog` (`gh-issue-ops.mjs set-status --issue <n> --status "Backlog"`) until `/to-tickets` breaks it down.

<spec-template>

## Problem Statement

The problem that the user is facing, from the user's perspective.

## Solution

The solution to the problem, from the user's perspective.

## User Stories

A LONG, numbered list of user stories. Each user story should be in the format of:

1. As an <actor>, I want a <feature>, so that <benefit>

<user-story-example>
1. As a mobile bank customer, I want to see balance on my accounts, so that I can make better informed decisions about my spending
</user-story-example>

This list of user stories should be extremely extensive and cover all aspects of the feature.

## Implementation Decisions

A list of implementation decisions that were made. This can include:

- The modules that will be built/modified
- The interfaces of those modules that will be modified
- Technical clarifications from the developer
- Architectural decisions
- Schema changes
- API contracts
- Specific interactions

Do NOT include specific file paths or code snippets. They may end up being outdated very quickly.

Exception: if a prototype produced a snippet that encodes a decision more precisely than prose can (state machine, reducer, schema, type shape), inline it within the relevant decision and note briefly that it came from a prototype. Trim to the decision-rich parts, not a working demo, just the important bits.

## Testing Decisions

A list of testing decisions that were made. Include:

- A description of what makes a good test (only test external behavior, not implementation details)
- Which modules will be tested
- Prior art for the tests (i.e. similar types of tests in the codebase)

## Out of Scope

A description of the things that are out of scope for this spec.

## Further Notes

Any further notes about the feature.

</spec-template>
{%- else -%}
本技能基于当前对话上下文与代码库理解产出一份 spec。**不要**再向用户提问追问；直接综合你已知的信息即可。

issue tracker 与标签词汇表应当已经提供给你；如果没有，请提示用户先运行 `/setup-matt-pocock-skills`。

## 流程

1. 如果尚未探索过代码库，先了解代码现状。整份 spec 统一使用项目 `GLOSSARY.md` 的领域词汇，并尊重所触及区域的 ADR。

2. 勾勒出你打算用来测试该特性的接缝（seams）。优先复用现有接缝而非新建；尽量使用最高层级的接缝；若确需新接缝，也尽量在最高层提出。全代码库范围的接缝越少越好——理想数量是一个。

与用户核对这些接缝是否符合他的预期（仅在由 `/autopilot` 等上层全自动编排器显式覆写时跳过此步）。

3. 使用下方模板撰写 spec，然后发布到项目 issue tracker：
   - **标题规范**：统一使用 `spec(<scope>): <简明标题>`（若关联 ADR 可选附 `（ADR-XXXX）`）；**禁止**把 `Q1, Q2` 等内部追问编号写进标题。
   - **原地升级**：如果本次对话源自一个已有的想法 issue（或用户传入了 issue 编号/URL），必须**原地更新**该 issue（`gh issue edit <n> --title ... --body ...`）——按规范重写标题、替换为标准 spec 正文，并在 `## 补充说明` 中保留原想法要点；**绝不**另建重复 issue。
   - **标签与状态**：调用 `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs ensure-labels --issue <n> --labels spec` 贴上 `spec` 标签（**不要**贴 `ready-for-agent` 或 `enhancement` 等默认噪音标签），并通过 `gh-issue-ops.mjs set-status --issue <n> --status "Backlog"` 保持原生状态为 `Backlog`，待 `/to-tickets` 拆单后再转为 `Todo`。

<spec-template>

## 问题陈述（Problem Statement）

从用户视角描述用户当前面临的问题。

## 解决方案（Solution）

从用户视角描述该问题的解决方案。

## 用户故事（User Stories）

一份详尽的编号用户故事列表，每条采用如下格式：

1. 作为 <角色>，我希望拥有 <功能>，以便 <收益>

<user-story-example>
1. 作为手机银行客户，我希望查看各账户余额，以便在消费时做出更明智的决策
</user-story-example>

这份用户故事列表应当非常全面，覆盖该特性的方方面面。

## 实现决策（Implementation Decisions）

已敲定的实现决策清单，可包括：

- 将要新建 / 修改的模块
- 这些模块将被修改的接口
- 开发者的技术澄清
- 架构决策
- Schema 变更
- API 契约
- 具体交互方式

**不要**写入具体文件路径或代码片段——它们很快就会过时。

例外：如果原型产出了某个比散文更精确地编码了某项决策的片段（状态机、reducer、schema、类型形态），将其内联到对应决策中并简要注明来自原型。只保留富含决策信息的核心部分，不要贴完整 demo，只留关键片段。

## 测试决策（Testing Decisions）

已敲定的测试决策清单，包括：

- 好测试的标准说明（只测外部行为，不测实现细节）
- 哪些模块将被测试
- 代码库中现有的同类测试先例（prior art）

## 范围之外（Out of Scope）

明确列出不在本次 spec 范围内的事项。

## 补充说明（Further Notes）

关于该特性的其他补充说明。

</spec-template>
{%- endif %}

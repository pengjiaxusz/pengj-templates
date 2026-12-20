---
name: how
description: >-
{%- if options["repo_lang"] == "en" %}
  Explore the codebase to answer "how does X work?", trace runtime flow, and answer placement, ownership, or layering questions ("where should this live?"). Use /why for design rationale.
{%- else %}
  探索代码库以回答“X 现在是如何工作的”、追踪运行时链路，或解答代码归属与分层问题（“新代码应该放哪”）。查设计动机请用 /why。
{%- endif %}
disable-model-invocation: true
metadata:
  credits:
    skill: how
    author: Lauren Tan (@poteto)
    source: "https://github.com/cursor/plugins/blob/main/pstack/skills/how/SKILL.md"
---

{% if options["repo_lang"] == "en" -%}
# How

Explore the codebase (read-only) to answer "how does X work?" or "where should new code live?" questions.

If the scope is ambiguous, state your interpretation upfront and explore so the user can redirect if needed.

## Approach

1. Trace the real execution path through files, types, and entry points rather than guessing from filenames. When a read-only subagent is available, delegate exploration so the main context stays clean.
2. Explain the subsystem architecture and runtime flow at the level of a senior engineer onboarding onto this area:
   - entry points and data/control flow,
   - module boundaries, invariants, and ownership,
   - exact `file:line` pointers for every key claim.
3. For placement questions ("where should this live?"), compare the candidate modules against existing ownership boundaries and give a clear recommendation.
{%- else -%}
# 代码现状剖析（How）

以只读方式探索代码库，回答“X 现在是怎么跑的？”或“新代码应该放在哪一层/哪个模块？”这类问题。

如果问题范围有歧义，先说明你的理解再开始探索，方便用户随时纠偏。

## 执行方式

1. 沿着真实代码文件、类型定义和调用入口追踪执行链路，不要靠文件名猜测。如果环境支持只读子代理，可派发只读 subagent 探索以保持主上下文干净。
2. 以“给刚接手该模块的资深工程师做架构导览”的水准输出说明：
   - 核心入口、数据流与控制流；
   - 模块边界、关键不变量与职责归属；
   - 每条核心结论都附带精确的 `file:line` 指针。
3. 若用户在问代码放置位置（“该放哪”），将候选模块与现有职责边界逐一对照后给出明确建议。
{%- endif %}

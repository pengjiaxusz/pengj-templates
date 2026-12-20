---
name: reframe
description: >-
{%- if options["repo_lang"] == "en" %}
  Teach the expert vocabulary for what you are building, borrow terms from neighboring fields that solved the same problem, then rewrite your description with them. Use for /reframe when you lack the right terminology.
{%- else %}
  为你正在做的事补齐领域专家术语，从解决过同类问题的相邻学科借用概念，再用专业词汇重写你的需求描述。当你说不清专业词或想提升表达精度时使用 /reframe。
{%- endif %}
disable-model-invocation: true
metadata:
  credits:
    skill: reframe
    author: Lauren Tan (@poteto)
    source: "https://github.com/cursor/plugins/blob/main/pstack/skills/reframe/SKILL.md"
---

{% if options["repo_lang"] == "en" -%}
# Reframe

Teach the operator the expert words for what they are building. Start from their own files, code, and description, not a generic summary.

If their description could name more than one problem, first list the two or three problems it could be, each with the one term that names it and the concrete sign that tells it apart from the others. Then teach the words for the most likely one and say why you picked it.

1. **Core terms (8 to 12, ranked by impact on what gets built)**: For each term, give:
   - the word and its meaning in one plain sentence,
   - the part of their description or code it names,
   - one real project, paper, or system that uses it that way (verify any link before citing; cut any citation you cannot confirm),
   - what it lets them ask an agent for.
2. **Neighboring fields (2 to 3)** that solved the same shape of problem under other names: for each, state what carries over, where the analogy breaks, and which useful terms come back.
3. **Blind spots**: name what they did not mention but should care about.
4. **Rewritten description**: rewrite their original description using the new words so they can send it straight into `/sharpen`, `/grill-me`, or `/to-spec`.

No padding.
{%- else -%}
# 术语重构（Reframe）

围绕用户正在做的事情，教给对方该领域的专家词汇。务必从用户的原始文件、代码和描述出发，不要泛泛而谈。

如果用户的描述可能指向不止一个问题，先列出最可能的 2–3 个问题方向，每个方向给出它的核心命名术语以及区分它们的关键信号；然后选出最可能的一个展开讲解，并说明选择理由。

1. **核心专业术语（8–12 个，按对最终实现的影响力排序）**：每个术语给出：
   - 术语名称及一句话大白话释义；
   - 它对应用户原始描述或代码中的哪一部分；
   - 一个真实采用该术语的项目、论文或系统（引用链接前必须确认有效，无法确认的直接删掉）；
   - 掌握这个词之后，可以直接向 Agent 提出什么更精准的要求。
2. **相邻领域借词（2–3 个解决过同构问题的领域）**：逐一说明哪些经验可以迁移、类比在何处失效，以及可以带回哪些实用术语。
3. **未提及的盲区**：点出用户没提到但实际很关键的考量点。
4. **重写需求**：用新学到的专业术语重写用户的原始描述，方便直接送入 `/sharpen`、`/grill-me` 或 `/to-spec`。

不要注水套话。
{%- endif %}

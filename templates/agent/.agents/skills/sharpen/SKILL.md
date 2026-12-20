---
name: sharpen
description: >-
{%- if options["repo_lang"] == "en" %}
  Make a task deeper, not bigger, then rewrite the prompt with sharper rigor, primary sources, methods, and external verification. Returns only the rewritten prompt without executing it. Use for /sharpen.
{%- else %}
  把任务往深处挖而不把范围摊大，补充专家视角、一手材料、具体方法与外部验收标准后重写提示词（只返回改写后的提示词，不直接执行）。用于 /sharpen。
{%- endif %}
disable-model-invocation: true
metadata:
  credits:
    skill: sharpen
    author: Lauren Tan (@poteto)
    source: "https://github.com/cursor/plugins/blob/main/pstack/skills/sharpen/SKILL.md"
---

{% if options["repo_lang"] == "en" -%}
# Sharpen

Produce a deeper version of the user's task, not a bigger one. Do **not** execute the task itself; return the sharpened prompt for the user to review and send.

Before rewriting the prompt, answer four things briefly:

1. **Expert gap**: what a top professional in this field would do here that the user is not asking for yet.
2. **Rawest material**: the primary, undigested sources they would start from instead of summaries.
3. **Methods and tools**: the specific techniques, measurements, or tools they would apply.
4. **Outside check**: what, other than you or the user, proves the result is right (a test, benchmark, schema, real run, or external oracle).

Then rewrite the user's prompt to ask for exactly that. Have the rewritten prompt instruct the agent to prototype any choice an experiment can settle and recommend an option from observed evidence, leaving product or preference calls that no experiment can settle for the user to decide.
{%- else -%}
# 需求深化（Sharpen）

把用户的任务做得**更深**，而不是把范围摊得**更大**。**不要**直接执行原任务，只返回打磨后的提示词供用户审阅和发送。

在重写提示词之前，先简明回答四件事：

1. **专家视角**：该领域的顶尖从业者在这里会做哪件用户还没提到的关键动作。
2. **一手原材料**：他们会从哪些未经二手消化的最原始材料出发。
3. **方法与工具**：他们会具体动用哪些技术方法、度量手段或工具。
4. **外部验证标准**：除了你和用户的主观判断之外，什么外部实证能证明结果是对的（测试、基准、规范、真实运行输出等）。

随后按以上四点重写用户的提示词。重写后的提示词应要求 Agent：凡是能通过实验验证的选择，先做最小原型并基于实测证据给出推荐；只把实验无法裁决的产品或偏好取舍留给用户拍板。
{%- endif %}

---
name: in-your-own-words
description: >-
{%- if options["repo_lang"] == "en" %}
  Restate in your own words what you think the user's goals are, what problem they are trying to solve, and where ambiguity could creep in before acting. Use for /in-your-own-words.
{%- else %}
  动手前先用你自己的话复述用户的目标、要解决的问题以及最容易产生歧义的地方，确认对齐后再执行。用于 /in-your-own-words。
{%- endif %}
disable-model-invocation: true
metadata:
  credits:
    skill: in-your-own-words
    author: Lauren Tan (@poteto)
    source: "https://github.com/cursor/plugins/blob/main/pstack/skills/in-your-own-words/SKILL.md"
---

{% if options["repo_lang"] == "en" -%}
# In Your Own Words

Before changing any code or running a long workflow, restate in your own words:

1. **Goal**: what the user is trying to achieve and who consumes the result.
2. **Problem**: what is currently broken, missing, or painful.
3. **Key ambiguity**: point out the single place most likely to be read two different ways, and state your default interpretation.

Wait for confirmation before acting if any ambiguity changes the design or scope.
{%- else -%}
# 用自己的话复述（In Your Own Words）

在改任何代码或启动长流程之前，先用你自己的话简明复述：

1. **目标**：用户想达成什么、结果交付给谁、对方拿到后要做什么。
2. **问题**：当前具体哪里坏了、缺了或痛点在哪。
3. **最大歧义点**：指出一处最容易被理解成两种意思的地方，并说明你的默认理解。

如果歧义会影响设计或范围，先等用户确认再动手。
{%- endif %}

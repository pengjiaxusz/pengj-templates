---
name: unslop
description: >-
{%- if options["repo_lang"] == "en" %}
  Cut AI tells, filler phrases, and formulaic patterns from any prose while preserving meaning and intended tone. Use for /unslop on docs, READMEs, PR descriptions, or articles.
{%- else %}
  清理文本中的 AI 腔、废话填充和模板化套话，同时保留原意与目标语气。适用于文档、README、PR 说明或文章润色，用于 /unslop。
{%- endif %}
disable-model-invocation: true
metadata:
  credits:
    skill: unslop
    author: Lauren Tan (@poteto)
    source: "https://github.com/cursor/plugins/blob/main/pstack/skills/unslop/SKILL.md"
---

{% if options["repo_lang"] == "en" -%}
# Unslop

Edit text to remove AI patterns. Scan for the tells below, then rewrite. Preserve meaning and match the intended tone.

## Patterns to cut

- **Trailing participial fluff**: cut "-ing" tails that add no fact ("highlighting...", "ensuring...").
- **Vague attributions**: name the source or delete ("experts believe", "industry standard").
- **Inflated AI vocabulary**: replace words like *delve, crucial, pivotal, showcase, testament, underscore, vibrant, foster, landscape, utilize, leverage* with plain words (*use, key, show*).
- **Hollow linking verbs**: say "is" or "has", not "serves as", "stands as", "boasts", "features".
- **Formulaic rhetoric**: cut "not just X, but Y", forced lists of three, and fake "from X to Y" ranges.
- **Abstract metaphor nouns**: replace *substrate, wedge, vector, nexus, primitive, paradigm, ratchet, flywheel, north star* with the concrete thing.
- **Punctuation and formatting tells**: avoid decorative emojis, overusing em dashes, bolding every noun, or redundant bold-colon labels that restate the sentence.
- **Filler and chatbot phrasing**: cut "in order to", "it is important to note that", praise openers, and generic wrap-up conclusions.
- **Vague feelings instead of facts**: say what it does with a mechanism or number; cut any sentence that could appear unchanged in another project's docs.
- **Passive clutter**: prefer active voice, one clear idea per sentence, and concrete verbs over adverbs.
{%- else -%}
# 去 AI 味润色（Unslop）

扫描并清理文本中的 AI 模板化表达，在保留原意与目标语气的前提下重写为干净、具体的文字。

## 重点清理模式

- **空洞修饰尾巴**：删掉不增加事实信息的尾巴（如“从而进一步确保了……”“充分体现了……”）。
- **模糊归因**：像“业界普遍认为”“专家指出”这类说法，要么给出具体来源，要么直接删掉。
- **高频 AI 浮夸词**：把“赋能、抓手、闭环、生态、范式、显著提升、至关重要、全面覆盖、深入探索”换成具体动作或平实说法。
- **套路化修辞**：删掉“不仅……而且……”“从 X 到 Y（非真实区间）”、强行凑排比三件套。
- **抽象比喻名词**：把空泛的“底座、飞轮、北极星、范式跃迁”换成它指代的具体对象。
- **排版与标点腔**：去掉装饰性 emoji、滥用破折号、每个名词都加粗，以及重复正文内容的“**性能：**性能得到了提升”式标签。
- **填充语与客服腔**：删掉“值得注意的是”“为了能够”“希望这能帮到你”以及空泛的总结段。
- **只写感受不写事实**：直接写出机制或数字；凡是原封不动贴到别的项目文档里也成立的套话，直接删掉。
- **冗长被动句**：优先主动语态，一句说清一件事，用准确动词代替堆砌副词。
{%- endif %}

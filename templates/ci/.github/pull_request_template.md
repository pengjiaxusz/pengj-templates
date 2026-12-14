<!-- {% if options["skill_lang"] | default("zh") == "en" %}Pull request checklist. Delete the sections that do not apply.{% else %}拉取请求自查清单。用不上的小节可以删掉。{% endif %} -->

## {% if options["skill_lang"] | default("zh") == "en" %}What changed{% else %}改了什么{% endif %}

## {% if options["skill_lang"] | default("zh") == "en" %}Evidence{% else %}验证证据{% endif %}

<!-- {% if options["skill_lang"] | default("zh") == "en" %}When changes match `.github/visual-manifest.toml` `ui_paths`, attach 1-3 curated data-saving visuals (WebP screenshot, target < 300 KB, <= 1 MiB, PNG only when lossless pixel comparison is explicitly required; or high-compression H.264 MP4, <= 20s, <= 4 MiB) via `gh >= v2.107.0 --attach` (or state `[skip-visual: <reason>]` for pure non-visual refactors).{% else %}改动命中 `.github/visual-manifest.toml` 中的 `ui_paths` 时，须通过 `gh >= v2.107.0 --attach` 附 1–3 个精选省流量原生 `user-attachments` 视觉证据（WebP 截图，目标 < 300 KB、硬上限 <= 1 MiB，无损像素级诊断比对可特例附 PNG；或高压缩 H.264 MP4 短视频，<= 20s、<= 4 MiB）；纯重构请注明 `[skip-visual: <理由>]`。{% endif %} -->

## {% if options["skill_lang"] | default("zh") == "en" %}Checklist{% else %}自查清单{% endif %}

- [ ] {% if options["skill_lang"] | default("zh") == "en" %}Every commit subject follows `type(scope): subject`.{% else %}每个提交标题都写成 `type(scope): 摘要`。{% endif %}
{%- if options["commit_zh"] | default(false) %}
- [ ] {% if options["skill_lang"] | default("zh") == "en" %}Every commit subject is written in Chinese (at least 2 Han characters); the type and the scope stay English.{% else %}每个提交标题都用中文（至少 2 个汉字），type 与 scope 保留英文。{% endif %}
{%- else %}
- [ ] {% if options["skill_lang"] | default("zh") == "en" %}Every commit subject is written in English; no Han characters in it.{% else %}每个提交标题都用英文，不含汉字。{% endif %}
{%- endif %}
- [ ] {% if options["skill_lang"] | default("zh") == "en" %}The `gate` check is green (including visual evidence when `ui_paths` are touched).{% else %}`gate` 这项检查是绿的（命中 `ui_paths` 时已附原生视觉证据或显式豁免）。{% endif %}

{% if options["skill_lang"] | default("zh") == "en" %}
> The check runs on the server, so it needs nothing from your machine. To catch the same problems before pushing, enable the local gate once: `just doctor --fix` (or `pengj-templates-cli gate hooks install`).
{% else %}
> 这项检查跑在服务端，不依赖你的机器。想在推送前就发现同样的问题，本地门禁启用一次即可：`just doctor --fix`（或 `pengj-templates-cli gate hooks install`）。
{% endif %}

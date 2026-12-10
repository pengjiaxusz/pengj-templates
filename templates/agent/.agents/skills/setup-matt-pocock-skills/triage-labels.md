{% if options["skill_lang"] == "en" -%}
# Label Vocabulary

Workflow readiness (`Backlog` / `Todo` / `In progress` / `In review`) and rejection/duplicate states (`Done` / `Not planned` / `Duplicate`) are tracked via **GitHub native Issue Status** and close reasons—do **not** use `ready-for-agent` or `wontfix` labels.

## Artifact & Workflow Labels

| Label | Meaning |
| :--- | :--- |
| `spec` | Parent specification issue |
| `ticket:feat` | Implementation ticket: new feature |
| `ticket:fix` | Implementation ticket: bug fix |
| `ticket:refactor` | Implementation ticket: refactoring |
| `ticket:test` | Implementation ticket: testing and verification |
| `ticket:docs` | Implementation ticket: documentation and ADR |
| `ticket:chore` | Implementation ticket: build, CI, or maintenance |
| `wayfinder:map` | Wayfinder decision map |
| `wayfinder:research` | Wayfinder research ticket |
| `wayfinder:prototype` | Wayfinder prototype ticket |
| `wayfinder:grilling` | Wayfinder grilling ticket |
| `wayfinder:task` | Wayfinder prerequisite task |
| `bug` | Standalone bug report |

## Exception Triage Labels

| Canonical role | Repo label | Meaning |
| :--- | :--- | :--- |
| `needs-triage` | `needs-triage` | Incoming issue waiting for maintainer evaluation |
| `needs-info` | `needs-info` | Blocked waiting for more information |
| `ready-for-human` | `ready-for-human` | Exception: must be handled by a human instead of an agent |

Run `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs sync-labels --prune-defaults` to bootstrap this vocabulary and remove deprecated GitHub default noise labels (while strictly protecting `autorelease:*`); label descriptions are automatically localized to Chinese or English based on the repository (override with `--lang zh|en`).
{%- else -%}
# 标签词汇表（Label Vocabulary）

工作流就绪与推进状态（`Backlog` / `Todo` / `In progress` / `In review`）以及关闭原因（`Done` / `Not planned` / `Duplicate`）统一由 **GitHub 原生 Issue Status** 承载，**不再**使用 `ready-for-agent` 或 `wontfix` 标签。

## 工件与工作流标签

| 标签 | 含义 |
| :--- | :--- |
| `spec` | 父级规格说明（Spec）issue |
| `ticket:feat` | 实施工单：新特性 |
| `ticket:fix` | 实施工单：缺陷修复 |
| `ticket:refactor` | 实施工单：重构 |
| `ticket:test` | 实施工单：测试与门禁验收 |
| `ticket:docs` | 实施工单：文档、术语表与 ADR |
| `ticket:chore` | 实施工单：构建、CI 或维护 |
| `wayfinder:map` | Wayfinder 决策主地图 |
| `wayfinder:research` | Wayfinder 调研工单 |
| `wayfinder:prototype` | Wayfinder 原型工单 |
| `wayfinder:grilling` | Wayfinder 追问决策工单 |
| `wayfinder:task` | Wayfinder 前置任务工单 |
| `bug` | 独立缺陷报告 |

## 例外分诊标签

| 技能中的规范名 | 本仓库 tracker 中的标签 | 含义 |
| :--- | :--- | :--- |
| `needs-triage` | `needs-triage` | 外部或未整理 issue，等待维护者评估 |
| `needs-info` | `needs-info` | 信息不足，等待补充 |
| `ready-for-human` | `ready-for-human` | 例外标记：需人类亲自实现或拍板（默认工单归 Agent） |

运行 `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs sync-labels --prune-defaults` 即可一键初始化上述标签并清理 GitHub 默认噪音标签（严格保护 `autorelease:*`）；脚本会自动识别中/英文仓库并写入对应语言的标签说明（也可用 `--lang zh|en` 显式指定）。
{%- endif %}

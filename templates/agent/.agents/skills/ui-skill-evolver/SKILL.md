---
name: ui-skill-evolver
description: >-
{%- if options["repo_lang"] == "en" %}
  Dedicated fresh-context subagent skill for upstream-first UI skill self-iteration: distills human UI critiques or recurring UX Critic / Parity QA defects into first-principles design rules or static lint gates, updates the upstream single source of truth (template repo or upstream UI framework repo—never patching downstream .agents/skills/ directly), prevents bloat via deduplication/pruning, hot-syncs back into the active downstream workspace for immediate reuse, and returns a <= 5-line receipt.
  Triggers: /ui-skill-evolver, ui-skill-evolver, evolve UI skill, distill UI lesson, self-iterate design skill.
{%- else %}
  面向独立全新上下文子代理的上游优先 UI 技能自我迭代技能：将人类 UI 吐槽或 UX Critic / Parity QA 复现缺陷按第一性原理蒸馏为通用设计原则或静态门禁规则，直接更新顶层模板仓或上游 UI 框架真源（严禁就地魔改下游 `.agents/skills/`），内置去重防膨胀与溯源护栏，热同步回当前活跃下游工作区供下一轮即时生效，并仅回传 `≤ 5` 行精炼回执。
  Triggers: /ui-skill-evolver, ui-skill-evolver, 技能自我迭代, UI 规范进化, 蒸馏设计教训.
{%- endif %}
---

<!-- PENGJ_TEMPLATE_START -->
{% if options["repo_lang"] == "en" -%}
# UI Skill Evolver — Independent Upstream Self-Iteration Subagent

Turns recurring UI failures and human design critiques into permanent, first-principles improvements in the **upstream single source of truth**—without polluting the main working agent's context.

## 1. Isolation & Invocation Contract

- **Always a Dedicated Fresh Subagent**: Never run upstream skill editing, template syncing, or cross-repo git operations inside the main feature/refactor agent. The caller dispatches a dedicated **`Skill Evolver`** subagent passing only a **<= 10-line Lesson Payload**:
  ```markdown
  - Source: <human_critique | ux_critic | parity_qa | code_review>
  - Severity & Recurrence: <S0/S1/S2> | <first_seen | recurring_N_times>
  - Phenomenon: <1–2 sentences describing what looked ugly, confusing, or broken>
  - Evidence Pointer: <Issue/PR URL or screenshot path>
  - Active Downstream Workspace: <path + current branch>
  ```
- **Ultra-Short Return Receipt**: Retire immediately after returning **<= 5 lines**:
  - Updated upstream repo & commit/PR
  - Distilled rule / static gate added or merged
  - Hot-sync status for active downstream workspace (`SYNCED` | `SKIPPED`)

## 2. Confidence Gate (Prevent Upstream Pollution)

Before touching any upstream repository, check eligibility:
- **Human UI Critique (`human_critique`)**: **High confidence — always eligible** for first-principles distillation.
- **Automated Findings (`ux_critic`, `parity_qa`, `code_review`)**: Eligible **ONLY** if severity is **`S0/S1`** OR the same root-cause pattern has recurred **`>= 2` times** across pages/rounds. One-off minor quirks stay in the local project Issue and MUST NOT pollute upstream skills.

## 3. Three-Step First-Principles Distillation

### Step 1 — Abstract Phenomenon to First Principles
- **Hard Prohibition**: NEVER record project-specific, page-specific, or one-off fixes (e.g., *"don't put page X's button on the bottom right"*).
- Ask *"Why did this look wrong or behave awkwardly?"* covering both **Appearance** and **Behavior** (e.g., CRUD symmetry, reversibility, friction calibration), and express the invariant at the first-principles level—anchoring to established canonical principles (Norman, Cooper, Nielsen, Fogg, *Refactoring UI*) where applicable instead of inventing verbose ad-hoc prose.

### Step 2 — Route Strictly to the Upstream Single Source of Truth
NEVER edit downstream `.agents/skills/` directly (they are managed template/subrepo projections and will be overwritten). Route by ownership:

| Rule Category | Upstream Single Source of Truth | Preferred Artifact |
| :--- | :--- | :--- |
| Mechanically checkable invariant (hardcoded colors, banned layout primitives, badge overflow, unauthorized custom styling) | Template gate / framework static check script | **Static lint / gate rule FIRST** (prune redundant prose) |
| Framework-agnostic visual/UX principle or anti-pattern | Top-level template repo (`ui-design` L0: `14-antipatterns.md`, `13-audit-rubric.md`, or matching L0 slice) | Concise rule + positive/negative contrast |
| Framework-specific widget selection, density, overlay, or styling rule | Top-level template layer for that UI framework (e.g., `unbound-ui-design`) or upstream UI framework repo | Matching framework design reference slice |
| Workflow / review / QA blind spot | Top-level template repo (`ui-refactor`, `code-review`, `qa-accept`, `go`) | Tightened gate or checklist item |

### Step 3 — Anti-Bloat, Deduplication & Provenance
1. **Read target slice first**: If an existing rule already covers the root cause, **sharpen or strengthen the existing rule** instead of appending a duplicate bullet.
2. **Consolidate & Prune**: Keep each reference slice compact. Whenever a rule is promoted into an automated static gate/lint, trim the corresponding prose down to a one-line pointer.
3. **Provenance**: Include the originating Issue/PR reference in the upstream commit message so any misfired rule can be audited or reverted cleanly.

## 4. Two-Speed Distribution (Fast Local Reuse, Zero PR Spam)

1. **Hot Sync (Immediate — Active Downstream Repo Only)**:
   - After committing/merging the upstream skill update, immediately sync the updated skill back into the **active downstream workspace** (via the project's `template-sync` / `subrepo-sync` mechanism) so the very next Prototyper, Implementer, or QA subagent benefits immediately.
2. **Federation Cascade (Deferred — All Other Downstream Repos)**:
   - Do **not** spam PRs across every downstream repository on every single incremental UI lesson. Defer full federation propagation (via `discover-dependents.mjs` + `template-sync`) to milestone closure or a batched sync pass.
{%- else -%}
# UI Skill Evolver — 独立上游 UI 技能自我迭代子代理

将反复踩坑的 UI 缺陷与人类吐槽，按第一性原理沉淀回**上游单一真源**，且全程在独立全新上下文子代理中运行，绝不污染主工作 Agent 的上下文。

## 1. 隔离与派单契约

- **强制独立全新子代理**：严禁在主开发/重构 Agent 内直接切仓改模板、跑同步或处理跨仓 git。主控只需打包一份 **≤ 10 行结构化经验包**派发给全新的 **`Skill Evolver`** 子代理：
  ```markdown
  - 来源：<human_critique | ux_critic | parity_qa | code_review>
  - 严重度与复现：<S0/S1/S2> | <首次 | 复现 N 次>
  - 现象：<1–2 句描述哪里丑、乱、难用或货不对板>
  - 证据指针：<Issue/PR URL 或截图路径>
  - 当前活跃下游工作区：<路径 + 当前分支>
  ```
- **极简回执即毁**：完成后立即销毁，仅向主控回传 **≤ 5 行回执**：
  - 更新的上游仓库与 Commit/PR
  - 新增/合并的规则或静态门禁摘要
  - 当前活跃下游仓热同步状态（`SYNCED` | `SKIPPED`）

## 2. 置信度门槛（防止污染顶层模板）

动上游仓库前先过置信度门槛：
- **人类直接吐槽 / 设计意见（`human_critique`）**：**最高置信度，直接准入**第一性原理蒸馏。
- **AI 评审/QA 发现（`ux_critic`、`parity_qa`、`code_review`）**：**仅当**严重度为 **`S0/S1`**，或同一根因跨页面/跨轮次复现 **`≥ 2` 次**时才准入上游；单次偶发小瑕疵只记在当前仓 Issue，严禁污染顶层模板。

## 3. 第一性原理蒸馏三步法

### 第 1 步 — 现象抽象为第一性原理
- **硬禁令**：严禁把单页/单项目的特例写进通用技能（如“别把某某页的按钮放右下角”）。
- 同时从**外观**与**行为**双支柱追问“为什么这里看起来丑、用起来诡异或逻辑残缺？”（如 CRUD 生命周期对称、可逆性、摩擦力匹配），抽象到第一性原理不变量，并优先锚定业界经典原则（Don Norman、Alan Cooper、Nielsen、BJ Fogg、*Refactoring UI*）以精炼表达，避免堆砌临时凑数的长篇细则。

### 第 2 步 — 精准路由至上游单一真源
**严禁就地修改下游仓 `.agents/skills/`**（它们是模板/子仓投影，下次同步即被覆盖）。按归属精准落盘：

| 规则类别 | 上游单一真源 | 首选落盘形态 |
| :--- | :--- | :--- |
| 可机械判定的不变量（硬编码色、禁用布局原语、Badge 超标、未经授权的自定义样式） | 模板门禁 / 框架静态检查脚本 | **静态门禁 / lint 优先**（同步精简冗余文字） |
| 跨框架通用视觉/交互原则或反模式 | 顶层模板仓（`ui-design` L0：`14-antipatterns.md`、`13-audit-rubric.md` 或对应分片） | 精炼规则 + 正反例对照 |
| 特定 UI 框架的控件选型、密度、浮层或样式约束 | 顶层模板仓对应的框架层（如 `unbound-ui-design`）或上游 UI 框架仓 | 对应框架设计参考分片 |
| 工作流、评审或 QA 盲区 | 顶层模板仓（`ui-refactor`、`code-review`、`qa-accept`、`go`） | 收紧对应门禁或核对项 |

### 第 3 步 — 去重防膨胀与归因溯源
1. **先读后写、合并优先**：若目标分片已有同类原则，优先**强化/精炼旧条款**而非盲目追加重复条目。
2. **控制篇幅、文字下沉代码**：守住分片精简预算；凡已由静态门禁/lint 强制拦截的条款，将文档侧缩减为一行指针。
3. **归因溯源**：上游 commit 信息必须附带来源 Issue/PR 指针，确保万一某条规则写偏可一键定位回滚。

## 4. 双速分发策略（当下热生效，收口再级联）

1. **热同步（立即生效，仅当前活跃下游仓）**：
   - 上游提交/合入后，立即通过项目既有 `template-sync` / `subrepo-sync` 机制将更新同步回**当前正在干活的下游工作区**，让下一轮 Prototyper、Implementer 或 QA 子代理立刻吃到新规则。
2. **联邦全量级联（延后合批，杜绝刷屏 PR）**：
   - 严禁每蒸馏 1 条小规则就给全账号所有下游仓发 PR；其余未活跃下游仓的传播统一延后至大任务里程碑收口或批量同步波次（走 `discover-dependents.mjs` + `template-sync`）。
{%- endif %}
<!-- PENGJ_TEMPLATE_END -->

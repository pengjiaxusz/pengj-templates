---
name: ui-refactor
description: >-
{%- if options["repo_lang"] == "en" %}
  Framework-agnostic clean-room multi-agent UI refactoring and prototype-to-implementation parity pipeline: isolates legacy layout anchoring bias via disposable fresh-context subagents (Intent Extractor -> Clean-Room Prototyper -> Interactive Playwright UX Critic -> Feasibility Mapper 3-state governance gate -> Implementer -> Real-App Parity & Usability QA), supports 3-tier sizing (Tier S/M/L with L-0 Global Shell Blueprint), linked multi-issue traceability, non-blocking async ui-gap escalation under /go, and immediate lesson dispatch to skill-evolver.
  Triggers: /ui-refactor, ui-refactor, UI refactor, clean-room UI redesign, prototype parity QA.
{%- else %}
  框架无关的净室多 Agent UI 重构与原型保真闭环技能：通过用完即毁的全新上下文子代理切断旧布局上下文污染（需求提炼 Intent Extractor -> 净室 HTML 原型 Prototyper -> Playwright 实操把玩评审 UX Critic -> 控件映射与偏差审批 Feasibility Mapper 三态门禁 -> 正式实现 Implementer -> 实机对比与可用性 QA），支持 S/M/L 三档裁剪（含全局重构 L-0 壳层母版先行）、多阶段关联 Issue 留痕、`/go` 模式非阻塞异步 `ui-gap` 建单，以及触发独立 `skill-evolver` 技能自我迭代。
  Triggers: /ui-refactor, ui-refactor, UI 重构, 净室重构, 原型评审, 界面重构.
{%- endif %}
---

<!-- PENGJ_TEMPLATE_START -->
{% if options["repo_lang"] == "en" -%}
# UI Refactor — Clean-Room Multi-Agent UI Redesign & Parity Pipeline

A framework-agnostic orchestration workflow for fixing ugly, cramped, or poorly structured UIs without letting legacy layout code contaminate the redesign, while preventing HTML prototypes from diverging wildly during real framework implementation.

## 1. Core Principles

1. **Zero Legacy Contamination (Information Firewall)**: Only the Stage 0 `Intent Extractor` may read legacy UI layout code. Every downstream design agent (`Prototyper`, `UX Critic`) is physically isolated from legacy view files so it cannot anchor onto bad layouts.
2. **Strict Commander Isolation & Disposable Subagents**: The main orchestrator **NEVER executes design, coding, auditing, or backend fixes itself**—it exclusively dispatches subagents, tracks receipts/status, and routes next steps to protect its context window. Every stage—and every Critique or QA iteration—runs in a **fresh context window** and retires immediately after externalizing its artifacts and returning a `<= 15`-line receipt.
3. **No Dual CSS Maintenance**: Do **not** hand-maintain a mirrored HTML component library for the target UI framework. Let HTML prototypes explore layout, information architecture (IA), hierarchy, and interaction flow freely (optionally consuming an auto-exported design-tokens CSS variable sheet if the project provides one), and enforce framework alignment through the Stage 3 `Feasibility Mapper` gate.
4. **Zero Unauthorized Custom Styling**: Implementers MUST NOT bypass standard UI framework widgets with ad-hoc low-level custom drawing/styling unless explicitly approved via a `🔴` decision.
5. **Appearance + Behavior Dual Pillar (Canonical Anchors)**: UI quality requires both **Appearance** (*Refactoring UI*, Bringhurst, Müller-Brockmann, Tufte) and **Behavior** (*The Design of Everyday Things* by Don Norman, *About Face* by Alan Cooper, Fogg Behavior Model / *Tiny Habits*, *Don't Make Me Think*, Jakob Nielsen's 10 Usability Heuristics). Both HTML prototypes and real builds MUST be visually inspected and interactively exercised across positive AND adversarial lifecycle flows—never judged from source code alone.
6. **Scope-Driven Resolution of Behavioral & Underlying Gaps (Unified Rule)**: Whenever an irrational behavioral defect is discovered (e.g., users can insert/disable an item but cannot delete it) and the codebase has **no explicit design comment or spec** justifying that restriction, treat it as a real design bug and **fix it end-to-end in the same run** (never punt to the user or defer). Task splitting is driven strictly by **task size / blast radius**, never by task category (UI vs. backend): small scope -> fix directly inside the Implementer subagent with no extra Issue; large scope -> split child Issue(s) and dispatch fresh subagent(s) to finish them all within the same run. Apply the **Pit-of-Success** rule: when a UI defect stems from silent failure (e.g., unresponsive buttons) or caller misuse of an underlying UI/engine framework, root-cause and harden the underlying framework, shared control, or default behavior instead of merely patching a single page.

## 2. Three-Tier Adaptive Sizing

Choose the smallest tier that matches the blast radius:

| Tier | Scope | Workflow |
| :--- | :--- | :--- |
| **Tier S (Small Widget / Local Tweak)** | Single dialog, status item, spacing/alignment fix | Skip clean-room extraction & HTML prototype. Mandatory mount of matched `ui-design` + framework design skill -> Implement -> 1-round real-app screenshot & control-tree check. |
| **Tier M (Single Page / Module Overhaul)** | Redesigning or building 1 page or self-contained workspace | Compact clean-room: Stage 0 (`Intent Extractor`) -> Stage 1 (2 HTML variants) -> Stage 2 (`UX Critic`, max 2 rounds) -> Stage 3 (`Feasibility Mapper`) -> Stage 4 (`Implementer`) -> Stage 5 (`Parity QA`, max 2 rounds). |
| **Tier L (Global / Multi-Page IA Overhaul)** | Whole-app shell, navigation topology, and multiple domain pages | Two-wave clean-room: **L-0 Global Shell & Design Blueprint** first (locks navigation topology, density allocation per surface, shared headers/toolbars/drawers/empty-state conventions into a Project UI Master Blueprint), then **L-1 Domain Pages** in parallel wearing that Master Blueprint (3 HTML variants, max 3 Critique rounds, max 3 Parity QA rounds). |

## 3. Six-Stage Clean-Room Pipeline

### Stage 0 — Intent Extractor & Behavioral Auditor (Read-Only Legacy; Retires Immediately)
- **Context**: The **only** subagent permitted to read legacy UI code.
- **Outputs** (saved to the `intent` child Issue or external artifact dir; templates in `references/checklists-and-templates.md`):
  1. **`UI-Intent Spec` (Pure Behavior, IA & Behavioral Audit Contract)**: User goals, task flows, high- vs. low-frequency action hierarchy, data entities, state transitions, AND an **Entity Lifecycle & Behavior Audit Matrix** (Create / Read / Update / Delete / Toggle / Undo / Reset per `ui-design` L0 `09-behavior-and-interaction.md`). Actively flag missing or awkward behaviors (`Behavior Gap`, e.g., insert-without-delete with no intentional immutability comment) as mandatory fixes in the spec—never passively transcribe broken legacy behavior. **Hard Prohibition**: MUST NOT describe legacy layout geometry, old tab/sidebar splits, or legacy view filenames.
  2. **4-State Stress Dataset**: Concrete realistic payloads for **(1) Empty**, **(2) Normal**, **(3) Dense / Long-Text Overflow**, and **(4) Loading / Error** states (defeats "beautified mock data" prototypes).
  3. **Engineering Contract Anchors (Isolated from Prototyper)**: Command/API bindings, automation/accessibility IDs, keyboard shortcuts, and i18n keys that implementation must preserve so refactoring UI does not break automation or test suites.

### Stage 1 — Clean-Room Prototyper (Blind to Legacy Code)
- **Inputs**: `UI-Intent Spec` + 4-State Stress Dataset + Project UI Master Blueprint (if Tier L) + matched `ui-design` / framework design skill + optional auto-exported design tokens CSS. **MUST NOT** receive legacy UI paths or Engineering Contract Anchors.
- **Outputs**: **2–3 structurally distinct interactive HTML prototypes** (stored on a throwaway `prototype/<slug>` branch or temp artifact dir, never merged to default branch).
  - Structural differences only (different IA, navigation, or primary interaction model—never color-only wallpaper variants).
  - Built-in lightweight floating bar to switch **Variants**, **4 Stress States**, **Light / Dark Theme**, and **Target Viewport Presets** (desktop + narrow/compact).

### Stage 2 — Interactive UX Critic (Fresh Context Every Round)
- **Execution**: Launch the HTML prototype in a headless browser (e.g., Playwright). Execute both core positive tasks AND **adversarial lifecycle checks** (create -> edit -> toggle -> delete -> cancel/`Esc` rollback -> undo -> empty/duplicate input) across **all 4 stress states**, **light/dark themes**, and **desktop + narrow viewports**. Capture before/after screenshots, record actual click step counts, and check overflow/clipping (assert nav/header child bounding boxes and visibility inside `overflow: hidden` flex bars—never rely solely on root `scrollWidth <= clientWidth`).
- **Complete Multi-Variant Preview Parity**: In the `prototype` Issue, prefer publishing a clickable live interactive HTML preview (see **Section 4.5 — Public Preview Publishing**) so reviewers can switch Variants A/B/C, 4 stress states, themes, and viewports directly, AND attach side-by-side screenshots of **every evaluated variant (Variant A, B, C)** captured under the **exact same viewport, theme, and stress state**. **Hard Prohibition**: Never attach multiple state shots of only the winning variant (e.g., Variant A expanded/collapsed) while omitting Variant B/C screenshots, which makes structural tradeoffs unreadable to human reviewers.
- **Evaluation**: Score against the **6-dimension rubric** (Visual Hierarchy, Density/Spacing, Alignment/Consistency, Visual Restraint, Task Flow Efficiency, and **Behavioral Integrity & Ergonomics**; 1–5 each) using `ui-design` L0 (`09-behavior-and-interaction.md`, `13-audit-rubric.md`, `14-antipatterns.md`). Behavioral defects (insert-only traps, dead ends, unconfirmed destructive wipes, silent edit discard, dishonest controls) are **S0/S1 blockers**.
- **Mandatory Critique Quota**: Even when recommending approval, MUST identify at least **2 weakest areas or edge risks** and explain why they are acceptable—prevents rubber-stamping.
- **Convergence & Circuit Breaker**:
  - **Pass**: `0` S0/S1 usability/behavioral/layout blockers + all **6** rubric dimensions `>= 4/5` + no new structural defects across consecutive rounds.
  - **Hard Cap**: Max **3 rounds** (2 for Tier M). If still divergent at cap: in interactive mode, present top-2 screenshots & tradeoffs to the human; in `/go` autonomous mode, pick the highest-scoring variant with zero S0/S1 blockers and record rejected tradeoffs in the `prototype` Issue.

### Stage 3 — Feasibility Mapper (Pre-Implementation Governance Gate)
- **Inputs**: Approved HTML prototype + target UI framework's real widget/token APIs and framework design skill.
- **Output**: **Feasibility Mapping Ledger** classifying every UI region/component into one of three states:
  - `🟢 Native Direct`: Maps 1:1 to existing standard framework widgets & semantic tokens. Implement directly.
  - `🟡 Framework-Styled Adaptation`: Preserves 100% of layout topology, IA, and interaction flow, while visual skin converges to native framework chrome/tokens. **Document expected visual deltas explicitly** before coding so delivery never feels like a surprise.
  - `🔴 Beyond Framework / Custom Required`: The HTML prototype achieved a noticeably better widget or visual treatment that standard framework widgets cannot express.
    - **Interactive Chat Mode**: Pause and ask the human to choose: (1) accept standard-widget fallback, (2) upstream the new widget/style into the UI framework first, or (3) authorize scoped local custom styling.
    - **Autonomous `/go` Mode (Non-Blocking)**: **NEVER pause or block the pipeline.** Strictly fall back to existing standard framework widgets (**zero unauthorized custom styling**), continue shipping, and open an async **`ui-gap`** (`ready-for-human`) GitHub Issue for human post-review in Phase 4. **Visual Evidence Gate (Zero Missing / Fake Comparisons)**:
      1. **Every single `🔴` gap MUST have dedicated, focused visual proof**—never leave any gap item screenshot-free or pad with unrelated general-page screenshots.
      2. **True paired comparison only**: Never paste two states of the same variant (e.g., Variant A open vs. closed) as a "comparison". Each gap MUST pair **(a) Ideal Prototype evidence** (prefer a clickable live interactive HTML preview link via Section 4.5 showing all relevant options/tiers such as 3 density levels or Variant A/B/C, plus focused prototype shot(s)) with **(b) Real-App Fallback shot** (same page, viewport, and theme showing what shipped today), led by **1–2 plain-language sentences** explaining the visible user-facing difference before any framework API details.
      3. **Stage 5 Mandatory Backfill**: Either open the `ui-gap` Issue once Stage 5 captures real-app fallback shots, or if pre-opened in Stage 3, Stage 5 `Parity QA` MUST backfill every missing real-app fallback shot before closing Stage 5 (zero lingering "screenshots TBD" placeholders).

### Stage 4 — Implementer
- **Inputs**: `UI-Intent Spec` + Engineering Contract Anchors + Approved Prototype (screenshots + structure) + Feasibility Mapping Ledger + matched `ui-design` & framework design skill.
- **Discipline**: Implement clean production code preserving all Engineering Contract Anchors. **Hard Prohibition**: No ad-hoc custom low-level drawing/styling outside explicitly approved `🔴` ledger entries.
- **Live-Wiring & Visibility Guardrail**: Default module-local skeleton primitives to `pub(crate)` (avoid blanket `pub use` re-exports) so Rust `dead_code` directly flags unused helpers. Trace every new shell component and skeleton primitive to an active call site inside the main render tree (reading a config/width field alone is fake wiring). Add an L-0 shell semantic-tree/render-tree integration assertion proving the root shell actually mounts the target navigation widget and standard header. For Tier L, **L-0 shell must pass real-app pixel screenshots before starting L-1 page waves**.

### Stage 5 — Real-App Parity & Usability QA (Fresh Context Every Round)
- **Execution**: Run the real built application using the project's native automation/control harness (e.g., UI control CLI, Playwright, or `qa-accept` desktop runner). Exercise all core tasks and capture real screenshots across themes/viewports. **Real-app pixel screenshots from this branch's compiled binary are the sole PASS proof**—when desktop warm workers are full (`0/N`) or `DISPLAY` is absent, wait/retry, dispatch `live-desktop`, or emit a `BLOCKED` / `【auto-resume: ...】` anchor; **never** downgrade to headless unit-test PASS.
- **Dual Comparison**:
  1. **Prototype Parity**: Verify layout topology, IA, density profile, and task flow match the approved HTML prototype (allow minor native font/chrome differences; reject layout collapse, missing affordances, or unrecorded downgrades).
  2. **Governance, Usability & Real Behavioral Loops**: Verify adherence to the Feasibility Mapping Ledger (zero unauthorized custom styling), zero layout shift, and real end-to-end behavioral persistence (create, edit, toggle, delete, cancel/`Esc`, undo actually work against real state—no dummy buttons).
  3. **`ui-gap` Visual Closure**: If any async `ui-gap` Issue exists, verify every listed `🔴` gap has complete, paired Ideal vs. Real-App Fallback screenshots (same viewport/theme, zero unpictured items or "TBD" placeholders) before signing off Stage 5.
- **Convergence & Circuit Breaker**: Loop `Parity QA (fresh) -> Fixer` up to a hard cap of **3 rounds** (2 for Tier M). If unresolved at cap, escalate root cause in an Issue rather than looping indefinitely.

## 4. Linked Multi-Issue Traceability Graph

Keep stages cleanly separated instead of dumping everything into one giant Issue:
- **Parent Spec Issue (`ui-refactor(<scope>): ...`)**: Top-level tracker linking all phase issues and final visual closure.
- **Child 1 — `intent`**: `UI-Intent Spec` + 4-State Stress Dataset + Engineering Contract Anchors.
- **Child 2 — `prototype`**: Prototype branch pointer, Playwright screenshots (WebP via `gh --attach`), UX Critic scorecards, final selection, and Feasibility Mapping Ledger.
- **Child 3 — `impl` (1..N)**: Vertical implementation tickets referencing Child 1 & Child 2 as acceptance baseline.
- **Child 4 — `qa-parity`**: Side-by-side HTML prototype vs. real-app screenshots, interactive QA log, and fix rounds.
- **Optional Async `ui-gap` Issue(s)**: Created for unapproved `🔴` gaps in `/go` mode (`ready-for-human`), linked from Parent Spec and surfaced in Phase 4 summary.

## 4.5 Public Interactive Preview Publishing (`pengjiaxusz/static-previews`)

When sharing interactive HTML prototypes or visual comparison pages in GitHub Issues (since GitHub blocks inline HTML rendering in issue attachments), publish a live clickable preview to the public GitHub Pages bucket **`pengjiaxusz/static-previews`**:

- **Strict Source-vs-Export Isolation (Mandatory)**:
  - **Local / Private-Repo Prototype Drafts (Unsanitized)**: Prototypes kept locally or on a private repo's throwaway `prototype/<slug>` branch MUST keep real domain copy, fields, and terminology so developers can review business semantics accurately. **Never** sanitize internal/private drafts.
  - **Public Export Copy (Sanitization Mandatory for Private Repos)**: Sanitization applies **strictly and exclusively** to the exported copy pushed from a **private** repo to `pengjiaxusz/static-previews`. Before pushing the exported copy:
    1. Replace all real project, product, and organization names, file paths, API/symbol names, issue numbers, and real business data/logs with generic or meaningless placeholders (e.g., `App Shell`, `Panel A`, `Section 1`, `Item 01`, `Sample Metric 42.0 ms`, `Lorem ipsum`).
    2. Set a neutral `<title>UI Preview</title>` and strip internal comments.
    3. Only include screenshots in the public bucket if captured from a sanitized dummy-data fixture with window titles/paths cropped or masked; otherwise keep unsanitized real-app screenshots strictly inside the private repo's `user-attachments` and link only the sanitized HTML preview publicly.
  - **Public Repos**: Repositories that are already public (e.g., `unbound-ui`) do not require placeholder sanitization when publishing previews.
- **Anonymous Path, Fast Upload & 30-Day Lifecycle**:
  - Publish strictly to `main` (never create project-named branches) under an anonymous path: `p/<YYYYMMDD>-<12-hex>/index.html` -> live URL `https://pengjiaxusz.github.io/static-previews/p/<YYYYMMDD>-<12-hex>/index.html`.
  - Use an anonymous commit message: `chore: publish <YYYYMMDD>-<12-hex>` (zero project or issue identifiers).
  - Always upload via GitHub Contents API or `git clone --depth=1` (never full clone). Directories older than **30 days** are pruned weekly and history is compacted to a single orphan commit (add an empty `.keep` file inside the directory only if long-term retention is explicitly needed).

## 5. Self-Iteration Hook (`skill-evolver`)

Whenever Stage 2 (`UX Critic`), Stage 5 (`Parity QA`), or human feedback surfaces a reusable UI design lesson (S0/S1 defect, recurring `>= 2` times across pages/rounds, or any direct human UI critique), the orchestrator packs a `<= 10`-line **Lesson Payload** and dispatches an independent fresh-context **`Skill Evolver`** subagent pointing to `.agents/skills/skill-evolver/SKILL.md` so upstream skills evolve and hot-sync immediately for subsequent rounds without polluting the orchestrator's context.
{%- else -%}
# UI Refactor — 净室多 Agent UI 重构与原型保真闭环技能

一套与具体项目和 UI 框架解耦的 UI 重构编排工作流：通过上下文物理隔离切断旧垃圾布局的锚定效应，通过 Playwright 实操把玩评审与三态控件映射门禁解决“HTML 原型很美、落地货不对板”与“未经允许私自魔改样式”两大顽疾。

## 1. 核心原则

1. **零旧布局污染（信息防火墙）**：全流程中**仅阶段 0（`Intent Extractor`）允许阅读旧 UI 布局代码**；后续设计子代理（`Prototyper`、`UX Critic`）与旧视图代码物理隔离，从根源杜绝“读了烂代码又写出烂布局”。
2. **主控严格不干活 + 用完即毁的全新上下文子代理**：主控（Commander）**严禁亲自执行任何设计、编码、审计或底层修补**，只负责派发子代理、核验收据回执与推进下一步，死守宝贵的主上下文空间。每个阶段——以及每一轮评审或 QA——都必须在**全新上下文窗口**中启动，产物外置落盘后仅回传 `≤ 15` 行精炼回执即销毁。
3. **不维护第二套 CSS 组件库**：严禁为目标 UI 框架手工维护一套镜像 HTML 组件库。允许 HTML 原型自由探索布局、信息架构（IA）、视觉层级与交互流（若项目能自动导出单文件设计 Token CSS 变量表则顺手引用，零人工维护），落地一致性由阶段 3 `Feasibility Mapper` 三态门禁守卫。
4. **严禁未经允许的私自自定义样式**：Implementer 严禁绕过框架标准控件手绘野生样式，除非该区域在三态账本中明确标为 `🔴` 且获得人工授权。
5. **外观 + 行为双支柱（经典权威锚定）**：UI 质量由**外观**（*Refactoring UI*、Bringhurst、Müller-Brockmann、Tufte）与**行为**（《设计心理学》Don Norman、《交互设计精髓》Alan Cooper、《福格行为模型 / 行为设计学》BJ Fogg、《点石成金》Steve Krug、Nielsen 可用性十原则）共同决定。无论是 HTML 原型还是实机产物，都必须真正运行起来把玩正向流程与**逆向/边界生命周期**并视觉核验截图，严禁只读代码判好坏。
6. **按任务量驱动的行为与底层缺陷一并修复（统一调度原则）**：凡发现不合理的行为逻辑缺陷（如只能插入与停用、无法删除），只要代码/注释中没有明确说明“业务刻意禁止删除”，即视为真实设计 Bug **在本次任务内一并根治**（绝不甩给用户“以后再说”）。是否拆 Issue 与拆子代理**只按改动量决定**，不按“UI 还是后端”做特殊分流：改动量小则由实现子代理顺手一并修完、无需单开 Issue；改动量大则拆分子 Issue 并派发独立子代理在本次闭环内全部完成。同时贯彻底层防呆优先（**Pit of Success**）：凡 UI 缺陷源于静默失效（如点击无响应的死按钮）或对底层 UI/引擎框架的误用，必须追查并加固底层框架、公共控件或默认行为，绝不止步于在单页打补丁。

## 2. 三档自适应裁剪

按改动影响面选择最小够用档位，避免小改动杀鸡用牛刀：

| 档位 | 适用范围 | 流程裁剪 |
| :--- | :--- | :--- |
| **Tier S（小组件 / 局部微调）** | 单个弹窗、状态栏项、局部间距或对齐修复 | 跳过净室提炼与 HTML 原型；强制挂载命中的 `ui-design` + 框架设计技能 → 直接实现 → 单轮实机截图与语义树自检。 |
| **Tier M（单页重做 / 新增页面）** | 重构或新建单个业务页或独立工作区 | 精简净室：阶段 0（`Intent Extractor`）→ 阶段 1（2 套结构差异 HTML 原型）→ 阶段 2（`UX Critic`，最多 2 轮）→ 阶段 3（`Feasibility Mapper`）→ 阶段 4（`Implementer`）→ 阶段 5（`Parity QA`，最多 2 轮）。 |
| **Tier L（全局多页信息架构重构）** | 整个应用的顶层壳层、导航拓扑与多业务页重构 | 两波净室：先跑 **L-0 全局壳层与设计母版**（锁死全局导航拓扑、各页密度档位分配、统一页头/工具栏/抽屉/空状态范式，产出《项目级 UI 母版契约》）；再并发跑 **L-1 各业务页**（所有 Prototyper 必须戴着母版契约做净室原型；3 套变体，评审与 QA 上限各 3 轮）。 |

## 3. 六段式净室流水线

### 阶段 0 — 需求提炼与行为缺陷诊断（`Intent Extractor`，只读旧代码，用完即毁）
- **权限**：全流程**唯一允许读旧 UI 代码**的子代理。
- **产出**（落盘至 `intent` 子 Issue 或外置产物目录，模板见 `references/checklists-and-templates.md`）：
  1. **`UI-Intent Spec`（纯行为、信息架构与行为审计契约）**：用户目标、核心任务流、高频/低频操作分级、数据实体与状态流转，以及必填的**《实体生命周期与行为审计表》**（对照 `ui-design` L0 `09-behavior-and-interaction.md` 逐项核查增/查/改/删/启停/撤销/重置）。严禁当被动传话筒——若发现旧逻辑存在“能增不能删”等无合理注释佐证的行为缺陷，必须主动标为 **`Behavior Gap`** 并写入待修复行为清单。**硬禁令：严禁出现旧布局几何、旧页签/侧栏划分或旧视图源码文件名。**
  2. **4 态压力数据集**：提供真实可用的 **(1) 空态、(2) 常规态、(3) 超密/超长文案极限态、(4) 加载与报错态** 测试数据，彻底戳破“只在 3 条美颜假数据下好看”的原型陷阱。
  3. **工程契约锚点清单（对 Prototyper 不可见）**：必须保留的命令/API 入口、自动化/无障碍节点标识、快捷键与多语言 key 边界，仅供实现与验证阶段接线，防大改版炸掉控制面与回归测试。

### 阶段 1 — 净室原型（`Clean-Room Prototyper`，盲审旧代码）
- **输入**：`UI-Intent Spec` + 4 态压力数据集 + 《项目级 UI 母版契约》（若为 Tier L）+ 命中的 `ui-design` / 框架设计技能 + 可选自动导出的 Token CSS。**严禁**传入旧 UI 代码路径与工程契约锚点。
- **产出**：**2–3 套结构级截然不同的 HTML 交互原型**（存于一次性 `prototype/<slug>` 分支或临时产物目录，绝不合入主干）。
  - 变体间必须存在**结构级差异**（不同的信息架构、导航形态或主交互载体），严禁只换颜色凑数。
  - 原型内置轻量悬浮切条，支持一键切换 **方案变体**、**4 态压力数据**、**浅/深双主题**与 **目标视口尺寸**（常规桌面 + 窄窗）。

### 阶段 2 — 交互评审（`Interactive UX Critic`，每轮换新上下文）
- **实操要求**：使用无头浏览器（如 Playwright）打开 HTML 原型，跑通核心正向任务的同时强制执行**逆向与破坏性生命周期自检**（新建 → 修改 → 启停 → 删除 → 取消/`Esc` 回滚 → 撤销 → 空值/重复值提交），覆盖 **4 种压力态**、**浅/深双主题**与**宽/窄视口**，采集操作前后截图、实测点击步数与溢出/裁切指标（严禁仅查根容器 `scrollWidth <= clientWidth`，须增加 `overflow: hidden` flex 顶栏/导航子项的边界与可见性断言以防字符硬裁切或末项静默丢失）。
- **全方案同条件预览与对比硬门禁**：`prototype` Issue 优先发布可点击的在线交互 HTML 预览链接（见 **第 4.5 节 — 公开交互预览发布规范**），让审阅者可直接切换方案 A/B/C、4 态压力数据、主题与视口，同时附齐**全部参评变体（方案 A / B / C）在相同视口、相同主题、相同压力态下的并排对比截图**。**严禁**只贴胜出方案（如仅方案 A）的展开/折叠或多状态图而漏掉方案 B / C，导致人类回看时根本看不出各方案的结构差异与取舍依据。
- **量化评分**：对照 `ui-design` L0（`09-behavior-and-interaction.md`、`13-audit-rubric.md`、`14-antipatterns.md`）按 **6 维量表**（视觉层级、密度/留白、对齐与一致性、视觉克制、任务路径效率、**行为完整性与交互直觉**，每维 1–5 分）打分。凡出现能增不能删、死胡同、无确认/撤销的不可逆误删、静默丢弃修改或控件语义诡异等行为缺陷，一律判 **S0/S1 阻断打回**。
- **强制挑刺配额**：即便判定放行，也必须明确指出当前方案**最弱的 ≥ 2 个环节或边界风险**及可接受理由，杜绝“看一眼首屏就给 4.5 分和稀泥”。
- **收敛与熔断标准**：
  - **通过线**：`0` 个 S0/S1 行为/可用性或布局阻断 + **6 维**得分全部 **≥ 4/5** + 连续两轮不再出现新的结构性缺陷。
  - **硬上限**：最多 **3 轮**（Tier M 为 2 轮）。到限仍未收敛时：人机对话模式输出前 2 套对比截图与取舍点交人类拍板；`/go` 全自动模式选无 S0/S1 阻断且总分最高者推进，并在 `prototype` Issue 记明已否决方案与权衡。

### 阶段 3 — 控件映射与偏差门禁（`Feasibility Mapper`，实现前翻译卡点）
- **输入**：定稿 HTML 原型 + 目标 UI 框架真实控件/Token API 与框架设计技能。
- **产出**：**《控件映射与偏差账本》**，逐区标清三态之一：
  - `🟢 原生直落`：直接对应框架现有标准控件与语义 Token，直接进实现。
  - `🟡 框架风格收敛`：布局拓扑、信息层级与交互流 100% 保留，仅视觉皮肤收敛为框架原生材质与控件样式；**编码前即明示视觉差异预期**，消除交付落差。
  - `🔴 超出框架能力 / 需自定义`：HTML 原型确实做出了比当前框架标准件明显更好看或更好用的控件/样式。
    - **人机对话模式**：暂停并交由用户三选一拍板：① 接受降级用标准件；② 先去上游 UI 框架补控件/升级默认样式再落地；③ 特批本页局部自定义。
    - **`/go` 全自动模式（严禁阻塞）**：**绝不硬熔断停机等人工**。一律走保守安全路径——**强制降级用现有标准控件落地（零未经允许的私自自定义）**，主流程继续跑完合入；同时开立带 `ui-gap`（`ready-for-human`）标签的异步 GitHub Issue，在阶段 4 交付总结中呈报供人类事后拍板。**视觉证据硬门禁（零缺图、零伪对比）**：
      1. **逐项必有图**：无论单项单开还是多项汇总，**每一项 `🔴` 缺口都必须配齐专属、对准差异焦点的截图**，严禁任意缺口无图留白，或拿无关通用页截图充数。
      2. **必须是真对比（严禁伪对比）**：严禁只贴同一方案的两种状态（如方案 A 的展开态与折叠态）冒充方案对比。每项缺口必须成对给出 **① 理想原型证据**（优先附第 4.5 节的在线可交互 HTML 预览链接，完整演示多档位或多方案取舍如三档密度或方案 A/B/C，并配聚焦原型图）与 **② 实机降级图**（同一页面、同一视口、同一主题下当前标准控件的实际落地效果），并先用 **1–2 句大白话**说明肉眼可见的用户体验差异，再写底层 API/成本细节。
      3. **阶段 5 强制回填核销**：优先在阶段 5 集齐双图后统一开单；若阶段 3 提前开立占位单，**阶段 5 `Parity QA` 必须补齐全部缺口的实机降级截图并回贴至对应 `ui-gap` Issue**，严禁留着“待阶段 5 补图”的烂尾占位直接收口。

### 阶段 4 — 正式实现（`Implementer`）
- **输入**：`UI-Intent Spec` + 工程契约锚点清单 + 定稿原型（截图与结构说明）+ 《控件映射与偏差账本》+ 命中的 `ui-design` 与框架设计技能。
- **红线纪律**：完整保留工程契约锚点；凡账本中未标 `🔴 且获人工授权` 的区域，**严禁**绕过标准控件手绘野生样式。
- **真接线与可见性防线**：模块内骨架原语默认 `pub(crate)`（避免笼统 `pub use` 重导出掩盖 `dead_code`），让 Rust 编译器直接拦截未接入原语；逐一追踪新增壳层组件与骨架原语在主渲染树中的真实调用点（仅读配置/宽度字段属假接线）。补齐 L-0 壳层语义树/渲染树集成断言，验证根壳层实际挂载目标导航组件与标准页头；Tier L 下 **L-0 壳层经实机像素截图验绿后，再推进 L-1 页面波次**。

### 阶段 5 — 实机对比与可用性 QA（`Parity & Usability QA`，每轮换新上下文）
- **实操要求**：通过项目原生 UI 自动化/控制面工具（如无障碍语义树控制 CLI、Playwright 或 `qa-accept` 云端桌面热机）真实运行并操作编译后的程序，采集多视口、多主题实机截图。**本次分支真实编译产物的实机像素截图是唯一 PASS 凭证**；当桌面热机满载（`0/N`）或无 `DISPLAY` 时，应等待重试、拉起 `live-desktop`，或留 `BLOCKED` / `【自动续跑：...】` 阻塞锚点，**严禁**降级为无头单测 PASS。
- **双维度核验**：
  1. **原型保真度（Parity）**：核验布局拓扑、信息层级、密度档位与核心任务流是否与定稿 HTML 原型一致（允许框架固有字体/微距差异，零容忍布局塌陷、控件丢失或未声明降级）。
  2. **治理合规、真实手感与行为闭环（Usability & Behavior）**：核验是否严格遵守《控件映射与偏差账本》（无私自魔改样式）、零布局抖动，并在真实后端/状态层上把增、改、启停、删、取消/`Esc`、撤销全跑通（杜绝“画了删除按钮却没接真逻辑”）。
  3. **`ui-gap` 视觉证据闭环核销**：若存在异步 `ui-gap` Issue，放行阶段 5 前必须核验**每一项 `🔴` 缺口**都已补齐同视口/同主题的「理想原型 vs. 实机降级」成对对比图，零缺图、零“待补图”占位残留。
- **自愈上限**：`Parity QA（换新）→ Fixer` 循环硬上限 **3 轮**（Tier M 为 2 轮）；到限仍未收敛则熔断记录根因（多为框架能力阻塞），严禁无限空转。

## 4. 多阶段关联 Issue 留痕拓扑

严禁把所有过程堆进同一个巨型 Issue，按阶段拆分并互相关联：
- **父 Spec Issue（`ui-refactor(<scope>): ...`）**：总控台，挂接全部阶段子 Issue 与最终视觉收口。
- **子 Issue 1 — `intent`**：存 `UI-Intent Spec`、4 态压力数据集与工程契约锚点清单。
- **子 Issue 2 — `prototype`**：存一次性原型分支指针、Playwright 交互截图（`gh --attach` WebP）、UX Critic 评分卡、定稿结论与《控件映射与偏差账本》。
- **子 Issue 3 — `impl`（1..N）**：按页面/模块拆分的实现工单，以子 Issue 1 & 2 为验收基线。
- **子 Issue 4 — `qa-parity`**：存定稿原型 vs. 实机运行并排对比图、交互 QA 记录与修复轮次。
- **可选异步 `ui-gap` Issue**：`/go` 模式下由未获批 `🔴` 项触发（标 `ready-for-human`），挂链至父 Spec 并在阶段 4 汇总呈报。

## 4.5 公开交互预览发布规范（`pengjiaxusz/static-previews`）

GitHub Issue 附件会强制下载 HTML 无法直接渲染网页；当需要在 Issue 中提供可直接点击打开的交互式 HTML 原型或对比页时，统一发布至公开 GitHub Pages 预览仓库 **`pengjiaxusz/static-previews`**：

- **原稿与公开副本严格隔离（硬红线）**：
  - **本地 / 私有仓库内的原型原稿（不脱敏）**：保存在本地或私有仓库一次性 `prototype/<slug>` 分支里的原型，**必须保留真实业务文案、真实字段与术语**，方便开发者准确评审业务语义，绝不因为公开预览规则而破坏内部原稿。
  - **公开预览导出副本（私有仓库强制脱敏）**：脱敏规则**仅作用于从私有仓库导出并推送至 `pengjiaxusz/static-previews` 的副本**。推送前必须完成：
    1. 将所有真实项目名、产品名、组织名、文件路径、源码符号/API 名称、真实 Issue 编号及真实业务数据/日志，全部替换为通用词或无意义占位符（如 `App Shell`、`Panel A`、`Section 1`、`Item 01`、`Sample Metric 42.0 ms`、`Lorem ipsum`）。
    2. 页面 `<title>` 统一改为中性标题（如 `UI Preview`），清理内部开发注释。
    3. 仅当实机截图取自纯脱敏假数据夹具且已裁剪/遮盖窗口标题栏与路径时，才允许随网页放进公开预览库；若无法彻底脱敏，真实客户端截图**严禁进入公开库**，继续留在目标私有仓库的 `user-attachments` 中，公开库只放脱敏交互 HTML。
  - **公开仓库自身**：原本即为公开的仓库（如 `unbound-ui`）发布预览时无需替换业务文案。
- **匿名路径、极速推送与 30 天自动压仓生命周期**：
  - 统一只推 `main` 分支（严禁建带项目名的分支），路径采用匿名日期 + 随机短码：`p/<YYYYMMDD>-<12位随机hex>/index.html`，对应直达链接 `https://pengjiaxusz.github.io/static-previews/p/<YYYYMMDD>-<12位随机hex>/index.html`。
  - 提交信息统一匿名化：`chore: publish <YYYYMMDD>-<12位随机hex>`（路径、分支、提交信息中零项目名、零 Issue 号）。
  - 推送时一律走 GitHub Contents API 或 `git clone --depth=1`（严禁全量克隆）。仓库每周自动清理超过 **30 天** 的过期预览并压平为单个孤儿提交以保持秒级克隆；仅当明确需要长期保留时，在目录内放置空文件 `.keep` 豁免清理。

## 5. 自我迭代触发钩子（联动 `skill-evolver`）

在阶段 2（`UX Critic`）、阶段 5（`Parity QA`）或用户试用反馈中，凡发现具备复用价值的 UI 设计教训（`S0/S1` 高危缺陷、跨页面/跨轮次复现 `≥ 2` 次，或用户直接提出的 UI 批评），主控立即打包 `≤ 10` 行**结构化经验包**，派发独立全新上下文的 **`Skill Evolver`** 子代理（指向 `.agents/skills/skill-evolver/SKILL.md`）完成上游真源沉淀与当前仓热同步，让下一轮子代理即时受益且零污染主控上下文。
{%- endif %}
<!-- PENGJ_TEMPLATE_END -->

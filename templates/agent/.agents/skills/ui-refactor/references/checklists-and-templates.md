{% if options["repo_lang"] == "en" -%}
# UI Refactor Checklists & Artifact Templates

Reusable, framework-agnostic templates for `ui-refactor` stages. Keep every artifact concise, factual, and free of cross-stage contamination.

## 1. Stage 0 — `UI-Intent Spec` Template (Legacy-Layout-Free)

> **Hard Check before saving**: Verify zero mentions of legacy sidebar/tab geometry, old Rust/TS/CSS view file paths, or legacy widget names.

```markdown
# UI-Intent Spec: <Surface / Domain Name>

## 1. User Goals & Primary Jobs-To-Be-Done
- Primary job (80% frequency): ...
- Secondary jobs (15% frequency): ...
- Rare / admin jobs (5% frequency): ...

## 2. Core Task Flows (Ordered by Frequency)
1. **<Flow Name>**: Trigger -> Required Inputs -> System Feedback -> Completion State (Target: <= N steps)
2. ...

## 3. Information Architecture & Data Entities
- Primary entity: <fields, priority tier: primary / secondary / detail-on-demand>
- Actions & prominence: <at most 1 primary CTA per view; list secondary/destructive actions>

## 3.5 Entity Lifecycle & Behavior Audit Matrix (`ui-design` L0 `§9.1`–`§9.6`)
| Entity | Create | Read | Edit | Delete | Toggle | Undo / Cancel | Behavior Gaps Found (No Explicit Immutability Comment) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| `<Entity>` | Y/N | Y/N | Y/N | Y/N | Y/N | Y/N | `None` or `Behavior Gap: <missing action -> fix in this run>` |

## 4. 4-State Stress Dataset
- **Empty**: <zero-item scenario + recommended onboarding CTA>
- **Normal**: <typical 5–10 realistic items with varied lengths>
- **Dense / Overflow**: <100+ items, 80-char paths/titles, long CJK/ASCII strings, multiple active statuses>
- **Loading / Error**: <in-flight progress/rate/ETA + recoverable error state with retry>

---
## [IMPLEMENTER-ONLY] Engineering Contract Anchors (DO NOT pass to Prototyper)
- Commands / APIs that must remain reachable: `...`
- Automation / a11y selectors or IDs to preserve: `...`
- Localization / i18n dictionary boundaries: `...`
- Mandatory regression tests: `...`
```

## 2. Stage 2 — `UX Critic` Scorecard & Evidence Receipt

```markdown
# UX Critique — Round <k>/<max>

## Interaction Evidence (Playwright / Headless Browser)
- Variants tested: A, B, C
- Viewports & Themes: Desktop + Narrow (<920px), Light + Dark
- 4 Stress States verified: Empty / Normal / Dense / Loading-Error
- Task Step Counts: Flow 1 = X steps, Flow 2 = Y steps
- Adversarial Lifecycle Check: Create -> Edit -> Toggle -> Delete -> Cancel/`Esc` -> Undo -> Empty/Duplicate input = PASS/FAIL
- Overflow & Nav Clipping Check: Root `scrollWidth <= clientWidth` + nav/header child bounding boxes & visibility (catches `overflow: hidden` silent truncation) = PASS/FAIL
- Screenshots attached: <file paths or user-attachments URLs>

## 6-Dimension Rubric (1–5; pass requires >= 4 on all & 0 S0/S1)
| Dimension | Variant A | Variant B | Variant C | Notes |
| :--- | :---: | :---: | :---: | :--- |
| Visual Hierarchy | /5 | /5 | /5 | |
| Density & Spacing | /5 | /5 | /5 | |
| Alignment & Consistency | /5 | /5 | /5 | |
| Visual Restraint (Low Noise) | /5 | /5 | /5 | |
| Task Flow Efficiency | /5 | /5 | /5 | |
| Behavioral Integrity & Ergonomics (`§9.1`–`§9.6`) | /5 | /5 | /5 | |

## S0/S1 Blockers (Must be 0 to pass)
- None / <exact defect + viewport/state + screenshot pointer>

## Mandatory Weakest-Points Critique (>= 2 items even on approval)
1. <weakest area #1 + why acceptable or what to fix>
2. <weakest area #2 + why acceptable or what to fix>

## Verdict
- Decision: `ITERATE` | `APPROVE (<Variant or Hybrid>)` | `ESCALATE_TO_HUMAN`
```

## 3. Stage 3 — `Feasibility Mapping Ledger` (`🟢` / `🟡` / `🔴`)

```markdown
# Feasibility Mapping Ledger: <Surface Name>

| Prototype Region | Intended Behavior / Visual | Framework Mapping | Status | Notes / Expected Delta |
| :--- | :--- | :--- | :---: | :--- |
| Top command bar | Compact action row + 1 primary CTA | Standard toolbar + primary button | 🟢 | Direct 1:1 |
| Detail panel | Elevated frosted card | Standard surface panel + semantic tokens | 🟡 | Converges to native chrome; layout identical |
| Custom split-timeline | Interactive drag scrubber with inline mini-graph | No native widget | 🔴 | In `/go`: fallback to standard list + open `ui-gap` Issue |
```

## 4. Async `ui-gap` Issue Template (Non-Blocking `/go` Mode)

```markdown
## Summary
During automated UI refactoring of `<surface>` (parent Spec `#<N>`), the approved HTML prototype included a visual/widget capability beyond the current UI framework's standard widgets. Per non-blocking `/go` rules, implementation safely fell back to standard widgets (zero unauthorized custom styling) and logged this gap for your review.

## Side-by-Side Comparison
- **HTML Prototype (Ideal)**: <attached WebP>
- **Current Fallback (Shipped Standard Widgets)**: <attached WebP>

## Missing Framework Capability
- What the prototype does better: ...
- Why standard widgets cannot express it today: ...

## Suggested Next Actions (Close if fallback is good enough)
- [ ] **Option A (Recommended if reusable)**: Add/upgrade standard widget in upstream UI framework (`<framework-repo>`), then adopt here.
- [ ] **Option B (Local exception)**: Authorize scoped custom styling on this surface only.
- [ ] **Option C (No action)**: Close this Issue to keep the shipped standard-widget version.
```
{%- else -%}
# UI 重构核对清单与产物模板

供 `ui-refactor` 各阶段子代理直接复用的框架无关模板。每份产物必须精炼、实证、严格遵守跨阶段隔离红线。

## 1. 阶段 0 — `UI-Intent Spec` 模板（零旧布局污染）

> **落盘前硬检**：确认全文未出现旧侧栏/旧页签几何布局、旧视图源码文件路径或旧控件结构描述。

```markdown
# UI-Intent Spec：<功能面 / 业务域名称>

## 1. 用户目标与核心任务（JTBD）
- 高频主任务（80% 使用场景）：...
- 中频辅助任务（15% 使用场景）：...
- 低频/管理任务（5% 使用场景）：...

## 2. 核心任务流（按频率排序）
1. **<流程名>**：触发入口 → 必填输入 → 系统反馈 → 完成态（目标：≤ N 步）
2. ...

## 3. 信息架构与数据实体
- 核心实体：<字段清单，标明主信息 / 次信息 / 按需展开信息>
- 操作与视觉权重：<单屏至多 1 个 Primary 主操作；列出次操作与破坏性操作>

## 3.5 实体生命周期与行为审计表（对照 `ui-design` L0 `§9.1`–`§9.6`）
| 用户可操作实体 | 增 | 查 | 改 | 删 | 启停 | 撤销/取消 | 检出的行为缺陷（且无刻意禁删注释） |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| `<实体名>` | 是/否 | 是/否 | 是/否 | 是/否 | 是/否 | 是/否 | `无` 或 `Behavior Gap：<缺失项 → 本次一并补齐>` |

## 4. 4 态压力数据集
- **空态（Empty）**：<零数据场景 + 引导主操作>
- **常规态（Normal）**：<5–10 条长度不一的真实感数据>
- **超密/极限态（Dense / Overflow）**：<100+ 条目、80 字符超长路径/标题、中英混排、多并发状态>
- **加载与报错态（Loading / Error）**：<耗时进度/速率/ETA + 可重试错误态>

---
## [仅限 Implementer] 工程契约锚点清单（严禁传给 Prototyper）
- 必须保持等价可达的命令 / API 入口：`...`
- 必须保留的自动化 / 无障碍节点标识：`...`
- 多语言 / i18n 词条边界：`...`
- 必须守住的回归测试套件：`...`
```

## 2. 阶段 2 — `UX Critic` 评分卡与实操证据回执

```markdown
# UX 交互评审 — 第 <k>/<max> 轮

## 实操把玩证据（Playwright / 无头浏览器）
- 实测变体：A、B、C
- 视口与主题：常规桌面 + 窄窗（<920px）、浅色 + 深色
- 4 态压力数据全覆盖：空态 / 常规态 / 超密极限态 / 加载报错态
- 核心任务实测步数：流程 1 = X 步，流程 2 = Y 步
- 逆向与生命周期自检：新建 → 修改 → 启停 → 删除 → 取消/`Esc` 回滚 → 撤销 → 空值/重复值提交 = 通过/失败
- 溢出与导航裁切检核：根容器 `scrollWidth <= clientWidth` + 顶栏/导航子项边界与可见性断言（捕获 `overflow: hidden` 静默截断） = 通过/失败
- 附带截图：<本地路径或 user-attachments URL>

## 6 维量化量表（1–5 分；通过线：全维 ≥ 4 分且 0 个 S0/S1）
| 维度 | 方案 A | 方案 B | 方案 C | 评语 |
| :--- | :---: | :---: | :---: | :--- |
| 视觉层级 | /5 | /5 | /5 | |
| 密度与留白 | /5 | /5 | /5 | |
| 对齐与一致性 | /5 | /5 | /5 | |
| 视觉克制（低噪） | /5 | /5 | /5 | |
| 任务路径效率 | /5 | /5 | /5 | |
| 行为完整性与交互直觉（`§9.1`–`§9.6`） | /5 | /5 | /5 | |

## S0/S1 阻断缺陷（必须为 0 才能放行）
- 无 / <精确缺陷 + 触发视口/状态 + 截图指针>

## 强制挑刺配额（即便放行也必须列出 ≥ 2 项最弱点）
1. <最弱点 #1 + 为何可接受或下轮如何修>
2. <最弱点 #2 + 为何可接受或下轮如何修>

## 裁决结论
- 结论：`ITERATE` | `APPROVE（<胜出或融合方案>）` | `ESCALATE_TO_HUMAN`
```

## 3. 阶段 3 — 《控件映射与偏差账本》（`🟢` / `🟡` / `🔴`）

```markdown
# 控件映射与偏差账本：<功能面名称>

| 原型区域 | 预期交互 / 视觉意图 | 目标框架标准件映射 | 状态 | 说明 / 预期视觉差异 |
| :--- | :--- | :--- | :---: | :--- |
| 顶部操作栏 | 紧凑动作条 + 1 个主 CTA | 标准工具栏 + 主按钮 | 🟢 | 1:1 原生直落 |
| 详情面板 | 柔光浮层卡片 | 标准表面面板 + 语义 Token | 🟡 | 皮肤收敛为框架原生材质，布局拓扑 100% 一致 |
| 自定义时间轴 | 带内嵌迷你图的可拖拽滑轨 | 框架暂无原生控件 | 🔴 | `/go` 模式降级用标准列表并开异步 `ui-gap` Issue |
```

## 4. 异步 `ui-gap` Issue 模板（`/go` 非阻塞模式）

```markdown
## 背景摘要
在 `<功能面>` 的全自动 UI 重构（父 Spec `#<N>`）中，定稿 HTML 原型包含了一项超出当前 UI 框架标准控件能力的视觉/交互设计。遵循 `/go` 非阻塞与零私自自定义红线，本次已安全降级为框架标准控件交付，并留存本单供你事后拍板。

## 并排视觉对比
- **HTML 理想原型**：<附 WebP 截图>
- **当前降级落地（标准控件）**：<附 WebP 截图>

## 缺失的框架能力
- 原型方案明显更好的点：...
- 现有标准控件无法直接表达的原因：...

## 后续处理选项（若觉得当前降级版够用，直接关单即可）
- [ ] **方案 A（可复用推荐）**：去上游 UI 框架仓库补齐标准控件或升级默认样式，再回来替换。
- [ ] **方案 B（局部特批）**：授权仅在本页面做有限度的自定义样式。
- [ ] **方案 C（无需优化）**：直接关闭本 Issue，保留当前标准控件实现。
```
{%- endif %}

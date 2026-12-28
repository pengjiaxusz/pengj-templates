---
name: code-review
description: >-
{%- if options["repo_lang"] == "en" %}
  Review the changes since a fixed point (commit, branch, tag, or merge-base) along two axes: Standards (does the code follow this repo's documented coding standards?) and Spec (does the code match what the originating issue/spec asked for?). Runs both reviews in parallel sub-agents and reports them side by side. Use when the user wants to review a branch, a PR, work-in-progress changes, or asks to "review since X".
{%- else %}
  沿双轴评审自某个固定基准点（commit、分支、tag 或 merge-base）以来的改动：规范轴（是否符合仓库文档化的编码规范）与需求轴（是否匹配源 issue/spec 的要求）。通过并行 sub-agent 分别执行两项评审并列汇报。当用户要求评审分支、PR、未提交/进行中改动或“评审自 X 以来的变更”时使用。
{%- endif %}
---

{% if options["repo_lang"] == "en" -%}
Two-axis review of the diff between `HEAD` and a fixed point the user supplies:

- **Standards**: does the code conform to this repo's documented coding standards?
- **Spec**: does the code faithfully implement the originating issue / spec?

Both axes run as **parallel sub-agents** so they don't pollute each other's context, then this skill aggregates their findings. Start every sub-agent with a fresh context window.

The issue tracker should have been provided to you. If not, tell the user to run `/setup-matt-pocock-skills`.

## Process

### 1. Pin the fixed point

Whatever the user said is the fixed point (a commit SHA, branch name, tag, `main`, `HEAD~5`, etc.). If they didn't specify one, ask for it.

Capture the diff command once: `git diff <fixed-point>...HEAD` (three-dot, so the comparison is against the merge-base). Also note the list of commits via `git log <fixed-point>..HEAD --oneline`.

Before going further, confirm the fixed point resolves (`git rev-parse <fixed-point>`) and the diff is non-empty. A bad ref or empty diff should fail here, not inside two parallel sub-agents.

### 2. Identify the spec source

Look for the originating spec, in this order:

1. Issue references in the commit messages (`#123`, `Closes #45`, GitLab `!67`, etc.), fetched via the workflow in the tracker doc.
2. A path the user passed as an argument.
3. A spec file under `docs/`, `specs/`, or `.scratch/` matching the branch name or feature.
4. If nothing is found, ask the user where the spec is. If they say there isn't one, the **Spec** sub-agent will skip and report "no spec available".

### 3. Identify the standards sources

Search the repo for every file that documents how code should be written. When `CODING_STANDARDS.md` or `CONTRIBUTING.md` exists, it must be on the list.

On top of whatever the repo documents, the Standards axis always carries the **smell baseline** below: a fixed set of Fowler code smells (_Refactoring_, ch.3) that applies even when a repo documents nothing. Two rules bind it:

- **The repo overrides.** A documented repo standard always wins; where it endorses something the baseline would flag, suppress the smell.
- **Always a judgement call.** Each smell is a labelled heuristic ("possible Feature Envy"), never a hard violation. Like any standard here, skip anything tooling already enforces.

Each smell reads *what it is* → *how to fix*; match it against the diff:

- **Mysterious Name**: a function, variable, or type whose name doesn't reveal what it does or holds. → rename it; if no honest name comes, the design's murky.
- **Duplicated Code**: the same logic shape appears in more than one hunk or file in the change. → extract the shared shape, call it from both.
- **Feature Envy**: a method that reaches into another object's data more than its own. → move the method onto the data it envies.
- **Data Clumps**: the same few fields or params keep travelling together (a type wanting to be born). → bundle them into one type, pass that.
- **Primitive Obsession**: a primitive or string standing in for a domain concept that deserves its own type. → give the concept its own small type.
- **Repeated Switches**: the same `switch`/`if`-cascade on the same type recurs across the change. → replace with polymorphism, or one map both sites share.
- **Shotgun Surgery**: one logical change forces scattered edits across many files in the diff. → gather what changes together into one module.
- **Divergent Change**: one file or module is edited for several unrelated reasons. → split so each module changes for one reason.
- **Speculative Generality**: abstraction, parameters, or hooks added for needs the spec doesn't have. → delete it; inline back until a real need shows.
- **Message Chains**: long `a.b().c().d()` navigation the caller shouldn't depend on. → hide the walk behind one method on the first object.
- **Middle Man**: a class or function that mostly just delegates onward. → cut it, call the real target direct.
- **Refused Bequest**: a subclass or implementer that ignores or overrides most of what it inherits. → drop the inheritance, use composition.
{%- if 'rust' in layers or 'rust-workspace' in layers %}

For Rust changes, also review against `clippy::all` / `clippy::pedantic` idioms, the official Rust API Guidelines, Microsoft Pragmatic Rust Guidelines, and Google Rust Style Guide (flagging needless `.clone()`, glob imports, unmotivated `unwrap`/`expect` in library code, `#[allow]` where `#[expect]` fits, or missing `// SAFETY:` comments — while respecting project-local conventions such as Chinese programming and skipping items already enforced by tooling).
{%- endif %}

- **Migration Ledger & Watermark Check (Hard Standard)**: Whenever the diff changes public APIs, introduces a new subsystem, or touches `[migration].watch_paths` in `.pengj-templates/gate.toml`, verify that a compliant `docs/migrations/YYYY-MM-DD-<slug>.md` entry is included (with valid `id`, `kind`, `crates`/`scope`, `adrs`, `summary`, `verification` frontmatter) or that an honest `[skip-migration: <concrete reason>]` exemption is justified. Whenever the diff bumps a dependency pointer tracked in `.pengj-templates/migrations.toml`, verify that `last_migrated_ref` was advanced alongside the required `dependency-migrate` adaptations; whenever `.pengj-templates/migrations.toml` adds new `applied_ids`, verify every corresponding `docs/migrations/<id>.md`'s `verification` behavioral path (not just compilation). Whenever `docs/migrations/*.md` includes public Rust function call examples, deterministically verify that argument order and count match the actual function signatures in the diff.
- **No-Compile Sandbox Static Symbol Verification (Hard Standard)**: When reviewing inside a no-compile sandbox (`PENGJ_CLOUD_SANDBOX=1` or without local `cargo check`), you MUST `rg`-verify (or `git grep` fallback) all newly added struct literal field names and all newly added method call receiver types against their real definitions in the codebase before signing off.
- **Scroll / Sticky Geometry Test Rule (Hard Standard)**: Tests covering scroll offsets, sticky headers, or geometric positioning MUST assert real screen-coordinate deltas before/after scroll and explicit container boundary relations—never tautological self-equality or parent-child containment alone.
- **Breaking-Refactor Cleanup Checklist**: Whenever a diff deletes public constants, config fields, or hooks, inspect adjacent `///` doc comments (preventing orphaned comments from attaching to the next item), `let _ =` dead fixture fields, and stale test names.
- **UI Governance & Unauthorized Custom-Styling Check (Hard Standard)**: Whenever the diff touches UI paths (e.g., `.github/visual-manifest.toml` `ui_paths` or view/widget files), verify adherence to the matched `ui-design` (and enabled framework design skill such as `unbound-ui-design`) rules, and flag any ad-hoc low-level custom styling or widget bypasses that lack an explicitly approved `🔴` entry in the Feasibility Mapping Ledger.
- **Hollow Implementation / Fake Wiring Check (`Critical`, Spec & UI Axis)**: Flag any new shell component or skeleton primitive that is only defined, only `pub use`-reexported (masking Rust `dead_code`), or only has config/width fields read without being mounted into the main render tree as **`Critical`**. For large UI PRs, spot-check substantive layout changes on core high-frequency pages with `git diff -w`.
- **Exemption Guard Hoisting**: For boolean predicates with mode/state exemptions (e.g., `!= InteractiveMenu`), verify the exemption guard sits in an outer `&&` so sibling `||` branches cannot short-circuit and bypass it.
- **Real-Time Audio Lock-Free Telemetry & Anti-Fake Redline (`Critical`, Spec & Standards Axis)**: Audio engine performance HUDs MUST consume real callback timing and zero-allocation active voice counts published by the audio callback thread under `assert_no_alloc` constraints via `TripleBuffer`—strictly prohibiting modulo fake timings or hardcoded placeholder values. Concurrent tear-free tests MUST synchronize reader and writer threads with `std::sync::Barrier` to eliminate fast-scheduling races on Windows.
- **Windows Atomic File Write & `sync_all()` Standard (Hard Standard)**: On Windows, when performing atomic temp-file writes and flushing to disk, the file handle MUST be opened with `OpenOptions::new().write(true)` before calling `sync_all()`, preventing permission or flush failures caused by read-only handles.

### 4. Spawn both sub-agents in parallel

Issue both sub-agent calls together, in the foreground, and aggregate the reports they return.

**Standards sub-agent prompt** should include:

- The full diff command and commit list.
- The list of standards-source files you found in step 3, **plus the smell baseline from step 3** pasted in full (the sub-agent has no other access to it).
- The brief: "Report, per file/hunk where relevant, (a) every place the diff violates a documented standard (including upstream `docs/migrations/` ledger and downstream `.pengj-templates/migrations.toml` watermark compliance): cite the standard (file + the rule); and (b) any baseline smell you spot: name it and quote the hunk. Distinguish hard violations from judgement calls: documented-standard breaches can be hard, but baseline smells are always judgement calls, and a documented repo standard overrides the baseline. Skip anything tooling enforces. Under 400 words."

**Spec sub-agent prompt** should include:

- The diff command and commit list.
- The path or fetched contents of the spec.
- The brief: "Report: (a) requirements the spec asked for that are missing or partial; (b) behaviour in the diff that wasn't asked for (scope creep); (c) requirements that look implemented but where the implementation looks wrong. Quote the spec line for each finding. Under 400 words."

If the spec is missing, skip the Spec sub-agent and note this in the final report.

### 5. Aggregate

Present the two reports under `## Standards` and `## Spec` headings, verbatim or lightly cleaned. Do **not** merge or rerank findings, because the two axes are deliberately separate (see _Why two axes_).

End with a one-line summary: total findings per axis, and the worst issue _within each axis_ (if any). Don't pick a single winner across axes: that's the reranking the separation exists to prevent.

## Why two axes

A change can pass one axis and fail the other:

- Code that follows every standard but implements the wrong thing → **Standards pass, Spec fail.**
- Code that does exactly what the issue asked but breaks the project's conventions → **Spec pass, Standards fail.**

Reporting them separately stops one axis from masking the other.

## Adversarial & blast-radius check (when risk is non-trivial)

When reviewing a risky diff or a change with callers outside the touched files:

- **Proof over speculation**: For any claimed bug or broken behavior, prefer a reproducible command, failing test, or concrete execution trace over speculative "could break" prose. Clearly label unproven concerns as unverified hypotheses rather than confirmed defects.
- **Beyond the diff (blast radius)**: Trace what grep alone can miss — wire/JSON schemas, config/manifest contracts, teardown ordering, or downstream callers — and state the single key invariant that makes the change safe (along with how far it was verified: line inspection vs. executed test).
{%- else -%}
沿双轴对 `HEAD` 与用户指定的固定基准点之间的 diff 进行评审：

- **规范（Standards）**：代码是否符合本仓库成文的编码规范？
- **需求（Spec）**：代码是否忠实实现了源 issue / spec 的要求？

两条轴各自作为**并行 sub-agent** 运行，避免互相污染上下文，随后由本技能汇总双方发现。每个 sub-agent 都必须从全新的上下文窗口启动。

issue tracker 的配置应当已经提供给你；如果没有，请提示用户先运行 `/setup-matt-pocock-skills`。

## 流程

### 1. 锚定基准点

用户指定的任意位置即为基准点（commit SHA、分支名、tag、`main`、`HEAD~5` 等）。如果用户未指定，向其询问。

确定一次 diff 命令：`git diff <fixed-point>...HEAD`（使用三点语法，从而基于 merge-base 对比）。同时通过 `git log <fixed-point>..HEAD --oneline` 获取提交列表。

继续之前，先确认基准点可解析（`git rev-parse <fixed-point>`）且 diff 非空。无效的引用或空 diff 应当在这一步直接失败，不要拖到两个并行 sub-agent 里才报错。

### 2. 定位 Spec 来源

按以下顺序寻找源 spec：

1. 提交信息中的 issue 引用（`#123`、`Closes #45`、GitLab `!67` 等），按 tracker 文档中的流程拉取。
2. 用户作为参数传入的路径。
3. `docs/`、`specs/` 或 `.scratch/` 下与分支名或特性名匹配的 spec 文件。
4. 如果都找不到，询问用户 spec 在哪里。如果用户表示没有 spec，**Spec** sub-agent 将跳过并汇报“无可用 spec”。

### 3. 定位规范来源

在仓库中搜索所有记录了代码编写规范的文件。只要存在 `CODING_STANDARDS.md` 或 `CONTRIBUTING.md`，它们必须列入清单。

除了仓库成文规范之外，规范轴还始终携带下方的**代码异味基线（smell baseline）**：一组固定的 Fowler 代码异味（《重构》第 3 章），即使仓库没有任何成文规范也同样适用。它受两条规则约束：

- **仓库规范优先。** 仓库成文规范永远胜出；只要仓库规范明确认可某项基线会标记的做法，就压制该异味告警。
- **始终属于判断性提示。** 每条异味都是带标签的启发式提示（如“疑似依恋情结 / Feature Envy”），绝不是硬性违规。与这里的任何规范一样，工具链已经自动强制检查的内容直接跳过。

每条异味按 *它是什么* → *如何修复* 阅读，并与 diff 对照：

- **神秘命名（Mysterious Name）**：函数、变量或类型的名字无法揭示它做什么或装什么。→ 重命名；如果起不出一个诚实的名字，说明设计本身浑浊。
- **重复代码（Duplicated Code）**：同一套逻辑形态在本次改动的多个 hunk 或多个文件中重复出现。→ 提取共享形态，从两处分别调用。
- **依恋情结（Feature Envy）**：一个方法访问另一个对象的数据比访问自己的数据还要频繁。→ 把该方法搬到它所依恋的数据所在之处。
- **数据泥团（Data Clumps）**：相同的几个字段或参数总是结伴出现（一个呼之欲出的类型）。→ 把它们打包成一个类型，传递该类型。
- **基本类型偏执（Primitive Obsession）**：本该拥有自己独立类型的领域概念却一直用原始类型或字符串凑合。→ 为该概念建一个专属的小类型。
- **重复的 switch（Repeated Switches）**：针对同一类型的相同 `switch`/`if` 级联分支在改动中反复出现。→ 改用多态，或抽成两处共享的一张映射表。
- **霰弹式修改（Shotgun Surgery）**：一个逻辑变更迫使你在 diff 里分散修改大量文件。→ 把总是一起变化的内容收拢到同一个模块。
- **发散式变化（Divergent Change）**：同一个文件或模块因为好几个互不相关的原因被同时修改。→ 拆分模块，使每个模块只因单一原因而变。
- **夸夸其谈通用性（Speculative Generality）**：为了 spec 根本没提的需求而预先添加的抽象、参数或钩子。→ 删掉并内联回去，直到真实需求出现再说。
- **过长的消息链（Message Chains）**：调用方不该依赖的冗长 `a.b().c().d()` 链式导航。→ 把这串遍历隐藏到第一个对象的一个方法背后。
- **中间人（Middle Man）**：一个类或函数绝大部分代码只是把调用原封不动转发给别人。→ 砍掉它，直接调用真正目标。
- **被拒绝的遗赠（Refused Bequest）**：子类或实现方忽略或覆写了所继承内容的大部分。→ 放弃继承，改用组合。
{%- if 'rust' in layers or 'rust-workspace' in layers %}

针对 Rust 改动，同步对照 `clippy::all` / `clippy::pedantic` 惯用法、官方 Rust API Guidelines、Microsoft Pragmatic Rust Guidelines 与 Google Rust Style Guide 评审（重点留意多余 `.clone()`、glob import、库代码无理由 `unwrap`/`expect`、可用 `#[expect]` 替代的 `#[allow]` 及缺失 `// SAFETY:` 注释；与项目本地约定如中文编程冲突时以项目为准，且跳过工具链已自动拦截的项）。
{%- endif %}

- **迁移账本与水位线核对（硬规范）**：凡改动触及公开 API、引入新子系统或命中 `.pengj-templates/gate.toml` 中 `[migration].watch_paths`，必须核查是否同步提交了合规的 `docs/migrations/YYYY-MM-DD-<slug>.md` 迁移条目（含完整 `id`/`kind`/`crates`/`adrs`/`summary`/`verification` Frontmatter），或是否存在真实合理的 `[skip-migration: <具体理由>]` 豁免；凡改动推进了 `.pengj-templates/migrations.toml` 中已登记的依赖指针，必须核查对应 `last_migrated_ref` 已推进且完成了 `dependency-migrate` 适配；凡 `.pengj-templates/migrations.toml` 新增 `applied_ids`，必须逐一核验对应 `docs/migrations/<id>.md` 中 `verification` 所规定的行为路径（而非仅确认编译通过）。凡 `docs/migrations/*.md` 包含公开 Rust 函数调用示例，必须确定性核对示例中的参数顺序与参数数量与本次 diff 中的真实函数签名完全一致。
- **免编译沙盒静态符号核验（硬规范）**：在免编译沙盒（`PENGJ_CLOUD_SANDBOX=1` 或无法本地运行 `cargo check` 的环境）下评审时，签字放行前必须用 `rg`（未安装时回退 `git grep`）逐一核对本次新增的全部结构体字面量字段名，以及新增方法调用的接收者类型与仓库中的真实定义一致。
- **滚动/吸顶几何测试硬规范**：覆盖滚动偏移、吸顶表头或几何定位的测试，必须断言滚动前后的真实屏幕坐标差值（delta）与明确的容器边界关系，严禁仅写同义自等或单纯父子包含断言。
- **破坏性重构清理核对清单**：每当 diff 删除公开常量、配置字段或钩子时，必须同步检查紧邻的 `///` 文档注释（避免孤立注释错误附着到下一项）、`let _ =` 废弃测试夹具字段以及过时的测试命名。
- **UI 规范与禁止私自自定义样式核查（硬规范）**：凡 diff 触及 UI 路径（如 `.github/visual-manifest.toml` 的 `ui_paths` 或视图/控件源码），必须对照命中的 `ui-design`（及已启用的框架设计技能如 `unbound-ui-design`）逐项核验，并直接拦截任何未在《控件映射与偏差账本》中获得明确 `🔴` 人工授权却绕过标准控件手绘野生样式的改动。
- **空心实现 / 假接线核查（`Critical`，Spec 与 UI 轴）**：凡新增壳层组件或骨架原语仅定义、仅做 `pub use` 重导出（掩盖 Rust `dead_code`），或仅读取配置/宽度字段而未真正挂载进主渲染树，一律标 **`Critical`**。大 PR 按 `git diff -w` 抽检核心高频页的实质布局改动。
- **豁免条件置顶**：对于包含模式或状态豁免的布尔谓词（如 `!= InteractiveMenu`），必须核查豁免守卫位于外层 `&&` 中，防止同级 `||` 分支短路绕过豁免。
- **音频实时线程锁自由遥测与防伪造红线（`Critical`，Spec 与规范轴）**：音频引擎性能 HUD 必须消费由音频回调线程在 `assert_no_alloc` 约束下经 `TripleBuffer` 发布的真实回调耗时与零分配活跃声部数，严禁使用取模伪耗时或硬编码占位值；并发无撕裂测试应使用 `std::sync::Barrier` 同步读写线程，以消除 Windows 极速调度竞态。
- **Windows 原子写文件与 `sync_all()` 规范（硬规范）**：在 Windows 平台执行临时文件原子落盘并刷盘时，必须以 `OpenOptions::new().write(true)` 打开句柄后再调用 `sync_all()`，避免只读句柄导致权限或刷盘失败。

### 4. 并行拉起两个 sub-agent

在前台同时发起两个 sub-agent 调用，并汇总它们返回的报告。

**Standards sub-agent 提示词**应包含：

- 完整的 diff 命令与提交列表。
- 第 3 步找到的规范源文件列表，**加上完整粘贴的第 3 步异味基线**（sub-agent 没有其他途径看到它）。
- 任务简报：“按文件/hunk（在相关处）汇报：(a) diff 违反仓库成文规范的每一处（含上游 `docs/migrations/` 迁移账本与下游 `.pengj-templates/migrations.toml` 水位线合规性）：引用具体规范（文件 + 规则）；(b) 你发现的任何基线异味：点出异味名称并引用对应 hunk。明确区分硬性违规与判断性建议：成文规范违例可以是硬性问题，但基线异味永远只是判断性建议，且仓库成文规范优先于基线。跳过工具链已自动强制检查的内容。控制在 400 词以内。”

**Spec sub-agent 提示词**应包含：

- diff 命令与提交列表。
- spec 的路径或已拉取的完整内容。
- 任务简报：“汇报：(a) spec 要求但缺失或只实现了一部分的需求；(b) diff 中出现但 spec 未曾要求的行为（范围蔓延）；(c) 看起来已实现但实现方式疑似有误的需求。每条发现请引用对应的 spec 原文。控制在 400 词以内。”

如果缺失 spec，跳过 Spec sub-agent 并在最终报告中注明。

### 5. 汇总报告

在 `## Standards` 和 `## Spec` 两个标题下原样（或轻度整理后）呈现两份报告。**不要**合并或跨轴重排发现，因为双轴刻意保持分离（见*为什么分两条轴*）。

结尾用一句话总结：每条轴的发现总数，以及*各轴内部*最严重的问题（如有）。不要跨轴选出唯一“最大问题”：防止互相掩盖正是双轴分离存在的意义。

## 为什么分两条轴

一次改动完全可能一条轴通过而另一条轴失败：

- 代码严丝合缝遵守了所有规范，但实现错了需求 → **Standards 通过，Spec 失败。**
- 代码精确完成了 issue 要求的事，但破坏了项目约定 → **Spec 通过，Standards 失败。**

分别汇报可以防止一条轴的结论掩盖另一条轴的问题。

## 对抗式实证与影响面核查（高风险改动适用）

当评审风险较高或涉及跨模块调用方的 diff 时，额外落实两条纪律：

- **实锤优先于猜测**：凡是指控代码存在 bug 或行为破坏，优先给出可复现的命令、失败测试或明确执行链路；尚未运行验证的担忧必须显式标注为“未验证猜测”，不要混同于确认缺陷。
- **diff 之外的影响面（Blast radius）**：追查单纯 grep 容易漏掉的耦合点（如序列化/配置契约、清理时序、跨仓或下游调用方），并明确写出“这次改动之所以安全所依赖的那一条核心不变量”及其验证深度（仅看代码行 vs. 已跑测试实证）。
{%- endif %}

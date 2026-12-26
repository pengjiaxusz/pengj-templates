<!-- PENGJ_TEMPLATE_START -->
{% if options["repo_lang"] == "en" %}
# {{ project_name }} Coding Standards

{%- if 'bque' in layers or (options["skills"] is defined and 'bque' in options["skills"]) %}
- **Build & test**: Run `just check` / `just test`; use `cargo nextest run` for targeted tests (prefer over `cargo test`, except `--doc`).
{%- endif %}
{%- if 'rust' in layers or 'rust-workspace' in layers %}
- **Rust style & lints**: Write idiomatic Rust targeting zero `clippy::all` (`-D warnings`) and `clippy::pedantic` awareness, following the official Rust API Guidelines, Microsoft Pragmatic Rust Guidelines, and Google Rust Style Guide (no glob imports, avoid `unwrap`/`expect` in library code, prefer `#[expect]` over `#[allow]`); project-local conventions (including Chinese programming and rules outside this block) always take precedence.
- **Rust test layout**: Prefer targeted tests during iteration (`cargo nextest run --no-tests=fail -p <crate> -E 'test(<module>)'`). In crates with `tests/integration/main.rs` or sharded `tests/integration_*/main.rs`, register new integration tests inside an existing shard (`mod foo;`) instead of creating standalone `tests/*.rs` binaries.
{%- endif %}
{%- if 'rust-workspace' in layers %}
- **Dependency feature unification (`cargo-hakari`)**: Whenever `.config/hakari.toml` exists and you change `Cargo.toml` dependencies, workspace members, or a submodule affecting `Cargo.lock`, run `just hakari` (`cargo hakari generate && cargo hakari manage-deps -y`) before committing; pure `.rs` edits do not require it.
{%- endif %}
- **Root-cause & Pit-of-Success first (underlying over callsite)**: Whenever fixing any bug, refactoring UI, or resolving silent failures (e.g., no audio, unresponsive buttons, framework-default leaks), always diagnose and fix the underlying framework, engine, or shared module first. Even when the immediate trigger is caller misuse, treat "easy to misuse or silently fail" as an underlying design flaw—harden the underlying type/API contracts, fail-safe invariants, or explicit error surfacing so wrong usage cannot easily recur, rather than merely patching the business callsite.
- **Explicit over implicit (no silent defaults)**: Prefer explicit declarations, required parameters, and unambiguous state transitions across configs, API contracts, and function signatures over implicit defaults, hidden conventions, or silent fallbacks; surface missing required inputs or invalid states immediately via type constraints or fail-fast errors rather than guessing or silently recovering.
{%- if 'subrepo' in layers %}
- **Dependency migration ledger**: Whenever `.pengj-templates/migrations.toml` exists and any registered upstream has `current_ref != last_migrated_ref`, invoke `dependency-migrate` to consume pending `docs/migrations/*.md` entries in `(old_ref, new_ref]`, adapt host code, and advance the watermark; never bump upstream dependencies inside unrelated feature or bugfix PRs.
{%- endif %}
{%- if options["commit_and_push"] %}
- **Commit before reply**: Stage only your own paths and commit & push them before replying (conventional commit: `type(scope): subject`). When the worktree carries someone else's uncommitted edits, commit your part without pushing or touching those files; for multi-repo changes, commit children before the parent pointer.
{%- endif %}
- **Project skills**: Repository engineering and workflow skills live in `.agents/skills/`; read the matching `SKILL.md` before executing specialized tasks.
- **Repository primary language**: Keep documentation, commit subjects, and GitHub Actions workflows consistently in English.
- **UI copy redline**: Never expose internal dev info (ADR/Issue/PR IDs, internal file paths, database/engine names, or engineering jargon) in user-facing UI copy; keep debug details in logs or dev tools.
- **No code comments**: Do not write explanatory comments in source code (including `//`, `/* */` implementation comments and `///`, `//!` doc comments); rely on clear naming, type constraints, and clean decomposition instead. Only `// SAFETY:` invariants for `unsafe` blocks and tool/gate-required markers (e.g., `lang-ok` / `lang-allow`, template managed-block markers) are permitted.
{%- if 'gate' in layers %}
{%- if not options["chinese_programming"] %}
- **Code-language guard**: English code and strings only (no foreign script); exceptions use `lang-ok` / `lang-allow`, audit with {% if 'just' in layers %}`just gate-check`{% else %}`pengj-templates-cli gate check`{% endif %}.
{%- else %}
- **Code-language guard**: Chinese programming mode; see conventions below.
{%- endif %}
{%- endif %}
{%- if options["chinese_programming"] %}

### Chinese programming conventions

- Prefer Chinese file/variable names; keep short common English terms. Types use "English anchor + Chinese role" (`HttpRequest快照`).
- No literal jargon translation (plane→通路, edge→依赖, node→条目); keep spec proper nouns (Win32, Vulkan) in English.
{%- endif %}
{%- if ('rust' in layers or 'rust-workspace' in layers) and options["chinese_programming"] %}

### Rust Chinese-programming specifics

- Keep entry files (`main.rs`/`lib.rs`/`mod.rs`) ASCII; map Chinese-named files via `#[path]`.
- Chinese identifiers need no snake_case; pure-ASCII ones follow Rust conventions. Prefer derive macros (e.g. `derive_more`).
{%- endif %}
{%- else %}
# {{ project_name }} 编码规范

{%- if 'bque' in layers or (options["skills"] is defined and 'bque' in options["skills"]) %}
- **构建与测试**：统一走 `just check` / `just test`；定向测试优先用 `cargo nextest run`（除 `--doc` 外尽量不用 `cargo test`）。
{%- endif %}
{%- if 'rust' in layers or 'rust-workspace' in layers %}
- **Rust 风格与静态检查**：编写地道 Rust，默认满足 `clippy::all`（`-D warnings` 零告警）并保持 `clippy::pedantic` 意识，遵循官方 Rust API Guidelines、Microsoft Pragmatic Rust Guidelines 与 Google Rust Style Guide（禁用 glob import、库代码避免 `unwrap`/`expect`、优先 `#[expect]` 替代 `#[allow]`）；与项目自身约定（含中文编程及本块外规则）冲突时以项目约定为准。
- **Rust 测试布局**：迭代期优先跑定向测试（`cargo nextest run --no-tests=fail -p <crate> -E 'test(<module>)'`）。已有 `tests/integration/main.rs` 或分片 `tests/integration_*/main.rs` 的 crate 新增集成测试时，一律并入既有分片（`mod foo;`），禁止在 `tests/` 根目录新增散落 `.rs` 测试二进制。
{%- endif %}
{%- if 'rust-workspace' in layers %}
- **第三方依赖特性统一（`cargo-hakari`）**：若仓库存在 `.config/hakari.toml`，仅在修改 `Cargo.toml` 依赖、增删工作区成员或升级子模块导致 `Cargo.lock` 变动时，提交前运行 `just hakari`（`cargo hakari generate && cargo hakari manage-deps -y`）；纯 `.rs` 源码改动无需运行。
{%- endif %}
- **底层根因与防呆设计优先（Pit of Success）**：修复任意缺陷、重构 UI 或排查静默失效（如无声音、点击无响应、框架默认行为泄漏）时，一律优先排查并根治底层框架、引擎或公共模块；即便直接诱因属于“上层调用方用错了”，也将其视为底层设计缺陷——同步加固底层类型/API 契约、防呆不变量或显式报错，使错误用法难以再写出且同类问题不再复发，严禁只在业务调用层打补丁了事。
- **显式优于隐式（拒绝隐式默认值）**：配置、API 契约、状态流转与函数参数一律优先显式声明与必填传参，拒绝模糊的隐式默认值、隐式约定与静默 fallback；缺失必需信息或输入非法时，直接通过类型约束或 Fail-Fast 显式报错，绝不靠猜测或隐式默认值悄悄兜底。
{%- if 'subrepo' in layers %}
- **依赖迁移账本**：只要仓库存在 `.pengj-templates/migrations.toml` 且任一已登记上游满足 `current_ref != last_migrated_ref`，按 `dependency-migrate` 消化 `(old_ref, new_ref]` 区间内的全部 `docs/migrations/*.md` 账本条目并推进水位线；无关功能或修 bug PR 中严禁擅自 bump 上游依赖。
{%- endif %}
{%- if options["commit_and_push"] %}
- **回复前提交**：验证通过后只提交自己改的路径，按所在仓库提交流程 commit & push 再回复（约定式提交：`type(scope): 中文摘要`）；工作区还有别人未提交的改动时只提交不推送也不触碰那些文件；跨仓改动逐仓分别提交，先子仓后父仓指针。
{%- endif %}
- **项目技能索引**：本仓专属工程与工作流技能位于 `.agents/skills/`，命中对应任务时先阅读对应 `SKILL.md`。
- **仓库主语言**：文档文案、提交主题与 GitHub Actions 工作流统一保持中文。
- **UI 文案防泄露红线**：禁止面向用户的 UI 文案泄露开发态内部信息（ADR/Issue/PR 编号、内部文件路径、数据库/引擎名与架构工程黑话），调试细节仅限日志或开发者工具。
- **禁止代码注释**：禁止在源码中编写任何解释性注释（含 `//`、`/* */` 实现注释及 `///`、`//!` 文档注释），优先通过清晰命名、类型约束与函数拆分让代码自解释；仅允许保留 `// SAFETY:`（`unsafe` 不变量说明）及工具/门禁必需标记（如 `lang-ok` / `lang-allow`、模板托管块标记）。
{%- if 'gate' in layers %}
{%- if not options["chinese_programming"] %}
- **代码语言守卫**：代码与字符串一律英文；例外标 `lang-ok` / `lang-allow`，自检跑 {% if 'just' in layers %}`just gate-check`{% else %}`pengj-templates-cli gate check`{% endif %}。
{%- else %}
- **代码语言守卫**：中文编程模式，见下方约定；自检跑 {% if 'just' in layers %}`just gate-check`{% else %}`pengj-templates-cli gate check`{% endif %}。
{%- endif %}
{%- endif %}
{%- if options["chinese_programming"] %}

### 中文编程规范

- 文件名/变量名优先中文，简短通用英文保留；类型用「英文锚点 + 中文角色」（如 `HttpRequest快照`）。
- 禁止英文黑话直译：plane→通路、edge→依赖、node→条目；规范专名（Win32/Vulkan 等）保留英文。
{%- endif %}
{%- if ('rust' in layers or 'rust-workspace' in layers) and options["chinese_programming"] %}

### Rust 中文编程特定规范

- 入口文件（`main.rs`/`lib.rs`/`mod.rs`）保持 ASCII；中文源文件用 `#[path]` 映射模块。
- 含中文标识符不强制蛇形，纯英文标识符仍遵循 Rust 惯例；优先用派生宏（如 `derive_more`）减少样板。
{%- endif %}
{%- endif %}
<!-- PENGJ_TEMPLATE_END -->

{% if options["repo_lang"] == "en" %}
<!-- Project-specific rules go below (outside the block; preserved on update). -->
{% else %}
<!-- 项目专属规范写在下方（块外，模板更新时保留）。 -->
{% endif %}

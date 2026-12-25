<!-- PENGJ_TEMPLATE_START -->
{% if options["repo_lang"] == "en" %}
# {{ project_name }} Coding Standards

- **Cloud sandbox preflight**: In a cloud sandbox (non-CI VM without `PENGJ_CLOUD_SANDBOX=1` or `~/.config/pengj-cloud-env.sh`), **forbid** editing code, running checks/builds, or opening PRs before running your skill's remote entrypoint bootstrap script. Immediately after entering this repo, run `repo-skills .` to scan `.agents/skills/`; whenever the user invokes `/<name>` or matches an `[AUTO]` skill, read its full `SKILL.md` before acting.
{%- if 'bque' in layers or (options["skills"] is defined and 'bque' in options["skills"]) %}
- **Build and test**: Run `just check` / `just test`; use `cargo nextest run` for targeted tests (never `cargo test`, except `--doc`). In cloud sandboxes or no-build environments, route all builds, checks, and tests remotely per the `verify-routing` skill instead of running them locally.
{%- endif %}
{%- if 'rust' in layers or 'rust-workspace' in layers %}
- **Rust style & lints**: Write idiomatic Rust targeting zero `clippy::all` (`-D warnings`) and `clippy::pedantic` awareness, following the official Rust API Guidelines, Microsoft Pragmatic Rust Guidelines, and Google Rust Style Guide (no glob imports, avoid `unwrap`/`expect` in library code, prefer `#[expect]` over `#[allow]`); project-local conventions (including Chinese programming and rules outside this block) always take precedence.
- **Three-beat verification, warm runners & test layout**: Follow the three-beat cadence — inner loop (5-15s): `cargo nextest run --no-tests=fail --profile fast -p <crate> -E 'test(<module>)'`; pre-merge PR fast gate (30-90s): `just test-affected-closure` (or `just test-pr` / `just test-affected`) + `just clippy-affected` + `just fmt-diff-check` + `just gate-check`; full regression runs asynchronously via 30-min `scheduled-full-sweep.yml` (avoid full-workspace tests on small PRs). On cloud warm runners (`devbox`), acquire 1 runner, iterate with single-roundtrip `devbox sync-exec`, hold the lease across the entire `Verify <-> Fix` loop, and `devbox release` only at handoff/completion. In crates with `tests/integration/main.rs` or sharded `tests/integration_*/main.rs`, register new integration tests inside an existing shard (`mod foo;`) instead of creating standalone `tests/*.rs` binaries.
{%- endif %}
{%- if 'rust-workspace' in layers %}
- **Dependency feature unification (`cargo-hakari`)**: Whenever `.config/hakari.toml` exists and you add/change `Cargo.toml` dependencies, workspace members, or bump a submodule that changes `Cargo.lock`, run `just hakari` (`cargo hakari generate && cargo hakari manage-deps -y`) before committing; pure `.rs` edits do not require it.
{%- endif %}
- **No human polling / autonomous async chaining**: Never ask the user to remind you when CI, remote builds, preheat runs, or subagents finish (e.g., never say "let me know when it finishes"). Wait/poll autonomously with ETag-aware tooling (e.g., `ci-ctl.py`) and chain directly into the next step; if a turn boundary is hit, use continuation/subagent-waiting mechanisms—never classify async waits as `【needs-user】`.
- **Default `go` & autonomous repo inference**: For engineering, debugging, or optimization prompts with no explicit `/<skill>`, default to reading and executing `.agents/skills/go/SKILL.md` (explicit `/<other>` overrides; pure read-only lookups stay lightweight). When the user omits a repository name, infer the target repo from UI screenshots, domain cues, and repo registry metadata before asking.
- **Root-cause & Pit-of-Success first (underlying over callsite)**: Whenever fixing any bug, refactoring UI, or resolving silent failures (e.g., no audio, unresponsive buttons, framework-default leaks), always diagnose and fix the underlying framework, engine, or shared module first. Even when the immediate trigger is caller misuse, treat "easy to misuse or silently fail" as an underlying design flaw—harden the underlying defaults, type/API contracts, or explicit error surfacing so wrong usage cannot easily recur, rather than merely patching the business callsite.
- **Silent dependency migration upgrade**: Whenever `.pengj-templates/migrations.toml` exists and any registered upstream has `current_ref != last_migrated_ref`, automatically invoke `dependency-migrate` without waiting for human reminders to consume all pending `docs/migrations/*.md` ledger entries in `(old_ref, new_ref]`, adapt host code, and advance `.pengj-templates/migrations.toml`; conversely, **strictly forbid** fetching remote upstream versions or bumping dependencies autonomously inside unrelated feature or bugfix PRs.
{%- if options["commit_and_push"] %}
- **Commit before reply**: Stage only your own paths and commit & push them before replying, following each repository's own commit workflow; never ask whether to commit. When the worktree still carries someone else's uncommitted edits, commit your part but do not push and do not touch those files. For multi-repo changes (submodules, downstream template syncs) commit every repository separately, children before the parent pointer (conventional commit: `type(scope): subject`).
{%- endif %}
- **Repository primary language & CI gate**: Configured via `repo_lang` (`zh` | `en`) in `.pengj-templates/manifest.json` and `.pengj-templates/gate.toml`, unifying documentation, commit subjects, and GitHub Actions workflow language (`pengj-templates-cli gate check-ci-lang`).
- **UI copy leak redline**: Never expose internal dev info (ADR/Issue/PR IDs, internal file paths, database/engine names, or engineering jargon) in user-facing UI copy; keep debug details in logs/dev tools (`pengj-templates-cli gate check-ui-copy`).
- **Code comments**: Comments must be in English.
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

- **云端沙盒前置门禁**：在云端沙盒（非 CI 虚拟机且未检测到 `PENGJ_CLOUD_SANDBOX=1` 或 `~/.config/pengj-cloud-env.sh`）中，**严禁**直接改码、跑构建/检查或提 PR——必须先回到技能远端入口完成 `bootstrap.sh` 初始化。进仓首步运行 `repo-skills .` 扫描 `.agents/skills/`；凡用户消息含 `/<name>` 指令或命中 `[AUTO]` 技能，必须先实读对应 `SKILL.md` 再动工。
{%- if 'bque' in layers or (options["skills"] is defined and 'bque' in options["skills"]) %}
- **构建与测试**：统一走 `just check` / `just test`；定向测试一律用 `cargo nextest run`（禁用 `cargo test`，`--doc` 除外）。在云端沙盒或免编译环境下，所有构建、检查与测试一律按 `verify-routing` 技能路由至远程执行，不在本地运行。
{%- endif %}
{%- if 'rust' in layers or 'rust-workspace' in layers %}
- **Rust 风格与静态检查**：编写地道 Rust，默认满足 `clippy::all`（`-D warnings` 零告警）并保持 `clippy::pedantic` 意识，遵循官方 Rust API Guidelines、Microsoft Pragmatic Rust Guidelines 与 Google Rust Style Guide（禁用 glob import、库代码避免 `unwrap`/`expect`、优先 `#[expect]` 替代 `#[allow]`）；与项目自身约定（含中文编程及本块外规则）冲突时以项目约定为准。
- **三拍验证、常驻热机与测试布局**：日常开发严格按三拍提速节奏——内循环（5–15 秒）跑 `cargo nextest run --no-tests=fail --profile fast -p <crate> -E 'test(<module>)'`；PR 合并前快测门禁（30–90 秒）优先跑 `just test-affected-closure`（或 `just test-pr` / `just test-affected`）+ `just clippy-affected` + `just fmt-diff-check` + `just gate-check`；全量回归交由每 30 分钟 `scheduled-full-sweep.yml` 异步兜底（避免小改动反复跑全量编测）。云端迭代通过 `devbox acquire` 租用 1 台热机并用 `devbox sync-exec` 单往返增量验证，`Verify ↔ Fix` 循环全程长持租约、收尾统一 `devbox release`。已有 `tests/integration/main.rs` 或分片 `tests/integration_*/main.rs` 的 crate 新增集成测试时，一律并入既有分片（`mod foo;`），禁止在 `tests/` 根目录新增散落 `.rs` 测试二进制。
{%- endif %}
{%- if 'rust-workspace' in layers %}
- **第三方依赖特性统一（`cargo-hakari`）**：若仓库存在 `.config/hakari.toml`，仅在修改 `Cargo.toml` 依赖、增删工作区成员或升级子模块导致 `Cargo.lock` 变动时，提交前运行 `just hakari`（`cargo hakari generate && cargo hakari manage-deps -y`）；纯 `.rs` 源码改动无需运行。
{%- endif %}
- **零“人肉定时器”红线（异步等待自主闭环）**：严禁让用户“等 CI / 远端任务 / 预热测试跑完再告诉我或提醒我”。凡由 Agent 触发或依赖的异步任务，必须自行等待（优先带 ETag 的 `ci-ctl.py` 轮询）并自动衔接下一步；若受单回合时长限制，使用 `【等待子任务：...】` / `【自动续跑：...】` 或脚本/CI 链式续接，**严禁**把异步等待标为 `【待人工】`。
- **默认 `go` 与免点名仓库定位**：用户发送开发、修复、重构或流程优化需求且未显式调用任何 `/<skill>` 时，默认读取并执行 `.agents/skills/go/SKILL.md`（用户显式指定 `/<other>` 时优先服从，纯只读查询保持轻量直答）。用户未点名仓库时，先结合界面截图、需求语义与仓库配置元数据自主推断目标仓库并直接推进，仅在证据确实无法消歧时才询问。
- **底层根因与防呆设计优先（Pit of Success）**：修复任意缺陷、重构 UI 或排查静默失效（如无声音、点击无响应、框架默认行为泄漏）时，一律优先排查并根治底层框架、引擎或公共模块；即便直接诱因属于“上层调用方用错了”，也将其视为底层设计缺陷——同步加固底层默认行为、类型/API 契约或显式报错，使错误用法难以再写出且同类问题不再复发，严禁只在业务调用层打补丁了事。
- **依赖迁移静默自动升级**：只要仓库存在 `.pengj-templates/migrations.toml` 且任一已登记上游满足 `current_ref != last_migrated_ref`，无需人工提醒或二次请示，静默运行 `dependency-migrate` 消化 `(old_ref, new_ref]` 区间内的全部 `docs/migrations/*.md` 账本条目、完成适配并推进 `.pengj-templates/migrations.toml` 水位线；同时，在普通无关功能或修 bug PR 中**严禁**擅自拉取远端新版本 bump 上游依赖。
{%- if options["commit_and_push"] %}
- **回复前提交**：验证通过后只提交自己改的路径，按所在仓库自己的提交流程 commit & push 再回复，不得征询是否提交；工作区还有别人未提交的改动时只提交不推送，也不去修那些文件；跨仓改动（submodule、模板下游）逐仓分别提交，先子仓后父仓指针（约定式提交：`type(scope): 中文摘要`）。
{%- endif %}
- **仓库主语言与 CI 语言门禁**：由 `.pengj-templates/manifest.json` 与 `.pengj-templates/gate.toml` 的 `repo_lang`（`zh` | `en`）统一驱动文档文案、提交主题与 GitHub Actions 工作流语言（`pengj-templates-cli gate check-ci-lang`）。
- **UI 文案防泄露红线**：禁止面向用户的 UI 文案泄露开发态内部信息（ADR/Issue/PR 编号、内部文件路径、数据库/引擎名与架构工程黑话），调试细节仅限日志或开发者工具（`pengj-templates-cli gate check-ui-copy`）。
- **代码注释**：注释强制中文，专有名词保留英文。
{%- if 'gate' in layers %}
{%- if not options["chinese_programming"] %}
- **代码语言守卫**：代码与字符串一律英文（中文仅限注释）；例外标 `lang-ok` / `lang-allow`，自检跑 {% if 'just' in layers %}`just gate-check`{% else %}`pengj-templates-cli gate check`{% endif %}。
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

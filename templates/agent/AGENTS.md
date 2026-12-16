<!-- PENGJ_TEMPLATE_START -->
{% if options["skill_lang"] == "en" %}
# {{ project_name }} Coding Standards

{%- if 'bque' in layers or (options["skills"] is defined and 'bque' in options["skills"]) %}
- **Build and test**: Run `just check` / `just test`; use `cargo nextest run` for targeted tests (never `cargo test`, except `--doc`). In a Cloud Sandbox / No-Build Environment (`PENGJ_CLOUD_SANDBOX=1` or non-CI VM with `<= 2` CPU cores, total RAM `<= 4 GiB`, or avail `< 3 GiB`), **strictly forbid ALL local builds, tests, AND checks** (including `cargo check`/`clippy`/`test`/`fmt` and `just`) — route all checks and tests remotely via the Warm DevBox Pool (`devbox --run-id <RUN_ID> sync-exec --workdir . "<cmd>"`) or configured remote CI (see `verify-routing` skill).
{%- endif %}
{%- if 'rust' in layers or 'rust-workspace' in layers %}
- **Rust style & lints**: Write idiomatic Rust targeting zero `clippy::all` (`-D warnings`) and `clippy::pedantic` awareness, following the official Rust API Guidelines, Microsoft Pragmatic Rust Guidelines, and Google Rust Style Guide (no glob imports, avoid `unwrap`/`expect` in library code, prefer `#[expect]` over `#[allow]`); project-local conventions (including Chinese programming and rules outside this block) always take precedence.
- **Incremental checks & test layout**: Prefer `just clippy-affected` (or `cargo clippy --no-deps -p <crate>`) and `cargo nextest run -p <crate>` for iterative changes. In crates with `tests/integration/main.rs` or sharded `tests/integration_*/main.rs`, register new integration tests inside an existing shard (`mod foo;`) instead of creating standalone `tests/*.rs` binaries.
{%- endif %}
{%- if 'rust-workspace' in layers %}
- **Dependency feature unification (`cargo-hakari`)**: Whenever `.config/hakari.toml` exists and you add/change `Cargo.toml` dependencies, workspace members, or bump a submodule that changes `Cargo.lock`, run `just hakari` (`cargo hakari generate && cargo hakari manage-deps -y`) before committing; pure `.rs` edits do not require it.
{%- endif %}
- **Silent dependency migration upgrade**: Whenever `.pengj-templates/migrations.toml` exists and any registered upstream has `current_ref != last_migrated_ref`, automatically invoke `dependency-migrate` without waiting for human reminders to consume all pending `docs/migrations/*.md` ledger entries in `(old_ref, new_ref]`, adapt host code, and advance `.pengj-templates/migrations.toml`; conversely, **strictly forbid** fetching remote upstream versions or bumping dependencies autonomously inside unrelated feature or bugfix PRs.
{%- if options["commit_and_push"] %}
- **Commit before reply**: Stage only your own paths and commit & push them before replying, following each repository's own commit workflow; never ask whether to commit. When the worktree still carries someone else's uncommitted edits, commit your part but do not push and do not touch those files. For multi-repo changes (submodules, downstream template syncs) commit every repository separately, children before the parent pointer (conventional commit: `type(scope): subject`).
{%- endif %}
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

{%- if 'bque' in layers or (options["skills"] is defined and 'bque' in options["skills"]) %}
- **构建与测试**：统一走 `just check` / `just test`；定向测试一律用 `cargo nextest run`（禁用 `cargo test`，`--doc` 除外）。在**免编译环境**（非 CI 虚拟机且总内存 `<= 4 GiB` 或可用 `< 3 GiB`）下**严禁**本地运行 `cargo check`/`clippy`/`test`，仅本地跑秒级非编译门禁，若已提供高性能 PC Dagu 节点则默认全走 Dagu（Windows + 同机 WSL2 Linux）直替慢速云端 CI（仅硬分支保护要求 `ci/*` 时临合并前触发一次云端 CI），未提供 Dagu 时回落云端 CI（公开库走自身 CI，私有库走同组织 `ci-worker`，详见 `verify-routing` 与 `dagu` 技能）。
{%- endif %}
{%- if 'rust' in layers or 'rust-workspace' in layers %}
- **Rust 风格与静态检查**：编写地道 Rust，默认满足 `clippy::all`（`-D warnings` 零告警）并保持 `clippy::pedantic` 意识，遵循官方 Rust API Guidelines、Microsoft Pragmatic Rust Guidelines 与 Google Rust Style Guide（禁用 glob import、库代码避免 `unwrap`/`expect`、优先 `#[expect]` 替代 `#[allow]`）；与项目自身约定（含中文编程及本块外规则）冲突时以项目约定为准。
- **增量检查与测试布局**：日常迭代优先运行 `just clippy-affected`（或 `cargo clippy --no-deps -p <crate>`）与 `cargo nextest run -p <crate>`；已有 `tests/integration/main.rs` 或分片 `tests/integration_*/main.rs` 的 crate 新增集成测试时，一律并入既有分片（`mod foo;`），禁止在 `tests/` 根目录新增散落 `.rs` 测试二进制。
{%- endif %}
{%- if 'rust-workspace' in layers %}
- **第三方依赖特性统一（`cargo-hakari`）**：若仓库存在 `.config/hakari.toml`，仅在修改 `Cargo.toml` 依赖、增删工作区成员或升级子模块导致 `Cargo.lock` 变动时，提交前运行 `just hakari`（`cargo hakari generate && cargo hakari manage-deps -y`）；纯 `.rs` 源码改动无需运行。
{%- endif %}
- **依赖迁移静默自动升级**：只要仓库存在 `.pengj-templates/migrations.toml` 且任一已登记上游满足 `current_ref != last_migrated_ref`，无需人工提醒或二次请示，静默运行 `dependency-migrate` 消化 `(old_ref, new_ref]` 区间内的全部 `docs/migrations/*.md` 账本条目、完成适配并推进 `.pengj-templates/migrations.toml` 水位线；同时，在普通无关功能或修 bug PR 中**严禁**擅自拉取远端新版本 bump 上游依赖。
{%- if options["commit_and_push"] %}
- **回复前提交**：验证通过后只提交自己改的路径，按所在仓库自己的提交流程 commit & push 再回复，不得征询是否提交；工作区还有别人未提交的改动时只提交不推送，也不去修那些文件；跨仓改动（submodule、模板下游）逐仓分别提交，先子仓后父仓指针（约定式提交：`type(scope): {% if options["commit_zh"] %}中文摘要{% else %}英文摘要{% endif %}`）。
{%- endif %}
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

{% if options["skill_lang"] == "en" %}
<!-- Project-specific rules go below (outside the block; preserved on update). -->
{% else %}
<!-- 项目专属规范写在下方（块外，模板更新时保留）。 -->
{% endif %}

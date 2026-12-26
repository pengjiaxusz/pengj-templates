# AGENTS.md — pengj-templates 编码规范

> 供 AI 编码助手在修改本仓库时遵循。本文件内容与工具能力相关部分可能过时，以代码为准。
> 提交规范以 `.agents/skills/git-workflow` 与 `.pengj-templates/gate.toml` 为准。

## 项目概览

分层模板生成与同步更新工具：按「层（layer）」组织仓库模板，支持新项目生成与存量项目一键同步。

- **引擎**（Rust）：`crates/core` — 层发现、依赖排序、合并渲染、生成/更新、`.pengj-templates/manifest.json`、仓库初始化与工作树/缓存清理。
- **CLI**（Rust/clap）：`crates/cli`（命令 `pengj-templates-cli`）。
- **MCP 安装**（Rust）：`crates/mcp` — 客户端配方与 stdio 握手巡检（作用于本机客户端配置，不依赖 `--templates`）。
- **提交门禁**（Rust）：`crates/gate` — 零第三方依赖内部库，唯一入口 `pengj-templates-cli gate ...`。
- **模板**：`templates/<layer>/`，运行时读取。

## 提交与 Rust 规范

- **约定式提交**：`type(scope): 中文标题`（type/scope 英文小写，规则见 `.pengj-templates/gate.toml`；由 `crates/gate` 校验）。
- **回复前提交门禁**：凡本轮对话改动文件且通过验证，必须在向用户输出最终回复前完成语义拆分、commit 与 `git push`（无关改动拆分多次提交）。
- **Rust 规范**：`snake_case` / `CamelCase` / `SCREAMING_SNAKE_CASE`，禁止写代码与文档注释（仅保留 `// SAFETY:`）；使用 `anyhow::Result` / `CoreError`（禁用裸 `unwrap`/`panic`）；CLI 公开类型派生 `Debug, Clone, serde::Serialize`。

## 模块红线与实现指针

- **提交门禁（`crates/gate`）**：零第三方依赖；规则集中在 `crates/gate/src/config.rs`、`commit.rs`、`lang_guard.rs`、`prepush.rs`（语料见 `crates/gate/tests/commit_corpus.jsonl`）；钩子走 `core.hooksPath=.githooks` + `git update-index --chmod=+x` 且必须含 `gate hook` marker；不产出兜底 shell 脚本；服务端 `ci` 层 job 名固定为 `gate`。
- **更新检查（`crates/cli/src/update.rs`）**：主流程严禁网络调用（派生 `__update-check` 子进程异步检查）；状态原子写入 `platform_data_dir()/update-check.json`；提示仅走终端 stderr；提前退出统一走 `update::exit()`；简化 semver 禁止引入第三方依赖。
- **模板层与产物布局（`templates/`、`crates/core`）**：
  - 新增层只需 `templates/<layer>/layer.toml`；产物一律落 `.pengj-templates/`（唯一根例外：根 `justfile` 与 `.githooks/`），改动根布局按 `feat!` 处理并补 `crates/core/src/migrations.rs` 迁移条目。
  - 合并/渲染细节见 `crates/core/src/engine.rs`、`render.rs`、`toml_merge.rs`；`update_ignore` 冻结值但仍刷新 `PENGJ_TEMPLATE_START/END` 托管说明块；层→技能联动在 `layer.toml` 声明 `skills = [...]`；增量加层用 `add-layer`。
  - 环境初始化与自检统一收编进 `pengj-templates-cli doctor`（`just doctor --fix` 永不联网，见 `docs/adr/0005-doctor-in-cli-binary.md` 与 `crates/core/src/doctor.rs`、`repo.rs`）。
  - 子仓库（`subrepo`）与工作树（`worktree`）规范见 `docs/adr/0002-subrepo-and-worktree-as-separate-layers.md`、`docs/adr/0003-machine-readable-subrepo-registry.md`、`docs/adr/0004-shared-target-is-main-worktree-target.md` 及 `crates/core/src/subrepo.rs`、`worktree.rs`。
- **技能与多语言（`templates/agent/`、`crates/core/src/i18n_audit.rs`）**：
  - 技能放 `templates/agent/.agents/skills/<name>/SKILL.md`（自动发现；本仓 `.agents/skills/` 为生效渲染版），采用托管块 + 块外项目区结构。
  - 面向人的模板文案、提交主题与 CI 工作流统一由仓库主语言 `repo_lang`（`zh` | `en`，见 `docs/adr/0015-repo-lang-and-ci-language-gate.md`）驱动：`en` 零汉字、`zh` 必含汉字，由 `i18n_audit.rs`（`check-lang`）与 `crates/gate/src/ci_lang.rs`（`gate check-ci-lang`）守卫；`.agents/skills/*/scripts/` 技能脚本恒为英文；代码类按语言拆变体文件（见 `docs/architecture/语言变体文件.md`），仅 `.githooks/*` 例外用行内分支。
  - 代码语言守卫规则与 `lang-ok:` / `lang-allow:` 认证见 `crates/gate/src/lang_guard.rs`（本仓在 `.pengj-templates/gate.toml` 中关闭 `lang-guard`）。

## 验证与文档

- 常规验证：按 `.agents/skills/git-workflow` 与 `.agents/skills/verify-routing` 执行（高配本机跑 `just ci` / `cargo nextest run`；免编译环境一律走公开仓 GitHub Actions CI）。
- 根 `README.md`（英文）与 `README.zh-CN.md`（中文）保持 1:1 同步；`docs/architecture/**` 与 `templates/README.md` 保持中文；纯文档改动跳过 CI，`templates/**` 改动必触发构建；下游纳管仓库统一通过受管 `.pengj-templates/just/release.just`（`just release` / `just release-draft` / `just release-dry`）按所选模板层自动路由至代理仓 `release-run.yml` 或本仓 `release.yml`。
- 公开仓手动发版走 `.github/workflows/release.yml`（委托 `.github/workflows/release-manual-reusable.yml` 手动指定 tag 发版），采用 **Draft → Preview → Latest** 三阶段生命周期（先 `--draft` 建壳、单平台上传完 primary+delta 后幂等切换 `--draft=false --prerelease` 供 Preview 更新、全平台与 `SHA256SUMS.txt` 就绪后再转正 `--prerelease=false --latest`），支持可选 `draft`、`dry_run`、`delta_enabled`（`K=3` 滑动窗口，配套 `tools/release_delta.py`）与自定义打包/资产收集钩子。

<!-- PENGJ_TEMPLATE_START -->

# pengj-templates 编码规范
- **构建与测试**：统一走 `just check` / `just test`；定向测试优先用 `cargo nextest run`（除 `--doc` 外尽量不用 `cargo test`）。
- **Rust 风格与静态检查**：编写地道 Rust，默认满足 `clippy::all`（`-D warnings` 零告警）并保持 `clippy::pedantic` 意识，遵循官方 Rust API Guidelines、Microsoft Pragmatic Rust Guidelines 与 Google Rust Style Guide（禁用 glob import、库代码避免 `unwrap`/`expect`、优先 `#[expect]` 替代 `#[allow]`）；与项目自身约定（含中文编程及本块外规则）冲突时以项目约定为准。
- **Rust 测试布局**：迭代期优先跑定向测试（`cargo nextest run --no-tests=fail -p <crate> -E 'test(<module>)'`）。已有 `tests/integration/main.rs` 或分片 `tests/integration_*/main.rs` 的 crate 新增集成测试时，一律并入既有分片（`mod foo;`），禁止在 `tests/` 根目录新增散落 `.rs` 测试二进制。
- **第三方依赖特性统一（`cargo-hakari`）**：若仓库存在 `.config/hakari.toml`，仅在修改 `Cargo.toml` 依赖、增删工作区成员或升级子模块导致 `Cargo.lock` 变动时，提交前运行 `just hakari`（`cargo hakari generate && cargo hakari manage-deps -y`）；纯 `.rs` 源码改动无需运行。
- **底层根因与防呆设计优先（Pit of Success）**：修复任意缺陷、重构 UI 或排查静默失效（如无声音、点击无响应、框架默认行为泄漏）时，一律优先排查并根治底层框架、引擎或公共模块；即便直接诱因属于“上层调用方用错了”，也将其视为底层设计缺陷——同步加固底层类型/API 契约、防呆不变量或显式报错，使错误用法难以再写出且同类问题不再复发，严禁只在业务调用层打补丁了事。
- **显式优于隐式（拒绝隐式默认值）**：配置、API 契约、状态流转与函数参数一律优先显式声明与必填传参，拒绝模糊的隐式默认值、隐式约定与静默 fallback；缺失必需信息或输入非法时，直接通过类型约束或 Fail-Fast 显式报错，绝不靠猜测或隐式默认值悄悄兜底。
- **回复前提交**：验证通过后只提交自己改的路径，按所在仓库提交流程 commit & push 再回复（约定式提交：`type(scope): 中文摘要`）；工作区还有别人未提交的改动时只提交不推送也不触碰那些文件；跨仓改动逐仓分别提交，先子仓后父仓指针。
- **项目技能索引**：本仓专属工程与工作流技能位于 `.agents/skills/`，命中对应任务时先阅读对应 `SKILL.md`。
- **仓库主语言**：文档文案、提交主题与 GitHub Actions 工作流统一保持中文。
- **UI 文案防泄露红线**：禁止面向用户的 UI 文案泄露开发态内部信息（ADR/Issue/PR 编号、内部文件路径、数据库/引擎名与架构工程黑话），调试细节仅限日志或开发者工具。
- **禁止代码注释**：禁止在源码中编写任何解释性注释（含 `//`、`/* */` 实现注释及 `///`、`//!` 文档注释），优先通过清晰命名、类型约束与函数拆分让代码自解释；仅允许保留 `// SAFETY:`（`unsafe` 不变量说明）及工具/门禁必需标记（如 `lang-ok` / `lang-allow`、模板托管块标记）。
<!-- PENGJ_TEMPLATE_END -->

## Agent skills

### Issue tracker

Issue 存放在本仓库的 GitHub Issues（`pengjiaxusz/pengj-templates`），优先使用 `gh` CLI 或无 `gh` 时使用 `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs`。详见 `docs/agents/issue-tracker.md`。

### Triage labels

工作流状态由 GitHub 原生 Issue Status（`Backlog` / `Todo` / `In progress` / `In review`）承载，例外分诊标签为 `needs-triage` / `needs-info` / `ready-for-human`（默认工单归 Agent）。详见 `docs/agents/triage-labels.md`。

### Domain docs

single-context 布局：仓库根目录 `GLOSSARY.md` + `docs/adr/`。详见 `docs/agents/domain.md`。

# 跨仓依赖迁移账本、静默水位线升级与全拓扑防漏级联

将跨仓上游变更的适配知识沉淀为上游分片迁移账本（`docs/migrations/YYYY-MM-DD-<slug>.md`），在模板层引入领域无关的通用迁移引擎技能（`dependency-migrate`）、受更新黑名单保护的下游迁移水位线配置（`.pengj-templates/migrations.toml`）、零第三方依赖的双端纯 Rust 迁移门禁（`crates/gate` `[migration]` 与 `gate check-migration`），以及全账号跨平台拓扑扫描脚本（`discover-dependents.mjs`）；下游在检测到依赖指针变动时静默消费区间账本并推进水位线，上游合入后强制按 DAG 级联清账表逐仓升级合入，彻底消除人工记忆盲猜与跨仓漏升级。

## Status

accepted

## Considered Options

- **将迁移技能放上游库并依赖 `subrepo.toml` 的 `expose_skills` 投影**：生态内超过半数下游仓库通过 `Cargo.toml` git `rev` 或 Release 二进制版本锁定接入，并不使用 git submodule 与 `subrepo.toml`，投影链路直接断裂；强行要求所有下游改用子模块侵入成本过高。
- **在模板库内硬编码特定 UI/业务框架的迁移规则**：破坏 `pengj-templates` 领域无关的模板引擎定位，无法复用于其他生态库。
- **单文件追加式 `MIGRATION.md`**：多 Agent 并行 PR 在同一文件尾部高频冲突，且无法通过 `git diff` 或 GitHub Compare API 确定性切割 `(old_ref, new_ref]` 区间。
- **日常功能或修 bug 分支主动拉取远端最新并静默 bump 上游依赖**：会把无关改动污染成跨框架大升级，导致 PR 爆炸半径失控；故采用「依赖指针一变动即静默消费，无关分支严禁擅自拉取远端 bump」的双向纪律。
- **仅靠规范文案软提醒或各上游仓各自维护独立校验脚本**：缺乏 CI 刚性防线易退化，多份脚本重复维护且无法沉淀为统一能力。

## Consequences

- **分片迁移账本与确定性区间消费**：上游按“单变更单文件”落盘 `docs/migrations/YYYY-MM-DD-<slug>.md`，统一声明 YAML Frontmatter（`id`、`kind` 封闭枚举 `breaking | new-system | deprecation`、`crates`/`scope`、`adrs`、`summary`、`verification`）。升级 `(old_ref, new_ref]` 时，零依赖 Node.js 脚本 `migration-ledger.mjs` 对 `submodule` 通过 `git diff --name-status --diff-filter=AM`、对 `cargo-git` 与 `release-pin` 通过 GitHub Compare API 精确提取新增或修改的迁移条目，实现并行 PR 零合并冲突与零幻觉消费。
- **下游三层静默水位线闭环**：`.pengj-templates/migrations.toml` 位于 `.pengj-templates/`（不触碰根目录红线，列入 `agent` 层 `update_ignore` 且顶部保留 `# PENGJ_TEMPLATE_START/END` 双语受管说明块），登记 `[[upstream]]` 水位线（`last_migrated_ref`、`applied_ids`、`dismissed_ids`）。`AGENTS.md` 受管块固化静默触发与防污染红线，`pengj-templates-cli doctor` 与 `migration check` 报告水位线漂移，`crates/gate` 在本地 `pre-push` 与服务端 `gate.yml` / `gate-reusable.yml` 拦截“改了已登记依赖指针却未推进 `last_migrated_ref`”的 PR。
- **上游双端硬门禁与技能联动**：`.pengj-templates/gate.toml` 新增可选 `[migration]` 段（`watch_paths`、`doc_dir`，未配置时自动跳过、向旧版 CLI 兼容）。变更命中 `watch_paths` 时，双端门禁强制要求同步更新迁移账本或携带 `[skip-migration: <具体理由>]`；同步联动 `implement-spec`、`code-review`、`pr` 与 `subrepo-sync` 技能形成端到端约束。
- **全账号防漏拓扑发现与互依破环**：`autopilot` 级联阶段强制先执行 `discover-dependents.mjs --upstream <owner/repo> --markdown`，动态扫描全部可访问非归档非 Fork 仓库（自适应各自真实 `default_branch`，严禁硬编码 `main`）并生成拓扑序 DAG 级联清账表；源码依赖与 Release 二进制依赖形成有向环时，先升并发布源码消费方，再于纯打包更新 PR 中使用 `[skip-migration: <具体理由>]` 终结级联。

---
name: dependency-migrate
description: >-
{%- if options["repo_lang"] == "en" %}
  Domain-agnostic cross-repository dependency migration engine. Automatically consumes sharded upstream migration ledgers (docs/migrations/*.md) across submodule, cargo-git, and release-pin dependencies, executes breaking/new-system/deprecation adaptations, advances .pengj-templates/migrations.toml watermarks, and enforces upstream migration entry authoring standards.
{%- else %}
  领域无关的跨仓依赖迁移引擎。面向 submodule、cargo-git 与 release-pin 三类上游依赖，确定性消费上游分片迁移账本（docs/migrations/*.md），按 breaking / new-system / deprecation 分类执行代码适配与新系统接入、推进 .pengj-templates/migrations.toml 水位线，并规范上游迁移条目的编写与校验。
{%- endif %}
---

{% if options["repo_lang"] == "en" -%}
# Dependency Migration Engine (`dependency-migrate`)

Consume structured upstream migration ledgers deterministically whenever a dependency pointer moves, and author compliant migration entries in upstream repositories so downstream consumers never have to reverse-engineer git history or compiler errors.

## Silent Trigger Protocol (Downstream)

1. **Zero-Reminder Consumption**: Whenever `.pengj-templates/migrations.toml` exists and any registered upstream has `current_ref != last_migrated_ref` (at session start, during `implement-spec`, or after `subrepo-sync` / dependency bump), run this workflow automatically without waiting for human reminders.
2. **Anti-Pollution Guardrail**: Never pull or bump remote upstream versions autonomously inside unrelated feature or bugfix branches. Consume migrations only when a dependency pointer actually changed or when the user explicitly requests an upstream upgrade.
3. **Supported Upstream Kinds**:
   - `submodule`: local git submodule (`path` + `git diff --name-status --diff-filter=AM <old>..<new> -- docs/migrations/`).
   - `cargo-git`: `Cargo.toml` git dependency (`manifest_path` + GitHub Compare API).
   - `release-pin`: packaged binary or workflow release version pin (`path` + `pattern` regex + GitHub Compare API).

## Downstream Workflow: Consume Migrations & Advance Watermark

### Step 1: Inspect Watermarks & Extract Pending Entries

Run the bundled zero-dependency script to inspect all registered upstreams and extract every added or modified `docs/migrations/*.md` in `(old_ref, new_ref]`:

```bash
# Check all registered upstreams in .pengj-templates/migrations.toml
node .agents/skills/dependency-migrate/scripts/migration-ledger.mjs pending

# Structured JSON output for automation
node .agents/skills/dependency-migrate/scripts/migration-ledger.mjs pending --json

# Inspect raw diff for a specific upstream or explicit ref range
node .agents/skills/dependency-migrate/scripts/migration-ledger.mjs diff \
  --upstream <name> --from <old_ref> --to <new_ref>
```

Already-applied (`applied_ids`) and explicitly dismissed (`dismissed_ids`) IDs are filtered out idempotently.

### Step 2: Execute Adaptation by Entry `kind`

Read each pending migration entry in chronological filename order (`YYYY-MM-DD-<slug>.md`) and act strictly according to its YAML frontmatter `kind`:

| `kind` | Required Action | Watermark Recording |
| :--- | :--- | :--- |
| **`breaking`** | Mandatory code adaptation across all affected crates/call sites until every item in `verification` passes. | Record ID under `--apply`. |
| **`new-system`** | Evaluate whether the new upstream subsystem replaces legacy code or unlocks required capabilities in this repository. Adopt and integrate it when applicable; if intentionally deferred or not applicable, document why in the PR summary. | Record ID under `--apply` (adopted) or `--dismiss` (intentionally skipped). |
| **`deprecation`** | Migrate call sites away from deprecated APIs immediately when low-risk; if deferred, open or link a tracking issue before dismissing. | Record ID under `--apply` (migrated) or `--dismiss` (tracked follow-up). |

**`applied_ids` vs `dismissed_ids` Red Line (Strictly Mutually Exclusive)**:
- If this repository does **not** use the affected module, requires **zero** business code changes, and is evaluated as not needing adoption, **always record it under `dismissed_ids` (`--dismiss`)**—never put it into `applied_ids` out of habit.
- The same migration ID **must never** appear in both `applied_ids` and `dismissed_ids`. `mark-applied` automatically removes newly applied IDs from `dismissed_ids` and newly dismissed IDs from `applied_ids`, and `pending` / `gate check-migration` / `migration check` fail loudly on any overlap.

### Step 3: Verify Before Advancing Watermark

Run the verification steps listed in each entry's `verification` frontmatter field. In no-build cloud sandboxes, delegate compilation and test suites to remote CI / `ci-worker` per `verify-routing`—never run `cargo`/`rustc`/`just` locally in a no-build environment.

### Step 4: Atomically Advance `.pengj-templates/migrations.toml`

After adaptation and verification succeed, advance the watermark atomically (preserving the `# PENGJ_TEMPLATE_START/END` managed header and all other `[[upstream]]` entries):

```bash
node .agents/skills/dependency-migrate/scripts/migration-ledger.mjs mark-applied \
  --upstream <name> \
  --ref <new_ref> \
  --apply <id1,id2> \
  --dismiss <optional_id3>
```

Re-run `migration-ledger.mjs pending --fail-on-pending` to confirm zero remaining drift before pushing.

## Upstream Workflow: Authoring Compliant Migration Entries

When modifying public APIs, core subsystems, or files matching `[migration].watch_paths` in `.pengj-templates/gate.toml`:

1. **One File Per Change**: Create `docs/migrations/YYYY-MM-DD-<slug>.md` (lowercase kebab-case) so parallel PRs never collide on a single monolithic `MIGRATION.md`.
2. **YAML Frontmatter Contract**:

```markdown
---
id: 2026-12-16-example-api-change
kind: breaking # breaking | new-system | deprecation
crates:
  - example-core
adrs:
  - ADR-0001
summary: One-sentence summary of what changed for downstream consumers.
verification:
  - cargo check --workspace
  - Verify downstream call sites compile without legacy flags.
---

## Summary
Describe the user-visible or API-level change concisely.

## Migration Steps
Show concrete before/after code snippets and required configuration updates.

## Verification
List exact commands or behavioral checks downstream maintainers should run.
```

3. **Lint Before Commit**:

```bash
node .agents/skills/dependency-migrate/scripts/migration-ledger.mjs lint --dir docs/migrations
```

4. **Explicit Exemption (`[skip-migration: ...]`)**: If a change touches `watch_paths` purely for internal refactoring, formatting, tests, or packaging/release-pin updates (such as breaking a source-vs-binary dependency cycle) with zero downstream migration impact, include `[skip-migration: <concrete reason>]` in the PR body or commit message. Never leave the reason blank.
{%- else -%}
# 依赖迁移引擎（`dependency-migrate`）

当上游依赖指针发生变更时，按版本区间确定性消费上游分片迁移账本并完成代码适配与水位线推进；同时规范上游仓库编写结构化迁移条目，彻底告别下游翻查提交记录或靠编译报错盲猜。

## 静默触发协议（下游红线）

1. **零人类记忆自动消费**：只要仓库存在 `.pengj-templates/migrations.toml` 且任一已登记上游满足 `current_ref != last_migrated_ref`（无论是会话启动、`implement-spec` 期间，还是 `subrepo-sync` / 依赖版本升级后），**无需人类提醒或二次请示**，自动按本技能消费区间内全部迁移条目并推进水位线。
2. **防污染红线**：严禁在无关的日常功能开发或修 bug 分支中擅自拉取远端上游新版本并 bump 依赖；仅在依赖指针实际变动或用户显式要求升级上游时触发迁移消费。
3. **原生覆盖三类上游接入**：
   - `submodule`：本地 git 子模块（通过 `path` 与 `git diff --name-status --diff-filter=AM <old>..<new> -- docs/migrations/` 提取）。
   - `cargo-git`：`Cargo.toml` Git 依赖锁定（通过 `manifest_path` 与 GitHub Compare API 提取）。
   - `release-pin`：打包脚本或发布工作流中的二进制版本锁定（通过 `path` + `pattern` 正则与 GitHub Compare API 提取）。

## 下游流程：消费迁移账本并推进水位线

### 第 1 步：体检水位线并提取区间迁移条目

运行内置零依赖跨平台脚本，确定性提取 `(old_ref, new_ref]` 区间内所有新增或修改的 `docs/migrations/*.md`：

```bash
# 检查 .pengj-templates/migrations.toml 中全部已登记上游
node .agents/skills/dependency-migrate/scripts/migration-ledger.mjs pending

# 输出结构化 JSON（供自动化/编排消费）
node .agents/skills/dependency-migrate/scripts/migration-ledger.mjs pending --json

# 提取指定上游或指定版本区间的原始迁移条目
node .agents/skills/dependency-migrate/scripts/migration-ledger.mjs diff \
  --upstream <name> --from <old_ref> --to <new_ref>
```

已记录在 `applied_ids` 或 `dismissed_ids` 中的条目会自动幂等去重跳过。

### 第 2 步：按 `kind` 分类执行适配与新系统接入

按文件名日期序（`YYYY-MM-DD-<slug>.md`）逐条阅读待消费迁移条目，并严格按 YAML Frontmatter 中的 `kind` 执行：

| `kind` | 必须动作 | 水位线回写方式 |
| :--- | :--- | :--- |
| **`breaking`** | 强制完成全部受影响 crate 与调用点的代码适配，直到 `verification` 验收项全部通过。 | 写入 `--apply`。 |
| **`new-system`** | 评估上游新系统是否应在本仓接入或替换旧实现：适用则完成新系统接入与集成；若经评估明确不适用或暂缓，须在 PR 说明中记录理由。 | 接入写入 `--apply`，明确忽略写入 `--dismiss`。 |
| **`deprecation`** | 低风险场景优先直接迁离废弃接口；若确需延后，先登记跟踪 Issue 再标记忽略。 | 已迁离写入 `--apply`，延后跟踪写入 `--dismiss`。 |

**`applied_ids` vs `dismissed_ids` 判定红线（严格互斥）**：
- 本仓未使用受影响模块、**零业务代码改动**且经评估无需接入的条目，**一律记入 `dismissed_ids`（`--dismiss`）**，严禁习惯性塞入 `applied_ids`。
- 同一迁移 ID 在 `applied_ids` 与 `dismissed_ids` 中**严格互斥**：`mark-applied` 写入时会自动从另一侧移除冲突 ID，且 `pending` / `gate check-migration` / `migration check` 检测到重叠一律报错阻断。

### 第 3 步：完成迁移自检

逐项执行条目 Frontmatter 中 `verification` 声明的编译与行为自检。在免编译云端沙盒环境下，遵循 `verify-routing` 委托远程 CI / `ci-worker` 验证，严禁本地执行 `cargo`/`rustc`/`just`。

### 第 4 步：原子推进 `.pengj-templates/migrations.toml` 水位线

适配与验证通过后，使用脚本原子回写水位线（保留顶部 `# PENGJ_TEMPLATE_START/END` 受管说明块及其他 `[[upstream]]` 配置）：

```bash
node .agents/skills/dependency-migrate/scripts/migration-ledger.mjs mark-applied \
  --upstream <name> \
  --ref <new_ref> \
  --apply <id1,id2> \
  --dismiss <optional_id3>
```

推送前复跑 `migration-ledger.mjs pending --fail-on-pending`，确认水位线已完全对齐且无遗留待消费条目。

## 上游流程：编写规范分片迁移条目

当上游仓库改动公开 API、核心子系统或命中 `.pengj-templates/gate.toml` 中 `[migration].watch_paths` 时：

1. **单变更单文件**：在 `docs/migrations/YYYY-MM-DD-<slug>.md`（小写短横线命名）落盘独立文件，彻底杜绝并行 PR 合并冲突。
2. **YAML Frontmatter 契约**：

```markdown
---
id: 2026-12-16-example-api-change
kind: breaking # breaking | new-system | deprecation
crates:
  - example-core
adrs:
  - ADR-0001
summary: 一句话概括面向下游消费者的变更要点。
verification:
  - cargo check --workspace
  - 确认下游调用点移除旧标志后编译与核心路径通过。
---

## 变更摘要
简要说明对外接口或系统行为变化。

## 迁移步骤
给出明确的 Before / After 代码对照与配置调整步骤。

## 验证要点
列出下游迁移完成后需执行的构建或行为自检命令。
```

3. **提交前校验 Frontmatter 与文件名**：

```bash
node .agents/skills/dependency-migrate/scripts/migration-ledger.mjs lint --dir docs/migrations
```

4. **显式豁免语法（`[skip-migration: ...]`）**：若改动命中监控路径但纯属内部重构、格式化、测试补充或打包/发布版本锁定更新（例如打破源码↔二进制互依环），对下游零迁移影响，须在 PR 正文或提交说明中显式携带 `[skip-migration: <具体理由>]`；严禁留空理由。
{%- endif %}

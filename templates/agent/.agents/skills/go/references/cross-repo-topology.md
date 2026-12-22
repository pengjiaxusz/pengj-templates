{% if options["repo_lang"] == "en" -%}
# Federated Cross-Repo Topology & Cascading Merge (Go Reference)

Treat all accessible repositories across the user's personal account and organizations as **one unified engineering ecosystem**.

## 0. Event-Driven Urgency Classifier & Deferred Accumulation (Zero Cron, Zero Manual Trigger)

Not every upstream merge warrants an immediate full-fleet cascade. Classify every upstream merge automatically before cascading:
1. **Immediate Full Cascade (Push Now)**: Mandatory when ANY of the following holds:
   - Breaking API/schema/template changes or sentinel/protocol changes that downstream consumers must adopt immediately;
   - Cross-repo bug fixes, CI/gate blockers, security/privacy fixes, or high-impact workflow rules with immediate value;
   - Zero-cost fast-forward fork syncs (`ci-worker`);
   - **Accumulation Auto-Flush triggered**: deferred upstream commits since the last full cascade have reached **>= 5 commits** OR **>= 14 days**.
2. **Deferred Accumulation (Hold Upstream, No Immediate Cascade)**: Minor wording/prompt polish, niche skill tweaks, docs/comments, or 100% backward-compatible additive helpers with no urgent consumer. Stop cleanly after merging upstream—these commits accumulate naturally on upstream's default branch and are absorbed automatically via **3 zero-cron, zero-manual events**:
   - **Lazy Pull on Touch**: Whenever any cloud agent enters a downstream repo to work, it checks if templates/skills lag upstream and syncs them cleanly on entry (keeping the single-repo sync branch lock `chore/upstream-sync` to avoid multi-agent collisions, and never mixing unrelated library bumps into feature PRs).
   - **Piggyback on Next Immediate Cascade**: The next high-impact upstream cascade naturally carries all accumulated upstream commits in one pass.
   - **Accumulation Auto-Flush**: Once accumulated deferred commits hit **>= 5 commits** or **>= 14 days**, the current upstream merge automatically upgrades to an Immediate Full Cascade.

## 1. Dynamic Repository Discovery & Mandatory DAG Reconciliation Table

Whenever an upstream change lands on its default branch (template updates, shared library/subrepo API changes, or shared CI/tooling changes):
1. **Mandatory Pre-Cascade Topology Scan**: Before cascading any upstream merge, run the bundled zero-dependency cross-repo discovery script to generate the authoritative full-account **DAG Cascade Reconciliation Table**:

```bash
# Generate Markdown DAG reconciliation table (pass --check-migration <id> when an upstream migration ledger exists)
node .agents/skills/go/scripts/discover-dependents.mjs --upstream <owner/repo> --check-migration <id> --markdown

# Structured JSON output (for subagent wave scheduling)
node .agents/skills/go/scripts/discover-dependents.mjs --upstream <owner/repo> --json
```

2. **Automatic Exclusions & Adaptive Default Branch**:
   - Automatically scans all accessible non-archived, non-fork repositories (excluding `ci-worker*` proxies and optional ignore entries);
   - Dynamically reads each repository's real `default_branch` from GitHub API (e.g., `main`, `dev` — **never** hardcode `main`).
3. **Full-Spectrum Dependency Detection**:
   - Inspects `.pengj-templates/manifest.json` (`pengj-templates` consumers), `.pengj-templates/subrepo.toml` / `.gitmodules` (`submodule`), `.pengj-templates/migrations.toml` (all registered watermarks), `Cargo.toml` (`cargo-git`), and `packaging/` / `.github/workflows/release*.yml` (`release-pin`).
   - Sorts all impacted repositories in **topological order** (e.g., `pengj-templates` → shared libraries/frameworks → leaf application repos) and detects any mutual dependency cycles.

## 2. Cascading Update, Migration Consumption & Breaking Adaptation Rules

- **Mandatory Zero-Omission DAG Reconciliation Gate**: Every impacted active repository listed in the `discover-dependents.mjs` DAG Reconciliation Table MUST be upgraded, verified green, and merged to its default branch—or explicitly recorded in the reconciliation table with a concrete exemption reason—before the orchestrator may emit `【auto-finished】`.
- **Upstream First, Zero Downstream Compat Debt**: Land and verify the upstream repository on its default branch first (with sharded `docs/migrations/YYYY-MM-DD-<slug>.md` entries for public API/new-system changes). Never add temporary compatibility shims in upstream just to delay downstream updates.
- **Interface-Ready Pipeline Pre-warm**: Once upstream core public interfaces/schemas stabilize on the integration branch (e.g. only independent UI tail tickets or final remote checks remain), Commander may pre-warm downstream isolated branches and read-only adaptation prep; as soon as upstream advances its default branch, bump submodule/dependencies immediately to eliminate pure cross-repo serial wait.
- **Mutual Dependency Cycle Breaking (Source vs. Release Binary)**: When a source dependency and a release-binary dependency form a directed cycle (e.g., Repo B depends on Repo A by source, while Repo A's packaging workflow pins Repo B's release binary), break the cycle strictly in topological order: upgrade and release the source consumer (Repo B) first, then bump Repo A's packaging pin with `[skip-migration: <reason>]` so packaging-only updates terminate the cascade without infinite loops.
- **Affected-Crate, Migration-Ledger & Pre-Dispatch Ancestor Filter (Delegated to `Integrator / Ops`, Zero Wasted Slots)**: Whenever an upstream migration ledger entry exists, Commander delegates **`Integrator / Ops`** to run `discover-dependents.mjs --check-migration <id>` and pre-dispatch ancestor filtering, then dispatches `Downstream Propagator` subagents **in parallel per topological wave ONLY** for `PENDING` repositories (skipping `ALREADY_ABSORBED` repos whose default-branch `.pengj-templates/migrations.toml` already records `<id>`). Before dispatching any remaining `Downstream Propagator`, (1) run a fast pre-dispatch ancestor check (`git merge-base --is-ancestor <target_sha> <downstream_pinned_sha>` or GitHub Compare API) and skip any repository whose default branch already includes `<target_sha>`, and (2) filter the remaining DAG by the upstream diff's affected crates and `docs/migrations/*.md` ledger entries—dispatch **only** to active repositories that actually consume an affected crate or match breaking symbols, and explicitly mark already-absorbed, already-current, or zero-impact transitive repositories as exempt in the reconciliation table without burning subagent slots.
- **One Bounded Subagent Per Downstream Repo & Tiered Downstream Propagation**:
  - For repositories at the same topological level, dispatch independent **Downstream Propagator subagents** in parallel (respecting single-runner limits when Dagu is used).
  - **Tiered Downstream Propagation Sizing**:
    - **Lightweight downstream repos** (submodule bump + minor adaptation): single `Downstream Propagator` subagent end-to-end.
    - **Heavy downstream repos** (estimated `git diff --stat` > 10 files or large multi-crate migration): split into a two-stage relay — **Implementer** (local edits + remote compile/test green) → **Verifier/Merger** (`devbox --run-id <ID> fmt-diff --workdir <repo>` + `rebase origin/<default_branch>` + final check + PR merge).
  - **Propagator / Verifier `fmt-diff` Directive**: Format fixes MUST run `devbox --run-id <ID> fmt-diff --workdir <repo>` (auto-fetches and applies locally; never hand-parse stdout with regex).
  - **Template Cascade (`pengj-templates` changed)**: Run `pengj-templates-cli update --sync-skills` (or equivalent sync), automatically resolve `needs_review` / `conflicted` items and breaking template changes, stage precisely (never `git add .`), and commit in the target repo's configured `commit_zh` language.
  - **Auto-Sync Downstream Forks on Upstream `pengjiaxusz/ci-worker` Merge**: Whenever new commits land on `pengjiaxusz/ci-worker` `main`, without waiting for user prompting, the Agent MUST immediately enumerate all downstream forks via `gh api repos/pengjiaxusz/ci-worker/forks --jq '.[].full_name'` and fast-forward sync every fork to upstream `main` via `gh api -X POST repos/<fork>/merge-upstream -f branch=main`.
  - **Library / Subrepo / Release-Pin Cascade**: Bump the submodule pointer, `Cargo.toml` git `rev`, or release version pin, invoke `dependency-migrate` (`migration-ledger.mjs pending` → adapt all `breaking`/`new-system`/`deprecation` entries → `mark-applied`) to consume the upstream `docs/migrations/*.md` ledger and advance `.pengj-templates/migrations.toml`, refactor all broken call sites cleanly (no compat wrappers), and remove obsolete local workarounds.

## 3. Verification Gates & Mandatory Default-Branch Merge

Every single repository—upstream or downstream—must pass the same hard gates and **must actually land on its default branch**:
1. **Independent Code Review**: Zero blockers or architectural hacks.
2. **Remote Verification Green (`verify-routing`)**:
   - PC Dagu configured (default) → Windows + same-machine WSL2 Linux green via Dagu (`dagu` skill), skipping slow cloud CI (trigger cloud CI once right before merge only when hard branch protection requires `ci/*`);
   - No Dagu configured (fallback) → public repo uses native GitHub Actions CI; private repo uses same-org `ci-worker` Commit Statuses (`ci/*`).
   - **Never force-merge on red checks.**
3. **Adaptive Default Branch, Mandatory Merge & Post-Merge Verification**:
   - Detect each repo's actual default branch via GitHub API (`main`, `dev`, etc.—never hardcode `main`).
   - Prefer linear merge strategies allowed by the repo (`rebase` or `squash`; fallback to `merge` only if required by repo settings).
   - **Never stop at "PR open" or "CI green"**: actively execute the merge API / `gh pr merge`, then **re-query the PR** to verify `merged == true` (default branch HEAD advanced) and confirm any linked primary issue is `CLOSED` (close explicitly if needed).
4. **Failure Isolation**:
   - If one downstream repo fails CI or adaptation, its subagent enters a bounded fix-and-relay loop without blocking unrelated downstream repos.
   - Only if a repo hits a hard GitHub branch-protection error requiring external human approval or exhausts retries may its PR remain open, and it must be surfaced clearly in the final summary.

## 4. Unidirectional Privacy Isolation

If a pain point originates in a **private** downstream application repo and requires changing a **public** upstream library or `pengj-templates`:
- Issues, PRs, commits, ADRs, and comments pushed to the **public** upstream repository must **never** leak private repo names, business logic, internal paths, or secrets.
- Land the generic upstream change first, then switch back to the private downstream repo to consume and adapt it.
{%- else -%}
# 联邦跨仓拓扑与级联直合协议（Go 参考文档）

将当前凭证可访问的个人账号及全部组织下的关联仓库视为**同一个完整工程整体**。

## 0. 事件驱动上游自动分级与延迟累积同步（零定时、零人工操心）

并非每次上游微小合入都需要立刻全网大同步。上游合入默认分支后，先按客观信号自动分级：
1. **立即全网同步（高价值 / 必须立刻生效）**：命中以下任一条即刻按下方 DAG 全拓扑级联——
   - 破坏性 API/Schema/模板改动，或哨兵/核心协议变更；
   - 跨仓 Bug 修复、CI/门禁阻塞修复、安全/隐私修复，或立刻见效的高价值核心规则；
   - `ci-worker` 这类近零成本快进同步；
   - **触发满载自动发车**：距上次全网同步以来，上游累积的延迟改动已满 **≥ 5 笔** 或已超过 **14 天**。
2. **延迟累积（效果慢 / 非紧急，暂不发全网级联）**：纯文案润色、边缘技能微调、注释/文档整理或 100% 向前兼容且无下游急需的新增辅助能力。上游合入后原地结束，积压改动靠 **3 个自然事件自动消化**（不依赖定时任务，也不用人提醒）：
   - **进仓顺手拉（Lazy Pull on Touch）**：任何云端 Agent 进入下游仓干活时，自动 1 秒检测模板/技能是否落后上游，落后则顺手同步（统一使用单仓固定同步分支 `chore/upstream-sync` 防多 Agent 撞车；业务依赖库仍严守不污染当前功能 PR 的红线）。
   - **搭顺风车（Piggyback）**：下一次高价值改动触发全网同步时，前面攒下的所有慢改动天然随上游最新代码一把带下去。
   - **满载自动发车（Auto-Flush）**：一旦积压满 **5 笔** 或满 **14 天**，当前这一次上游合入自动升级为立即全网同步，一把清账。

## 1. 全账号动态仓库发现与强制 DAG 清账表

每当上游仓库合入默认分支（包括 `pengj-templates` 模板变更、公共基础库/子仓 API 破坏性变更、或共享 CI/工具链升级）：
1. **级联前强制运行全拓扑扫描脚本**：发起下游级联前，必须运行内置零依赖跨平台脚本生成权威的全账号 **DAG 级联清账表**：

```bash
# 生成 Markdown 格式 DAG 级联清账表（上游存在迁移账本时附加 --check-migration <id>）
node .agents/skills/go/scripts/discover-dependents.mjs --upstream <owner/repo> --check-migration <id> --markdown

# 输出结构化 JSON（供波次调度与子代理派单消费）
node .agents/skills/go/scripts/discover-dependents.mjs --upstream <owner/repo> --json
```

2. **自动排除与默认分支自适应**：
   - 自动扫描全部可访问的非归档、非 Fork 活跃仓库（自动排除 `ci-worker*` 代理仓及可选忽略清单）；
   - 通过 GitHub API 动态读取每个仓库真实的 `default_branch`（如 `main`、`dev`，**严禁**硬编码 `main`）。
3. **全依赖形态拓扑探测**：
   - 统一扫描 `.pengj-templates/manifest.json`（模板依赖）、`.pengj-templates/subrepo.toml` / `.gitmodules`（`submodule`）、`.pengj-templates/migrations.toml`（已登记水位线）、`Cargo.toml`（`cargo-git`）以及 `packaging/` / `.github/workflows/release*.yml`（`release-pin`）。
   - 按**拓扑序**分层排列（例如：`pengj-templates` → 共享基础库/框架仓 → 终端业务宿主仓），并显式标注潜在互依环。

## 2. 级联更新、迁移账本消费与破坏性适配规则

- **防漏清账硬门禁**：`discover-dependents.mjs` 生成的 DAG 级联清账表中列出的**全部受影响活跃仓库**，必须全部完成升级、验绿并直合默认分支（或在清账表中显式记录具体豁免理由），否则严禁结案输出 `【自动托管完成】`。
- **上游先行、零下游兼容债**：上游先验绿合入默认分支（涉及公开 API/新系统变动须同步落盘分片 `docs/migrations/YYYY-MM-DD-<slug>.md`）；绝不在上游为了照顾下游而写临时兼容壳。
- **跨仓流水线预热（Interface-Ready Pre-warm）**：当上游核心公开接口/Schema 已在集成分支稳定（例如上游仅剩独立 UI 尾单或远程收尾阶段）时，允许提前拉起下游仓库的隔离分支与只读适配调研准备；上游默认分支一推进，立即 bump submodule/依赖并直接运行适配实现与验收，消除纯粹的跨仓串行等待窗口。
- **源码↔二进制互依环打破协议**：当源码依赖与发布二进制依赖形成有向环（如 B 仓源码依赖 A 仓，而 A 仓打包工作流锁定 B 仓的 Release 二进制）时，严格按拓扑序先升并发布源码消费方（B 仓），再升级 A 仓打包版本锁定，并在 A 仓纯打包 PR 中携带 `[skip-migration: <具体理由>]` 终结级联，杜绝无限循环。
- **受影响 Crate、迁移账本与派前祖先预检（委派 `Integrator / Ops` 执行，零空转槽位）**：每当上游存在迁移账本条目时，Commander 委派 **`Integrator / Ops`** 运行 `discover-dependents.mjs --check-migration <id>` 与派前祖先预检，随后按拓扑层**同回合并发**向状态为 `PENDING` 的下游仓派发独立 `Downstream Propagator` 子代理（跳过默认分支 `.pengj-templates/migrations.toml` 已吸收 `<id>` 的 `ALREADY_ABSORBED` 仓库）。对其余候选仓派单前，① 先执行派前祖先预检（`git merge-base --is-ancestor <target_sha> <downstream_pinned_sha>` 或 GitHub Compare API），跳过默认分支已包含 `<target_sha>` 的仓库；② 再按上游 diff 涉及的受影响 crate 与 `docs/migrations/*.md` 迁移账本条目过滤剩余 DAG——**仅向真正消费受影响 crate 或命中破坏性符号的活跃仓库派单**，对已吸收、已最新或零影响的传递依赖仓直接在清账表中标明豁免理由，不白白消耗子代理槽位。
- **单仓独立有界子 Agent 与下游分级传播**：
  - 同一拓扑层的多个下游仓并行派发独立的 **下游传播子 Agent（Downstream Propagator）**（涉及 Dagu 本机节点时遵守串行排队）。
  - **下游传播分级切分**：
    - **轻量下游仓**（子模块升级 + 少量适配改动）：单个 `Downstream Propagator` 子代理端到端完成。
    - **重型下游仓**（预估 `git diff --stat` > 10 个文件或大型跨 crate 迁移）：拆分为两阶段接力——**Implementer**（本地改码 + 远程编译/测试全绿）→ **Verifier/Merger**（`devbox --run-id <ID> fmt-diff --workdir <repo>` + `rebase origin/<default_branch>` + 终检 + PR 合并）。
  - **Propagator / Verifier 格式化指令**：格式化修正统一执行 `devbox --run-id <ID> fmt-diff --workdir <repo>`（自动拉取并本地应用，勿手写 stdout 正则解析）。
  - **模板级联（`pengj-templates` 变更）**：执行 `pengj-templates-cli update --sync-skills`（或等价同步），自动裁决 `needs_review` / `conflicted` 与破坏性模板变更，精准暂存（严禁 `git add .`），按目标仓 `manifest.json` 的 `commit_zh` 语言提交。
  - **上游 `pengjiaxusz/ci-worker` 合入即自动同步下游 Fork**：每当 `pengjiaxusz/ci-worker` 的 `main` 分支有新合入时，无需等待用户提醒，Agent 必须立即通过 `gh api repos/pengjiaxusz/ci-worker/forks --jq '.[].full_name'` 动态枚举全部下游 Fork，并调用 `gh api -X POST repos/<fork>/merge-upstream -f branch=main` 将其 100% fast-forward 同步至与上游 `main` 完全一致。
  - **基础库 / 子仓 / 发布版本锁定级联**：升级子模块指针、`Cargo.toml` git `rev` 或发布版本锁定后，统一调用 `dependency-migrate`（`migration-ledger.mjs pending` → 消费全部 `breaking`/`new-system`/`deprecation` 条目 → `mark-applied`）消化上游 `docs/migrations/*.md` 账本并推进 `.pengj-templates/migrations.toml` 水位线，干净重构所有受破坏调用点（不留兼容壳），顺手清理旧临时规避代码。

## 3. 合入硬门禁与强制直合默认分支

无论是上游还是下游，每个仓库都必须通过同等硬门禁并**实际合并进各自默认分支**：
1. **独立 Code Review**：无阻断缺陷、无架构妥协补丁。
2. **远程验证全绿（`verify-routing`）**：
   - 已配置高性能 PC Dagu 节点（默认首选）→ 直接在 Dagu 跑完 Windows + 同机 WSL2 Linux 双环境全绿（见 `dagu` 技能），跳过慢速云端 CI（仅当仓库有 GitHub 硬分支保护要求 `ci/*` 时，才在 Dagu 绿灯后临合并前触发一次云端 CI）；
   - 未配置 Dagu（回落）→ 公开仓走原生 GitHub Actions CI，私有仓走同组织 `ci-worker` 回写的全部 `ci/*` Commit Status。
   - **严禁带红灯强行合并**。
3. **默认分支自适应、强制执行合并与合后核验**：
   - 通过 GitHub API 动态探测目标仓默认分支（如 `main`、`dev`，不写死 `main`）；
   - 优先使用仓库允许的线性合并方式（`rebase` 或 `squash`，仅当仓库仅允许 merge commit 时回退）；
   - **严禁止步于“已开 PR”或“CI 绿灯”**：必须实际调用合并接口 / `gh pr merge`，并**二次查询 PR 状态确认 `merged == true`**（默认分支 HEAD 已推进）且关联主 Issue 已 `CLOSED`（若未自动关闭则显式关闭）。
4. **故障隔离**：
   - 单个下游仓适配失败时，仅该仓子 Agent 进入有界修错与接力闭环，**不阻塞其他无关下游仓**；
   - 仅当某仓触发需要外部人工审批的 GitHub 硬分支保护错误或重试封顶仍未收敛时，才允许保留未合 PR 并在最终总结中明确列出。

## 4. 单向隐私隔离

当某个**私有**业务仓的痛点触发了**公开**上游库或 `pengj-templates` 的改造时：
- 发往**公开**上游仓库的 Issue、PR、Commit、ADR 与评论中，**严禁**泄漏任何私有业务仓的名称、业务细节、内部路径或凭据；
- 先将通用抽象落地至公开上游主分支，再切回私有下游仓完成消费与适配。
{%- endif %}

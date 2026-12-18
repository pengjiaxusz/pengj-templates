---
name: git-workflow
description: >-
{% if options["repo_lang"] == "en" %}
  Universal Git workflow automation: conventional commits, fast worktree-aware linear branch sync, and non-interactive rebase & conflict resolution. Enforces strict zero-user-editing guardrails (GIT_EDITOR=true, --no-edit, no editor popups). Progressive disclosure routes into commit, sync, and rebase sub-workflows.
  Triggers: git, git-workflow, commit, branch-sync, rebase, cherry-pick, merge, push, pull, worktree sync, sync branch, align branch, milestone commit, auto commit.
{% else %}
  通用 Git 操作与工作流自动化技能：包含约定式提交、Worktree 感知的极速线性分支同步、非交互变基与代码级冲突自主裁决。核心公用规则严格杜绝外部编辑器弹窗与挂起（GIT_EDITOR=true、--no-edit、严禁让用户手动编辑）。通过渐进式展开路由到提交、分支同步与变基子功能。
  Triggers: git, git-workflow, commit, branch-sync, rebase, cherry-pick, merge, push, pull, 提交, 变基, 衍合, 同步分支, 分支同步, 合并分支, 合入主分支, worktree 同步.
{% endif %}
---

<!-- PENGJ_TEMPLATE_START -->
{% if options["repo_lang"] == "en" %}
# Git Workflow — Universal Git Operations & Progressive Automation

Universal Git workflow governing conventional commits, linear branch synchronization, and non-interactive rebase & conflict resolution.

---

## ⚡ 0. Core Non-Interactive Invariant (Zero User Manual Editing)

Under an automated AI Agent environment, Git **MUST NEVER pop up external editors** (nano, vim, notepad) or block on interactive keyboard input:
1. **Silent Environment**: Inject `$env:GIT_EDITOR = "cmd.exe /c exit 0"` (Windows pwsh) or `GIT_EDITOR=true` (POSIX shell), `GIT_SEQUENCE_EDITOR=true`, and `GIT_PAGER=cat`.
2. **Command Flag Guard**: Always specify `-m "<message>"` for commits, append `--no-edit` for amends/merges, and use `-c core.editor=true` for `rebase --continue`.
3. **Agent Conflict Ownership**: When rebase or merge conflicts occur, the Agent must resolve conflict markers (`<<<<<<<`) directly in the code files. **NEVER ask the user to manually edit conflicts**.
4. **Safe Abort on Ambiguity**: If conflicting changes are architecturally incompatible, execute `git rebase --abort` immediately to restore a clean state before reporting to the user.

See [references/non-interactive.md](references/non-interactive.md) for full configuration templates.

---

## 🚀 1. Sub-Workflow: Conventional Commit & Push

Always push immediately after committing to prevent work loss.

### 1.1 Trigger Conditions (Mandatory Proactive Triggers)
{%- if options["commit_and_push"] %}
- **Pre-Response Commit Gate (Mandatory Barrier — No Accumulation)**: Whenever files (code, tests, or docs) are created, modified, or deleted in the current turn and have passed verification (builds/tests pass), **you MUST run the commit workflow (completeness checks, split commits, and `git push`) as the very last tool-calling step BEFORE stopping to output your final response to the user**. Never leave verified changes sitting in the working directory before yielding control; never defer committing until the end of a multi-turn conversation or wait for the user to prompt `/commit`.
  - **Planning Modes (`/plan` / `/boost`) Enforcement**: In planning modes, creating or updating `walkthrough.md` does NOT conclude the task; **you are strictly forbidden from stopping after writing a walkthrough — you MUST proceed immediately to commit and push before finishing your turn**.
  - **Cross-Repository Changes (multi-repo / submodules / downstream template syncs)**: Commit and push **every** repository separately, each following its own `AGENTS.md` and project-specific workflow. When one repository references another, **children first, then the parent pointer** (push the referenced repository, e.g. unbound-ui, before the superproject bumps its pointer), and push the batch-synced template repository last.
  - **Dirty Worktree — Only Your Own Changes**: Stage only the paths you changed for this task (`git add <path>`); never `git add .` or `git commit -a`. If `git status` still lists changes outside your task (another session or the user is mid-edit), **commit your own paths and skip the push** — never format, repair or revert those files just to satisfy a pre-push gate, and never wait for them to finish. Report which repository was committed but left unpushed and why; the session that owns those edits pushes them.
  - **No Consent Round-Trip**: Committing and pushing are part of the task. **Never** ask "shall I commit?", "your changes are mixed into that branch — want me to handle it?", or "should I commit per repo convention?" — that hands the decision back to the user. Stop and ask only when a check fails, a conflict cannot be resolved safely, or the user must choose a branch/merge strategy; otherwise commit and push, then report every repository's commit and push result.
  - **Exemptions**: Committing is only skipped if the turn is purely conversational (zero file changes in `git status`) or if tests/builds failed and you are stopping specifically to ask the user for diagnostic input.
- **Task Conclusion**: Before concluding any task, all of **your own** changes must be committed and pushed. The one exception is a repository whose worktree still carries someone else's uncommitted edits: commit your own paths there and deliberately leave it unpushed.
{%- else %}
- **Code modification & milestone completion**: Whenever files are modified and verified, run this commit workflow before reporting back to the user or proceeding to the next step.
- **Task conclusion**: Before concluding any task, ensure the working tree is clean.
{%- endif %}
- **Explicit user instruction**: When user invokes `/commit`, "commit", "commit & push", etc.

### 1.2 Pre-Commit Completeness Check — Project-Defined
This step belongs to the **PROJECT**, not the template: follow whatever the project-specific area below the managed block defines (which commands to run, what to verify). If undefined, use the generic fallback (scan diff: verify build / update docs / run format as appropriate).
If this change touches module boundaries, public APIs, data flow, lifecycle, or adds a module/subsystem, update the matching architecture/design docs before committing.
{%- if 'rust' in layers or 'rust-workspace' in layers %}
- **Rust static check**: run `just check` (or `cargo clippy --all-targets --all-features -- -D warnings`, adding `--workspace` for workspaces) and keep warnings at zero before committing. In a Cloud Sandbox / No-Build Environment (`PENGJ_CLOUD_SANDBOX=1`, `<= 2` CPU cores, total RAM `<= 4 GiB`, or avail `< 3 GiB`), skip ALL local builds, tests, and checks (including `fmt`/`gate-check`) and verify remotely via Warm DevBox Pool (`devbox sync-exec`, see `verify-routing` skill).
{%- endif %}

### 1.3 Commit Format & Immediate Push
`git commit -m "<type>(<scope>): <subject>"` followed immediately by `git push`.
Re-check `git status` right before pushing: if it still lists changes outside your task, commit and stop there — do not push and do not touch those files (see the Dirty Worktree rule in 1.1).
{% if options["repo_lang"] | default("zh") != "en" %}
- Subject in Chinese (at least 2 Chinese characters; strictly forbidden to write pure English subjects).
- Type/scope in English (`feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, `revert`).
- Applies to EVERY commit entry point, including host-provided `/commit` commands and hand-written `git commit`: rewrite any auto-generated English subject before committing.
{% else %}
- Subject in English (imperative, short, no trailing period; strictly forbidden to contain Chinese characters).
- Type/scope in English (`feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, `revert`).
- Applies to EVERY commit entry point, including host-provided `/commit` commands and hand-written `git commit`: rewrite any auto-generated Chinese subject before committing.
{% endif %}

- Commit `<scope>` defaults to concise lower-case module names (`commit.scopes = ["*"]` in `.pengj-templates/gate.toml`); follow the whitelist only if the project explicitly pins one.

Detailed commit guidelines and semantic splitting: [references/commit.md](references/commit.md).

---

## 🔄 2. Sub-Workflow: Fast Worktree-Aware Branch Sync

Synchronize all branches or a feature branch into the integration branch in **1-shot** with safety backup pointers (`refs/sync-backup/`), chronological ordering, and Tree-Diff Guard:

```powershell
# Recommended: 1-Shot sync ALL branches into the current active branch
pwsh .agents/skills/git-workflow/scripts/sync-branch.ps1 -Apply

# Sync a specific single branch
pwsh .agents/skills/git-workflow/scripts/sync-branch.ps1 -SourceBranch 'feat/x' -Apply

# Read-only topology inspection (zero side-effects)
pwsh .agents/skills/git-workflow/scripts/show-branch-topology.ps1 -Detailed
```

Detailed branch sync safeguards and recovery: [references/branch-sync.md](references/branch-sync.md).

---

## 🔀 3. Sub-Workflow: Rebase & Conflict Resolution

Pull upstream changes and perform rebasing without merge pollution:

```bash
# Linearly pull remote updates
git pull --rebase --autostash

# If conflict occurs: resolve markers in code, stage, then continue silently:
git add <resolved-files>
git -c core.editor=true rebase --continue
# Or for sync-branch pipeline:
pwsh .agents/skills/git-workflow/scripts/continue-sync.ps1 -Continue

# Safe abort if unresolvable:
git rebase --abort
# Or for sync-branch pipeline:
pwsh .agents/skills/git-workflow/scripts/continue-sync.ps1 -Abort
```

Detailed rebase and conflict resolution steps: [references/rebase-conflict.md](references/rebase-conflict.md).

---

## 📚 4. Progressive Disclosure Index

- [Non-Interactive Git Specification](references/non-interactive.md)
- [Commit & Push Guidelines](references/commit.md)
- [Branch Sync & Tree-Diff Guard](references/branch-sync.md)
- [Rebase & Conflict Resolution](references/rebase-conflict.md)
{% else %}
# Git Workflow — 通用 Git 操作与渐进式工作流规范

统管约定式提交、Worktree 线性分支同步、非交互式变基与代码级冲突自主裁决的通用 Git 技能。

---

## ⚡ 0. 核心公用规则：全局非交互铁律（杜绝用户手动编辑）

在 AI 智能体自动化运行环境中，Git 操作**严禁弹出任何外部编辑器**（nano、vim、notepad），**严禁挂起等待终端键盘输入**：
1. **环境静默加固**：执行环境统一注入 `$env:GIT_EDITOR = "cmd.exe /c exit 0"`（Windows pwsh）或 `GIT_EDITOR=true`（POSIX shell）、`GIT_SEQUENCE_EDITOR=true` 与 `GIT_PAGER=cat`；
2. **命令参数约束**：提交严格带 `-m "<标题>"`，修正/合并必须带 `--no-edit`，变基续接强制加 `-c core.editor=true`；
3. **Agent 自主解决冲突**：发生变基或合流冲突时，Agent 拥有文件读写能力，必须就地在代码文件中查找并清除冲突标记（`<<<<<<<`），自主完成逻辑融合。**严禁要求用户手动打开外部编辑器合并**；
4. **无法安全裁决时主动回滚**：若代码冲突涉及互斥架构变动无法安全推断，立即执行 `git rebase --abort`（或调用恢复脚本）恢复干净工作区，再向用户汇报决策选项，决不留下半变基挂起状态。

完整环境配置与命令矩阵：[references/non-interactive.md](references/non-interactive.md)。

---

## 🚀 1. 子功能：约定式提交与完工推送 (Commit & Push)

提交后立即 push，防止工作丢失。

### 1.1 触发时机（主动触发规则）
{%- if options["commit_and_push"] %}
- **代码修改与阶段性完工（回复前提交门禁（硬性拦截，禁止堆积））**：凡本轮对话有任何代码/文档文件的创建、修改或删除，且通过了构建与测试验证，**在停止工具调用并向用户输出最终回复前，必须将运行提交流程（完整性检查、语义拆分、commit 与 `git push`）作为最后一个工具调用步骤**。严禁在工作区留存已验证的代码修改就结束工具调用向用户汇报；严禁在多轮对话中拖延堆积改动或等待用户催促 `/commit`。
  - **规划模式（`/plan` / `/boost`）特别约束**：即使在规划模式下生成或更新了 `walkthrough.md`，写完文档亦绝不等于任务完结；**严禁仅写完 walkthrough 就直接交差，必须紧随其后执行 commit 与 push，未提交推送前严禁结束对话汇报**。
  - **跨仓改动（多仓 / submodule / 模板下游）**：每个仓库各自按其 `AGENTS.md` 与项目专属提交流程独立 commit & push，一个都不能留。有引用关系时**先子仓、后父仓指针**（unbound-ui 之类的被引用仓先 push，superproject 才引得到新提交），最后再推送批量同步的模板仓库。
  - **脏工作区——只管自己改的内容**：只 `git add <路径>` 本次任务改的文件，严禁 `git add .` / `git commit -a`。若 `git status` 仍列出本次任务之外的改动（另一个会话或用户正在改），**提交自己的那部分并跳过 push**：不要为了过 pre-push 去格式化、修复或还原那些文件，也不要等它们改完。汇报时写明哪个仓库只提交未推送及原因，由正在改那个工作区的会话负责推送。
  - **禁止征询**：提交与推送是任务本身的一部分，**严禁**用「要不要我提交」「改动混在你的分支里，要不要我处理」「要我按各仓规范提交吗」这类问题把决定权抛回用户。仅当检查失败、冲突无法安全裁决、或必须由用户选择分支/合并策略时才停下说明；其余情况直接按规范提交推送，并在汇报里列出每个仓库的 commit 与推送结果。
  - **无需提交的豁免情况**：仅当本轮对话为纯问答/无任何文件变动，或构建/测试失败正在排查取证阶段且需向用户提问时，方可不提交。
- **任务收尾要求**：任何任务收尾前，**自己**的改动必须已提交并推送。唯一例外是工作区里还有别人未提交改动的仓库：在那里只提交自己的部分，刻意不推送。
{%- else %}
- **代码修改与阶段性完工**：凡存在已通过验证的代码修改，在汇报前运行提交流程完成提交。
- **任务收尾**：任何任务收尾前，确保工作区修改已提交。
{%- endif %}
- **用户显式指令**：用户发送 `/commit`、"提交"、"commit & push" 等。

### 1.2 提交前完整性检查 —— 项目自定义
本步骤归**项目**所有，模板不硬编码具体检查：按下方托管块外「项目专属提交流程与红线」的定义执行。项目专属区未定义时执行兜底自检（扫 diff 校验构建/更新文档/跑格式化）。
改动涉及模块边界、公共 API、数据流、生命周期或新增模块/子系统时，同步更新对应的架构/设计文档再提交。
{%- if 'rust' in layers or 'rust-workspace' in layers %}
- **Rust 静态检查**：运行 `just check`（或 `cargo clippy --all-targets --all-features -- -D warnings`，工作区加 `--workspace`），warnings 清零后再提交。若处于**云端沙盒 / 免编译环境**（`PENGJ_CLOUD_SANDBOX=1`、`<= 2` 核、总内存 `<= 4 GiB` 或可用 `< 3 GiB`），跳过本地一切编译、测试与静态检查（含 `fmt`/`gate-check`），统一交由云端热机池 `devbox sync-exec` 验证（见 `verify-routing` 技能）。
{%- endif %}

### 1.3 提交格式与立即推送
执行 `git commit -m "<type>(<scope>): <标题>"` 后立即 `git push`。
推送前复查 `git status`：若仍有本次任务之外的改动，提交后就此停手——不推送，也不去碰那些文件（见 1.1 的脏工作区规则）。
{% if options["repo_lang"] | default("zh") != "en" %}
- 标题用中文短句（至少包含 2 个汉字，严禁写纯英文标题）；
- type/scope 用英文（`feat` `fix` `docs` `style` `refactor` `perf` `test` `build` `ci` `chore` `revert`）；
- 适用于所有提交入口（含宿主提供的 `/commit` 命令与手写 `git commit`）：此类命令生成的英文标题必须先改写为中文再提交。
{% else %}
- 标题用英文短句（纯英文，严禁包含汉字）；
- type/scope 用英文（`feat` `fix` `docs` `style` `refactor` `perf` `test` `build` `ci` `chore` `revert`）；
- 适用于所有提交入口（含宿主提供的 `/commit` 命令与手写 `git commit`）：此类命令生成的中文标题必须先改写为英文再提交。
{% endif %}

- 提交 `<scope>` 默认写简洁小写模块名（`.pengj-templates/gate.toml` 中 `commit.scopes = ["*"]` 仅做格式校验）；仅当项目显式配置了静态白名单时按白名单填写。

提交规范、语义拆分与 Amend 约束详见：[references/commit.md](references/commit.md)。

---

## 🔄 2. 子功能：Worktree 感知的高效线性分支同步 (Branch Sync)

默认以当前工作目录激活分支为底，**1-Shot** 闭环同步所有分支或指定特性分支，内置安全快照（`refs/sync-backup/`）、全局时间序与 Tree-Diff Guard 零丢改动校验：

```powershell
# 推荐：1-Shot 闭环同步所有分支到当前工作目录激活的分支
pwsh .agents/skills/git-workflow/scripts/sync-branch.ps1 -Apply

# 同步指定单一特性分支
pwsh .agents/skills/git-workflow/scripts/sync-branch.ps1 -SourceBranch 'feat/x' -Apply

# 只读拓扑巡检（零副作用查看所有分支 Ahead / Behind / Net 提交）
pwsh .agents/skills/git-workflow/scripts/show-branch-topology.ps1 -Detailed
```

分支同步原理、Tree-Diff Guard 与灾备恢复：[references/branch-sync.md](references/branch-sync.md)。

---

## 🔀 3. 子功能：变基与冲突自主裁决 (Rebase & Conflict)

平滑变基同步远端最新改动，杜绝污染分支历史：

```bash
# 线性拉取远端更新
git pull --rebase --autostash

# 若发生变基冲突：在代码中清除冲突标记并暂存后，静默续接：
git add <resolved-files>
git -c core.editor=true rebase --continue
# 或在 sync-branch 管线中续接：
pwsh .agents/skills/git-workflow/scripts/continue-sync.ps1 -Continue

# 无法安全裁决时立即安全中止：
git rebase --abort
# 或在 sync-branch 管线中中止：
pwsh .agents/skills/git-workflow/scripts/continue-sync.ps1 -Abort
```

变基步骤、冲突标记识别与安全回滚详见：[references/rebase-conflict.md](references/rebase-conflict.md)。

---

## 📚 4. 渐进式展开参考索引

- [非交互式 Git 规范与加固清单](references/non-interactive.md)
- [约定式提交规范与门禁](references/commit.md)
- [分支同步与 Tree-Diff Guard 机制](references/branch-sync.md)
- [变基与冲突自主裁决指南](references/rebase-conflict.md)
{% endif %}
<!-- PENGJ_TEMPLATE_END -->

{% if options["repo_lang"] == "en" %}
<!-- Project-specific area left empty by default (add your pre-commit checks and repository guardrails here) -->
{% else %}
<!-- 项目专属区域默认留空（在此添加项目自定义的提交前检查与专属门禁） -->
{% endif %}

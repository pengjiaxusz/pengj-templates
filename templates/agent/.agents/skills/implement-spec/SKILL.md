---
name: implement-spec
description: >-
{%- if options["repo_lang"] == "en" %}
  Implement the result of /to-spec and /to-tickets in code with strict native Issue Status transitions (Todo -> In progress -> In review).
{%- else %}
  将 /to-spec 与 /to-tickets 的产出完整实现为代码，并严格同步原生 Issue Status（Todo → In progress → In review）。
{%- endif %}
disable-model-invocation: true
---

{% if options["repo_lang"] == "en" -%}
You have been provided a spec. This spec should have tickets associated with it, describing how to implement the spec.

The issue tracker should have been provided to you. If not, tell the user to run `/setup-matt-pocock-skills`.

The goal is the entire spec implemented on a single **integration branch**, with every ticket resolved the way the issue tracker closes work.

The tickets are not a list of steps. They are a **task graph** with blocking relationships between them. This means there is always a **frontier** of tickets which are ready to be grabbed.

Start every subagent with a fresh context window (manual standalone invocations spawn a fresh subagent per ticket; under a top-level orchestrator such as `/go`, this may be overridden by a bounded same-role Worker Pool subject to its aging ceilings and no-reuse role list).

Communication to and from subagents should be sparse. Communicate primarily through **context pointers**: to the spec, tickets, research notes, and previous commits. Don't duplicate information already available via pointers.

**Implementer subagents** should be run in the background where possible for maximum concurrency.

## Steps

1. Read the spec and tickets to understand the task graph. On GitHub, run `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs verify-spec --spec <spec>` first to verify sub-issue and blocking-edge integrity.

2. (optional) Use an **exploration subagent** to conduct any exploration required by the tickets - relevant codebase files or external documentation. Ensure the exploration subagent can save files - it should save its markdown notes in a directory outside the repo, accessible by all future subagents. This lets **implementer subagents** focus on implementation rather than exploration.

3. Create the integration branch. If the issue tracker closes work through PRs, or the user asks for one, open a draft PR after the first merge in step 5 (a branch with no commits ahead of main can't open one), marked as closing the spec and tickets. Whenever the PR's changes match `.github/visual-manifest.toml` `ui_paths`, include the native `user-attachments` media link or `[skip-visual: <reason>]` directly in the initial PR body (instead of waiting until pre-merge).

4. Use a fresh **implementer subagent** for each frontier ticket, each in its own worktree on its own branch.
   - **Strict WIP status (GitHub)**: immediately before dispatching an implementer subagent for a ticket, flip **that specific ticket** (and the parent spec when the very first ticket starts) to `In progress` via `gh-issue-ops.mjs set-status --issue <ticket> --status "In progress"`. Never bulk-set blocked or queued tickets to `In progress`.
   - Each implementer subagent:
     - confirms its worktree is based on the integration branch before starting, and resets onto it if not;
     - writes clean code and unit tests (placing new unit tests in L1/L2 sub-crates when feasible to avoid mega root-crate link timeouts). When running in concurrent multi-subagent batch mode (e.g. under `/go` or in a cloud No-Build sandbox), **do NOT acquire remote devbox runners or run builds/tests per implementer**—complete code + tests + local zero-compile checks and hand off for unified post-merge verification (`Verifier ↔ Fixer` loop); in single-ticket local-build mode, follow `tdd`;
     - **Upstream migration ledger & downstream watermark compliance**: when modifying public APIs, introducing a new subsystem, or touching files matching `[migration].watch_paths` in `.pengj-templates/gate.toml`, author a sharded entry under `docs/migrations/YYYY-MM-DD-<slug>.md` (following `dependency-migrate` frontmatter rules and verified via `migration-ledger.mjs lint`) or record an explicit `[skip-migration: <concrete reason>]` in the commit/PR body; if `.pengj-templates/migrations.toml` shows `current_ref != last_migrated_ref`, invoke `dependency-migrate` silently and advance the watermark before reporting done;
     - merges the integration branch tip into its own branch before reporting done.

5. Once an **implementer subagent** completes, merge its work to the integration branch with a **merger subagent**.

6. If this changes the **frontier** of available tickets, kick off more **implementer subagents** (flipping each newly started ticket to `In progress`) to maintain maximum concurrency.

7. Once all tickets are complete on the integration branch, transition the **parent spec and all completed tickets** to `In review` via `gh-issue-ops.mjs set-status --issue <spec,t1,t2,...> --status "In review"`, then call the Skill tool with `code-review` on the integration branch. Fix all issues raised by the code review in a single fresh **implementer subagent**. Confirm upstream `docs/migrations/YYYY-MM-DD-<slug>.md` entries (or `[skip-migration: <reason>]`) and downstream `.pengj-templates/migrations.toml` watermarks pass `gate check-migration`; whenever the PR advances a git submodule pointer, run the host's full `--lib` regression suite during `FinalVerify` before marking Ready for Review.

8. If a draft PR exists, mark it **Ready for Review** (keeping spec and tickets in `In review` until merge closes them as `Done`). Otherwise, resolve each ticket the way the issue tracker closes work, and report the integration branch.

9. Clean up all **implementer subagent** worktrees.
{%- else -%}
你拿到了一份 spec。这份 spec 应当已经关联了对应的工单，描述了如何实现它。

issue tracker 的配置应当已经提供给你；如果没有，请提示用户先运行 `/setup-matt-pocock-skills`。

目标是把整份 spec 完整实现到同一条**集成分支（integration branch）**上，并按照 issue tracker 的关闭流程结清每个工单。

这些工单不是线性的步骤清单，而是一张带有阻塞关系的**任务图（task graph）**。这意味着图上始终存在一批已就绪、可立即认领的**前沿（frontier）**工单。

每个 subagent 都必须从全新的上下文窗口启动（手动独立调用时逐单全新启动；在 `/go` 等上层编排器下允许按其有界同角色槽位池策略覆写，并受老化上限与禁复用角色清单约束）。

与 subagent 之间的通信应当精简。主要通过**上下文指针（context pointers）**通信：指向 spec、工单、调研笔记和先前的提交记录。不要重复复制通过指针即可读取的信息。

**实现者 subagent（Implementer subagents）**应尽量在后台并发运行，以实现最大并发度。

## 步骤

1. 阅读 spec 与工单，理清任务图依赖关系。使用 GitHub tracker 时，先运行 `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs verify-spec --spec <spec>` 确认父子关系与阻塞边完整。

2. （可选）使用一个**探索 subagent** 完成工单所需的背景探索——相关代码文件或外部文档。确保探索 subagent 能够落盘文件：它应把 Markdown 笔记保存在仓库外、且所有后续 subagent 都能访问的目录中。这样**实现者 subagent**就能专注于实现，而不必重复探索。

3. 创建集成分支。如果 issue tracker 是通过 PR 关闭工单的，或者用户明确要求开 PR，在第 5 步完成第一次合并后立即打开一个草稿 PR（还没有领先 main 的提交时无法创建 PR），并标记为关闭对应的 spec 与工单。凡本次改动命中 `.github/visual-manifest.toml` 的 `ui_paths`，在创建初始 PR 正文时即同步附上原生 `user-attachments` 媒体链接或 `[skip-visual: <理由>]`（不要拖到阶段 3 合前再补）。

4. 为每张前沿工单拉起一个全新的**实现者 subagent**，各自运行在独立的 worktree 与独立分支上：
   - **严格 WIP 状态（GitHub）**：仅在某张工单的**实现者 subagent 即将动工时**，调用 `gh-issue-ops.mjs set-status --issue <ticket> --status "In progress"` 将**该张工单**（以及首张开工时的父 spec）转为 `In progress`。严禁提前把尚在排队或被阻塞的工单批量标为 `In progress`。
   - 每个实现者 subagent 需做到：
     - 动工前确认自己的 worktree 基于当前集成分支创建，若不是则 reset 到集成分支；
     - 编写实现代码与配套单测（增量实现阶段优先将单测下沉至 L1/L2 子 crate，避开巨型根 crate 链接超时）。在多子代理并发合批模式（如 `/go` 编排或云端免编译沙盒）下，**严禁单个实现者各自申请热机或跑编译/测试**——只做本地写码与零编译静态检查，待全部工单合拢至集成分支后交由专职 `Verifier` 统一测试并进入 `Verify ↔ Fix` 循环；仅在单工单本地可编译模式下按 `tdd` 本地跑测；
     - **上游迁移账本与下游水位线守卫**：当改动涉及公开 API、引入新子系统或命中 `.pengj-templates/gate.toml` 中 `[migration].watch_paths` 时，强制编写分片迁移条目 `docs/migrations/YYYY-MM-DD-<slug>.md`（遵循 `dependency-migrate` Frontmatter 契约并通过 `migration-ledger.mjs lint` 校验），或仅在无下游迁移影响时于提交/PR 正文显式填写 `[skip-migration: <具体理由>]`；若本仓 `.pengj-templates/migrations.toml` 存在 `current_ref != last_migrated_ref`，静默运行 `dependency-migrate` 完成适配并推进水位线后再汇报完成；
     - 在汇报完成前，先把集成分支最新 tip 合并回自己的分支。

5. 一旦某个**实现者 subagent** 完成，通过一个**合并者 subagent（merger subagent）**将其工作合并到集成分支。

6. 如果这次合并推进了可用工单的**前沿**，立刻拉起更多**实现者 subagent**（同步把新开工的工单切为 `In progress`）处理新解锁的工单，保持最大并发。

7. 所有工单合入集成分支后，先调用 `gh-issue-ops.mjs set-status --issue <spec,t1,t2,...> --status "In review"` 将 **父 spec 与所有已完成工单** 转为 `In review`，再在集成分支上调用 Skill 工具执行 `code-review`。用一个全新的**实现者 subagent** 集中修复 code review 提出的所有问题。确认上游 `docs/migrations/YYYY-MM-DD-<slug>.md`（或 `[skip-migration: <理由>]`）及下游 `.pengj-templates/migrations.toml` 水位线均通过 `gate check-migration`；凡 PR 升级 git submodule 指针，`FinalVerify` 必跑宿主全量 `--lib` 回归测试后再转为 Ready for Review。

8. 如果存在草稿 PR，将其标记为 **Ready for Review**（保持 spec 与工单为 `In review`，待 PR 合并后自动关闭为 `Done`）；否则按 issue tracker 的关闭方式逐一关闭工单，并汇报集成分支情况。

9. 清理所有**实现者 subagent** 的 worktree。
{%- endif %}
